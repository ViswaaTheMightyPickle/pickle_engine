use engine_core::CELLS_PER_METER;
use rapier2d::prelude::*;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct GridRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

pub(crate) fn merge_rectangles(width: u32, height: u32, collision: &[bool]) -> Vec<GridRect> {
    if width == 0 || height == 0 || collision.len() < (width * height) as usize {
        return Vec::new();
    }

    let mut visited = vec![false; (width * height) as usize];
    let mut rects = Vec::new();

    for y in 0..height {
        for x in 0..width {
            let idx = (y * width + x) as usize;
            if !collision[idx] || visited[idx] {
                continue;
            }

            // Expand right
            let mut w = 1;
            while x + w < width {
                let next_idx = (y * width + (x + w)) as usize;
                if collision[next_idx] && !visited[next_idx] {
                    w += 1;
                } else {
                    break;
                }
            }

            // Expand down while the entire horizontal slice [x .. x + w] is solid & unvisited
            let mut h = 1;
            'expand_down: while y + h < height {
                let check_y = y + h;
                for dx in x..(x + w) {
                    let check_idx = (check_y * width + dx) as usize;
                    if !collision[check_idx] || visited[check_idx] {
                        break 'expand_down;
                    }
                }
                h += 1;
            }

            // Mark all cells in this rectangle as visited
            for dy in y..(y + h) {
                for dx in x..(x + w) {
                    visited[(dy * width + dx) as usize] = true;
                }
            }

            rects.push(GridRect { x, y, w, h });
        }
    }

    rects
}

pub(crate) fn build_compound_shape(
    width: u32,
    height: u32,
    collision: &[bool],
) -> Option<SharedShape> {
    let rects = merge_rectangles(width, height, collision);
    if rects.is_empty() {
        return None;
    }

    let shapes: Vec<(Pose, SharedShape)> = rects
        .into_iter()
        .map(|rect| {
            let half_w = (rect.w as f32 * 0.5) / CELLS_PER_METER;
            let half_h = (rect.h as f32 * 0.5) / CELLS_PER_METER;
            let center_x = (rect.x as f32 + rect.w as f32 * 0.5) / CELLS_PER_METER;
            let center_y = (rect.y as f32 + rect.h as f32 * 0.5) / CELLS_PER_METER;

            (
                Pose::translation(center_x, center_y),
                SharedShape::cuboid(half_w, half_h),
            )
        })
        .collect();

    Some(SharedShape::compound(shapes))
}
