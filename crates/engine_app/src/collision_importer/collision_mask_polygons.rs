#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct Triangle {
    pub a: Point,
    pub b: Point,
    pub c: Point,
}

#[derive(Debug)]
pub struct CollisionMaskPolygons {
    pub triangles: Vec<Triangle>,
    pub intersection_points: Vec<Point>,
}
