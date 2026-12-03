use super::collision_mask_polygons::Point;
use super::image_processing::BinaryMask;

/// A closed boundary extracted from a collision mask.
#[derive(Debug)]
pub struct Contour {
    pub points: Vec<Point>,
    pub is_hole: bool,
}

#[derive(Debug)]
pub enum ContourExtractionError {
    InvalidMaskData,
    OpenContour,
}

/// A line segment belonging to a contour.
#[derive(Debug)]
struct Segment {
    a: Point,
    b: Point,
}

// Returns the point where a countour crosses one of the four edges of 2x2
// Edge numbering:
///       0
///   TL ---- TR
///   3 |    | 1
///     |    |
///   BL ---- BR
///       2

// Coordinates are in image space

fn edge_point(gx: usize, gy: usize, edge: u8) -> Point {
    let x = gx as f32;
    let y = gy as f32;

    match edge {
        0 => Point { x, y: y - 0.5 },       // Top
        1 => Point { x: x + 0.5, y },       // Right
        2 => Point { x, y: y + 0.5 },       // Bottom
        3 => Point { x: x - 0.5, y },       // Left
        _ => unreachable!("Invalid edge number"),
    }
}


// Generates boundary segments for one Matching Squares case
// Corner numbering:

/// 1 ---- 2
/// |      |
/// 8 ---- 4

// Each set bit represents a collision pixel.

fn marching_squares_case(
    case_index: u8,
    gx: usize,
    gy: usize,
    segments: &mut Vec<Segment>,
) {
    let mut add = |edge_a: u8, edge_b: u8| {
        segments.push(Segment {
            a: edge_point(gx, gy, edge_a),
            b: edge_point(gx, gy, edge_b),
        });
    };

    match case_index {
        0 | 15 => {}

        1  => add(0, 3),
        2  => add(0, 1),
        3  => add(3, 1),
        4  => add(1, 2),
        5  => {
            add(0, 3);
            add(1, 2);
        }
        6  => add(0, 2),
        7  => add(3, 2),
        8  => add(2, 3),
        9  => add(0, 2),
        10 => {
            add(0, 1);
            add(2, 3);
        }
        11 => add(1, 2),
        12 => add(1, 3),
        13 => add(0, 1),
        14 => add(0, 3),

        _ => unreachable!("Invalid Marching Squares case"),
    }
}


// Reads a pixel from the mask with an imaginiry empty border around the original image.
// (0,0) is left top pixel of the empty border

fn padded_sample(mask: &BinaryMask, x: usize, y: usize, width: usize, height: usize) -> bool {
    if x == 0 || y == 0 || x > width || y > height {
        return false;
    }

    mask.get((x - 1) as u16, (y - 1) as u16)
}

// Generates all boundary segments in the binary mask.
fn generate_segments(mask: &BinaryMask) -> Result<Vec<Segment>, ContourExtractionError> {
    let width = mask.width as usize;
    let height = mask.height as usize;

    if mask.pixels.len() != width * height {
        return Err(ContourExtractionError::InvalidMaskData);
    }

    let mut segments = Vec::new();

    // The imaginery border makes the sample grid (width + 2 ) * (height + 1)
    // Therefore there are (width + 2 ) * (height + 1) 2x2 neighborhoods

    for gy in 0..=height {
        for gx in 0..=width {
            let tl = padded_sample(mask, gx, gy, width, height); //top left
            let tr = padded_sample(mask, gx + 1, gy, width, height); //top right
            let br = padded_sample(mask, gx + 1, gy + 1, width, height); //bottom right
            let bl = padded_sample(mask, gx, gy + 1, width, height); //bottom left

            let mut case_index = 0;

            if tl {
                case_index |= 1;
            }

            if tr {
                case_index |= 2;
            }
            if br {
                case_index |= 4;
            }
            if bl {
                case_index |= 8;
            }

            marching_squares_case(case_index, gx, gy, &mut segments);
        }
    }
    Ok(segments)
}

use std::collections::HashMap;

// Int representation of a point.
// Multiplying coordinates by two allows us to represent half-pixel positions without using floats as HashMap keys.
type PointKey = (i32, i32);

fn point_key(point: Point) -> PointKey {
    (
        (point.x * 2.0).round() as i32,
        (point.y * 2.0).round() as i32,
    )
}

