mod collider;

use collider::build_compound_shape;
use engine_core::{
    BodyState, CELLS_PER_METRE, CellPos, ImportedObject, MaterialId, ObjectId, STEP_SECONDS,
    Transform, World,
};
use rapier2d::prelude::*;

struct PhysicsObject {
    id: ObjectId,
    rb_handle: RigidBodyHandle,
    collider_handle: Option<ColliderHandle>,
    width: u32,
    height: u32,
    materials: Vec<MaterialId>,
    collision: Vec<bool>,
    stamped_cells: Vec<CellPos>,
}

// Adapter contract: Rapier internals must stay private to this crate.
pub struct PhysicsWorld {
    rigid_body_set: RigidBodySet,
    collider_set: ColliderSet,
    integration_parameters: IntegrationParameters,
    physics_pipeline: PhysicsPipeline,
    island_manager: IslandManager,
    broad_phase: BroadPhaseBvh,
    narrow_phase: NarrowPhase,
    impulse_joint_set: ImpulseJointSet,
    multibody_joint_set: MultibodyJointSet,
    soft_body_set: SoftBodySet,
    ccd_solver: CCDSolver,

    terrain_rb_handle: RigidBodyHandle,
    terrain_collider_handle: Option<ColliderHandle>,

    objects: Vec<PhysicsObject>,
    next_id: u64,
}

impl PhysicsWorld {
    pub fn new() -> Self {
        let mut integration_parameters = IntegrationParameters::default();
        integration_parameters.dt = STEP_SECONDS;

        let mut rigid_body_set = RigidBodySet::new();
        let terrain_rb_handle = rigid_body_set.insert(RigidBodyBuilder::fixed().build());

        Self {
            rigid_body_set,
            collider_set: ColliderSet::new(),
            integration_parameters,
            physics_pipeline: PhysicsPipeline::new(),
            island_manager: IslandManager::new(),
            broad_phase: BroadPhaseBvh::new(),
            narrow_phase: NarrowPhase::new(),
            impulse_joint_set: ImpulseJointSet::new(),
            multibody_joint_set: MultibodyJointSet::new(),
            soft_body_set: SoftBodySet::new(),
            ccd_solver: CCDSolver::new(),

            terrain_rb_handle,
            terrain_collider_handle: None,

            objects: Vec::new(),
            next_id: 1,
        }
    }

    pub fn spawn(&mut self, asset: &ImportedObject, at: Transform) -> ObjectId {
        let id = ObjectId(self.next_id);
        self.next_id += 1;

        let pose = Pose::new(
            Vec2::new(at.x_cells / CELLS_PER_METRE, at.y_cells / CELLS_PER_METRE),
            at.angle_rad,
        );

        let rigid_body = RigidBodyBuilder::dynamic().pose(pose).build();
        let rb_handle = self.rigid_body_set.insert(rigid_body);

        let collider_handle = build_compound_shape(asset.width, asset.height, &asset.collision)
            .map(|shape| {
                let collider = ColliderBuilder::new(shape).build();
                self.collider_set
                    .insert_with_parent(collider, rb_handle, &mut self.rigid_body_set)
            });

        self.objects.push(PhysicsObject {
            id,
            rb_handle,
            collider_handle,
            width: asset.width,
            height: asset.height,
            materials: asset.materials.clone(),
            collision: asset.collision.clone(),
            stamped_cells: Vec::new(),
        });

        id
    }

    pub fn step(&mut self, dt_seconds: f32) {
        self.integration_parameters.dt = dt_seconds;
        // +y points downward in engine_core cell coordinates
        let gravity = Vec2::new(0.0, 9.81);
        let physics_hooks = ();
        let event_handler = ();

        self.physics_pipeline.step(
            gravity,
            &self.integration_parameters,
            &mut self.island_manager,
            &mut self.broad_phase,
            &mut self.narrow_phase,
            &mut self.rigid_body_set,
            &mut self.collider_set,
            &mut self.impulse_joint_set,
            &mut self.multibody_joint_set,
            &mut self.soft_body_set,
            &mut self.ccd_solver,
            &physics_hooks,
            &event_handler,
        );
    }

