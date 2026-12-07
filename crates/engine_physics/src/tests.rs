use super::*;
use crate::collider::{GridRect, merge_rectangles};

fn make_l_shape_object() -> ImportedObject {
    // 3x3 L-shape:
    // [1, 0, 0]
    // [1, 0, 0]
    // [1, 1, 1]
    let collision = vec![
        true, false, false,
        true, false, false,
        true, true,  true,
    ];
    let materials = collision
        .iter()
        .map(|&solid| if solid { MaterialId::STONE } else { MaterialId::EMPTY })
        .collect();

    ImportedObject {
        width: 3,
        height: 3,
        rgba: vec![[255, 255, 255, 255]; 9],
        materials,
        collision,
    }
}

#[test]
fn greedy_mesher_merges_l_shape_into_two_rects() {
    let obj = make_l_shape_object();
    let rects = merge_rectangles(obj.width, obj.height, &obj.collision);

    assert_eq!(
        rects,
        vec![
            GridRect { x: 0, y: 0, w: 1, h: 3 },
            GridRect { x: 1, y: 2, w: 2, h: 1 },
        ]
    );
}

#[test]
fn spawned_object_falls_downward_and_collides_with_floor() {
    let mut world = PhysicsWorld::new();

    // Add a static floor collider at y = 100 cells
    let floor_y_metres = 100.0 / CELLS_PER_METRE;
    let floor = ColliderBuilder::cuboid(50.0, 0.5)
        .translation(Vec2::new(0.0, floor_y_metres))
        .build();
    world.collider_set.insert(floor);

    let obj = make_l_shape_object();
    let id = world.spawn(
        &obj,
        Transform {
            x_cells: 10.0,
            y_cells: 10.0,
            angle_rad: 0.0,
        },
    );

    // Step for 2 seconds (120 steps at 60 Hz)
    for _ in 0..120 {
        world.step(STEP_SECONDS);
    }

    let states = world.body_states();
    let body = states.iter().find(|b| b.id == id).expect("body should exist");

    // Fell downward (+y), but stopped on top of the floor at y = 100
    assert!(body.transform.y_cells > 10.0);
    assert!(body.transform.y_cells < 100.0);
}

#[test]
fn erase_removes_cell_and_rebuilds_collider() {
    let mut world = PhysicsWorld::new();
    let obj = make_l_shape_object();
    let id = world.spawn(&obj, Transform::default());

    assert!(world.erase(id, 0, 0).is_ok());
    assert!(world.erase(id, 99, 99).is_err());
}

#[test]
fn rigid_body_collides_with_world_stone_terrain_without_duplicating_cells() {
    let mut world = World::new();
    let mut physics = PhysicsWorld::new();

    // Build a stone floor in `world` across chunk boundary y = 32
    for x in 10..26 {
        world.set(CellPos { x, y: 32 }, MaterialId::STONE);
    }
    let initial_terrain_count = world
        .visible_cells()
        .iter()
        .filter(|c| c.material == MaterialId::STONE)
        .count();

    let obj = make_l_shape_object();
    let id = physics.spawn(
        &obj,
        Transform {
            x_cells: 16.0,
            y_cells: 10.0,
            angle_rad: 0.0,
        },
    );

    for _ in 0..120 {
        world.step();
        physics.step_coupled(&mut world, STEP_SECONDS);
    }

    let body = physics
        .body_states()
        .into_iter()
        .find(|b| b.id == id)
        .expect("body should exist");

    // Body fell downward and stopped on the `World` stone floor at y = 32
    assert!(body.transform.y_cells > 10.0);
    assert!(body.transform.y_cells < 32.0);

    // Total STONE cells = 16 terrain cells + 5 rigid body cells = 21 (no ghost trails!)
    let total_stone = world
        .visible_cells()
        .iter()
        .filter(|c| c.material == MaterialId::STONE)
        .count();
    assert_eq!(total_stone, initial_terrain_count + 5);
}

#[test]
fn falling_sand_piles_on_top_of_rigid_body() {
    let mut world = World::new();
    let mut physics = PhysicsWorld::new();

    // Stone floor at y = 30
    for x in 10..25 {
        world.set(CellPos { x, y: 30 }, MaterialId::STONE);
    }

    // 3x3 solid crate resting just above the floor
    let crate_obj = ImportedObject {
        width: 3,
        height: 3,
        rgba: vec![[255, 255, 255, 255]; 9],
        materials: vec![MaterialId::STONE; 9],
        collision: vec![true; 9],
    };
    physics.spawn(
        &crate_obj,
        Transform {
            x_cells: 15.0,
            y_cells: 27.0,
            angle_rad: 0.0,
        },
    );

    // Drop a grain of sand above the crate at (16, 15)
    world.set(CellPos { x: 16, y: 15 }, MaterialId::SAND);

    for _ in 0..60 {
        world.step();
        physics.step_coupled(&mut world, STEP_SECONDS);
    }

    // Sand should rest on top of the crate (above y = 27), NOT fall through to y = 29
    let sand_pos = world
        .visible_cells()
        .into_iter()
        .find(|c| c.material == MaterialId::SAND)
        .expect("sand should still exist")
        .pos;

    assert!(sand_pos.y < 27);
}