// Connect individual segments into closed contours
fn stitch_segments(segments: &[Segment]) -> Result<Vec<Contour>, ContourExtractionError> {
    let mut point_map: HashMap<PointKey, Vec<Point>> = HashMap::new();

    // Build a map of points to their connected points
    for segment in segments {
        let key_a = point_key(segment.a);
        let key_b = point_key(segment.b);

        point_map.entry(key_a).or_default().push(segment.b);
        point_map.entry(key_b).or_default().push(segment.a);
    }

    let mut contours = Vec::new();
    let mut visited_points: HashMap<PointKey, bool> = HashMap::new();

    for segment in segments {
        let start_point = segment.a;
        let start_key = point_key(start_point);

        if visited_points.get(&start_key).copied().unwrap_or(false) {
            continue; // Already visited this starting point
        }

        let mut contour_points = Vec::new();
        let mut current_point = start_point;

        loop {
            contour_points.push(current_point);
            visited_points.insert(point_key(current_point), true);

            let current_key = point_key(current_point);
            if let Some(neighbors) = point_map.get(&current_key) {
                // Find the next unvisited neighbor
                if let Some(next_point) = neighbors
                    .iter()
                    .find(|&&p| !visited_points.get(&point_key(p)).copied().unwrap_or(false))
                {
                    current_point = *next_point;
                } else {
                    break; // No unvisited neighbors, contour is closed
                }
            } else {
                break; // No neighbors, contour is closed
            }
        }

        if contour_points.len() < 3 {
            return Err(ContourExtractionError::OpenContour); // Not enough points to form a closed contour
        }

        contours.push(Contour {
            points: contour_points,
            is_hole: false, // Placeholder, hole detection can be implemented later
        });
    }

    Ok(contours)
}

/// Extracts all closed contours from a binary collision mask.
pub fn extract_contours(mask: &BinaryMask) -> Result<Vec<Contour>, ContourExtractionError> {
    let segments = generate_segments(mask)?;

    stitch_segments(&segments)
}



#[cfg(test)]
mod tests {
    use super::*;

    fn make_mask(width: u16, height: u16, pixels: &[bool]) -> BinaryMask {
        assert_eq!(pixels.len(), width as usize * height as usize);

        BinaryMask {
            width,
            height,
            pixels: pixels.to_vec(),
        }
    }

    #[test]
    fn empty_mask_has_no_contours() {
        let mask = make_mask(
            3,
            3,
            &[
                false, false, false,
                false, false, false,
                false, false, false,
            ],
        );

        let contours = extract_contours(&mask).unwrap();

        assert_eq!(contours.len(), 0);
    }

    #[test]
    fn single_pixel_creates_one_contour() {
        let mask = make_mask(
            3,
            3,
            &[
                false, false, false,
                false, true, false,
                false, false, false,
            ],
        );

        let contours = extract_contours(&mask).unwrap();

        assert_eq!(contours.len(), 1);
        assert_eq!(contours[0].points.len(), 4);
        assert!(!contours[0].is_hole);
    }

    #[test]
    fn rectangle_creates_one_contour() {
        let mask = make_mask(
            4,
            4,
            &[
                true, true, true, true,
                true, true, true, true,
                true, true, true, true,
                true, true, true, true,
            ],
        );

        let contours = extract_contours(&mask).unwrap();

        assert_eq!(contours.len(), 1);
        assert!(!contours[0].is_hole);
    }

    #[test]
    fn disconnected_pixels_create_two_contours() {
        let mask = make_mask(
            3,
            3,
            &[
                true, false, false,
                false, false, false,
                false, false, true,
            ],
        );

        let contours = extract_contours(&mask).unwrap();

        assert_eq!(contours.len(), 2);
    }

    #[test]
    fn diagonal_pixels_create_separate_contours() {
        let mask = make_mask(
            2,
            2,
            &[
                true, false,
                false, true,
            ],
        );

        let contours = extract_contours(&mask).unwrap();

        assert_eq!(contours.len(), 2);
    }

    #[test]
    fn malformed_mask_returns_error() {
        let mask = BinaryMask {
            width: 3,
            height: 3,
            pixels: vec![true; 5],
        };

        assert!(matches!(
            extract_contours(&mask),
            Err(ContourExtractionError::InvalidMaskData)
        ));
    }
}