    /// Coupled fixed-step update (P03):
    /// 1. Removes previously stamped rigid-body cells from `world`.
    /// 2. Syncs nearby static `STONE` terrain from `world` into Rapier.
    /// 3. Advances Rapier physics.
    /// 4. Stamps updated rigid-body footprints back into `world` (displacing sand if needed).
    pub fn step_coupled(&mut self, world: &mut World, dt_seconds: f32) {
        self.unstamp_objects(world);
        self.sync_terrain_colliders(world);
        self.step(dt_seconds);
        self.stamp_objects(world);
    }

    fn unstamp_objects(&mut self, world: &mut World) {
        for obj in &mut self.objects {
            for pos in obj.stamped_cells.drain(..) {
                if world.get(pos) != MaterialId::EMPTY {
                    world.set(pos, MaterialId::EMPTY);
                }
            }
        }
    }

    fn sync_terrain_colliders(&mut self, world: &World) {
        if let Some(old_handle) = self.terrain_collider_handle.take() {
            self.collider_set.remove(
                old_handle,
                &mut self.island_manager,
                &mut self.rigid_body_set,
                &mut self.soft_body_set,
                true,
            );
        }

        if self.objects.is_empty() {
            return;
        }

        // Compute padded bounding box (in cells) around all physics objects
        let mut min_x = i32::MAX;
        let mut min_y = i32::MAX;
        let mut max_x = i32::MIN;
        let mut max_y = i32::MIN;

        for obj in &self.objects {
            if let Some(rb) = self.rigid_body_set.get(obj.rb_handle) {
                let pos = rb.translation();
                let cx = (pos.x * CELLS_PER_METRE).floor() as i32;
                let cy = (pos.y * CELLS_PER_METRE).floor() as i32;
                let extent = (obj.width.max(obj.height) as i32) + 8;

                min_x = min_x.min(cx - extent);
                min_y = min_y.min(cy - extent);
                max_x = max_x.max(cx + extent);
                max_y = max_y.max(cy + extent);
            }
        }

        if min_x > max_x || min_y > max_y {
            return;
        }

        let solid_cells =
            world.solid_cells_in_region(CellPos { x: min_x, y: min_y }, CellPos { x: max_x, y: max_y });

        if solid_cells.is_empty() {
            return;
        }

        let region_w = (max_x - min_x + 1) as u32;
        let region_h = (max_y - min_y + 1) as u32;
        let mut grid = vec![false; (region_w * region_h) as usize];

        for cell in solid_cells {
            let lx = (cell.x - min_x) as u32;
            let ly = (cell.y - min_y) as u32;
            grid[(ly * region_w + lx) as usize] = true;
        }

        if let Some(shape) = build_compound_shape(region_w, region_h, &grid) {
            let collider = ColliderBuilder::new(shape)
                .translation(Vec2::new(
                    min_x as f32 / CELLS_PER_METRE,
                    min_y as f32 / CELLS_PER_METRE,
                ))
                .build();
            self.terrain_collider_handle = Some(self.collider_set.insert_with_parent(
                collider,
                self.terrain_rb_handle,
                &mut self.rigid_body_set,
            ));
        }
    }

    fn stamp_objects(&mut self, world: &mut World) {
        for obj in &mut self.objects {
            let Some(rb) = self.rigid_body_set.get(obj.rb_handle) else {
                continue;
            };

            let origin_x = rb.translation().x * CELLS_PER_METRE;
            let origin_y = rb.translation().y * CELLS_PER_METRE;
            let angle = rb.rotation().angle();
            let (sin_a, cos_a) = angle.sin_cos();

            for ly in 0..obj.height {
                for lx in 0..obj.width {
                    let idx = (ly * obj.width + lx) as usize;
                    if !obj.collision[idx] {
                        continue;
                    }

                    // Local cell center relative to object origin (0, 0)
                    let local_x = lx as f32 + 0.5;
                    let local_y = ly as f32 + 0.5;

                    let world_x = (origin_x + local_x * cos_a - local_y * sin_a).floor() as i32;
                    let world_y = (origin_y + local_x * sin_a + local_y * cos_a).floor() as i32;
                    let target = CellPos {
                        x: world_x,
                        y: world_y,
                    };

                    if !world.is_in_world_boundaries(target) {
                        continue;
                    }

                    // Avoid duplicate entries if rotation maps two sub-cells to the same grid cell
                    if obj.stamped_cells.contains(&target) {
                        continue;
                    }

                    let existing = world.get(target);
                    if existing == MaterialId::EMPTY {
                        let mat = match obj.materials.get(idx).copied() {
                            Some(m) if m != MaterialId::EMPTY => m,
                            _ => MaterialId::STONE,
                        };
                        world.set(target, mat);
                        obj.stamped_cells.push(target);
                    } else if existing == MaterialId::SAND {
                        // Displace overlapping sand grain into a nearby empty cell so sand isn't destroyed
                        if let Some(free_pos) = find_nearby_empty_cell(world, target) {
                            world.set(target, MaterialId::EMPTY);
                            world.set(free_pos, MaterialId::SAND);

                            let mat = match obj.materials.get(idx).copied() {
                                Some(m) if m != MaterialId::EMPTY => m,
                                _ => MaterialId::STONE,
                            };
                            world.set(target, mat);
                            obj.stamped_cells.push(target);
                        }
                    }
                }
            }
        }
    }

    pub fn erase(&mut self, id: ObjectId, local_x: u32, local_y: u32) -> Result<(), String> {
        let obj = self
            .objects
            .iter_mut()
            .find(|o| o.id == id)
            .ok_or_else(|| format!("Unknown ObjectId({})", id.0))?;

        if local_x >= obj.width || local_y >= obj.height {
            return Err(format!(
                "Cell ({}, {}) out of bounds for {}x{} object",
                local_x, local_y, obj.width, obj.height
            ));
        }

        let idx = (local_y * obj.width + local_x) as usize;
        obj.collision[idx] = false;
        obj.materials[idx] = MaterialId::EMPTY;

        // Remove old collider and rebuild from remaining solid cells
        if let Some(old_handle) = obj.collider_handle.take() {
            self.collider_set.remove(
                old_handle,
                &mut self.island_manager,
                &mut self.rigid_body_set,
                &mut self.soft_body_set,
                true,
            );
        }

        obj.collider_handle =
            build_compound_shape(obj.width, obj.height, &obj.collision).map(|shape| {
                let collider = ColliderBuilder::new(shape).build();
                self.collider_set.insert_with_parent(
                    collider,
                    obj.rb_handle,
                    &mut self.rigid_body_set,
                )
            });

        Ok(())
    }

    pub fn body_states(&self) -> Vec<BodyState> {
        self.objects
            .iter()
            .filter_map(|obj| {
                let rb = self.rigid_body_set.get(obj.rb_handle)?;
                let pos = rb.translation();
                Some(BodyState {
                    id: obj.id,
                    transform: Transform {
                        x_cells: pos.x * CELLS_PER_METRE,
                        y_cells: pos.y * CELLS_PER_METRE,
                        angle_rad: rb.rotation().angle(),
                    },
                })
            })
            .collect()
    }
}

fn find_nearby_empty_cell(world: &World, origin: CellPos) -> Option<CellPos> {
    const OFFSETS: [(i32, i32); 8] = [
        (0, -1),
        (-1, -1),
        (1, -1),
        (-1, 0),
        (1, 0),
        (0, 1),
        (-1, 1),
        (1, 1),
    ];

    for (dx, dy) in OFFSETS {
        let candidate = CellPos {
            x: origin.x + dx,
            y: origin.y + dy,
        };
        if world.is_in_world_boundaries(candidate) && world.get(candidate) == MaterialId::EMPTY {
            return Some(candidate);
        }
    }
    None
}

impl Default for PhysicsWorld {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests;
