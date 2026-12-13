#![no_std]
#![forbid(unsafe_code)]

//! Allocation-free software 3D renderer for Familiar.
//!
//! The renderer targets a 233x233 RGB565 buffer in internal SRAM, with a u16
//! depth buffer, then upscales 2x to the 466x466 AMOLED display buffer.
//! Projection and triangle setup use f32. The watch's raster loop uses integer
//! edge tests and incremental reciprocal depth.
//!
//! ```
//! use familiar_render::{Framebuffer, Rgb565};
//!
//! let mut storage = [0; 8];
//! let mut frame = Framebuffer::new(4, 2, &mut storage)?;
//! let red = Rgb565::from_rgb(255, 0, 0);
//! frame.row_mut(1)[1..3].fill(red.0);
//! assert_eq!(frame.get(2, 1), Some(red));
//! # Ok::<(), familiar_render::FramebufferError>(())
//! ```

#[cfg(test)]
extern crate std;

/// Internal render width.
pub const RENDER_WIDTH: usize = 233;
/// Internal render height.
pub const RENDER_HEIGHT: usize = 233;
/// Display width.
pub const DISPLAY_WIDTH: usize = 466;
/// Display height.
pub const DISPLAY_HEIGHT: usize = 466;

/// Near clipping plane.
pub const NEAR_PLANE: f32 = 0.1;
// A cleared buffer contains u16::MAX. Nearer fragments have smaller keys.
const RECIPROCAL_SCALE: f32 = NEAR_PLANE * u16::MAX as f32;

/// RGB565 color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb565(pub u16);

impl Rgb565 {
    /// Packs 8-bit RGB channels into RGB565.
    pub const fn from_rgb(r: u8, g: u8, b: u8) -> Self {
        let r5 = (r >> 3) as u16;
        let g5 = (g >> 2) as u16;
        let b5 = (b >> 3) as u16;
        Self((r5 << 11) | (g5 << 5) | b5)
    }

    /// Expands RGB565 back into 8-bit channels.
    pub const fn to_rgb(self) -> (u8, u8, u8) {
        let r = ((self.0 >> 11) & 0x1f) as u8;
        let g = ((self.0 >> 5) & 0x3f) as u8;
        let b = (self.0 & 0x1f) as u8;
        (
            (r << 3) | (r >> 2),
            (g << 2) | (g >> 4),
            (b << 3) | (b >> 2),
        )
    }
}

/// Why a pixel slice cannot hold the requested framebuffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FramebufferError {
    /// A row or column would contain no pixels.
    Empty,
    /// The pixel count exceeds `usize::MAX`.
    AreaOverflow,
    /// The slice has fewer entries than the requested pixel count.
    BufferTooSmall,
}

impl core::fmt::Display for FramebufferError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Empty => "framebuffer dimensions must be positive",
            Self::AreaOverflow => "framebuffer area exceeds usize",
            Self::BufferTooSmall => "pixel slice is too small for the framebuffer",
        })
    }
}

impl core::error::Error for FramebufferError {}

/// A nonempty, tightly packed RGB565 framebuffer in row-major order.
#[derive(Debug)]
pub struct Framebuffer<'a> {
    width: usize,
    height: usize,
    pixels: &'a mut [u16],
}

impl<'a> Framebuffer<'a> {
    /// Creates a framebuffer over the first `width * height` pixels.
    ///
    /// # Errors
    ///
    /// Rejects zero dimensions, an overflowing area or an undersized slice.
    #[inline]
    pub fn new(
        width: usize,
        height: usize,
        pixels: &'a mut [u16],
    ) -> Result<Self, FramebufferError> {
        let len = width
            .checked_mul(height)
            .ok_or(FramebufferError::AreaOverflow)?;
        if len == 0 {
            return Err(FramebufferError::Empty);
        }
        Ok(Self {
            width,
            height,
            pixels: pixels
                .get_mut(..len)
                .ok_or(FramebufferError::BufferTooSmall)?,
        })
    }

    /// Number of pixels per row.
    pub const fn width(&self) -> usize {
        self.width
    }

    /// Number of rows.
    pub const fn height(&self) -> usize {
        self.height
    }

    /// All visible pixels, excluding spare storage.
    pub fn pixels(&self) -> &[u16] {
        self.pixels
    }

    /// All visible pixels for bulk updates.
    pub fn pixels_mut(&mut self) -> &mut [u16] {
        self.pixels
    }

    /// Borrows a single row for horizontal spans.
    ///
    /// # Panics
    ///
    /// Panics if `y >= self.height()`.
    #[inline]
    pub fn row_mut(&mut self, y: usize) -> &mut [u16] {
        assert!(y < self.height, "row outside framebuffer");
        let start = y * self.width;
        &mut self.pixels[start..start + self.width]
    }

    /// Fills the framebuffer with one color.
    pub fn fill(&mut self, color: Rgb565) {
        self.pixels.fill(color.0);
    }

    /// Sets one pixel, ignoring out-of-bounds coordinates.
    pub fn set(&mut self, x: usize, y: usize, color: Rgb565) {
        if x < self.width && y < self.height {
            self.pixels[y * self.width + x] = color.0;
        }
    }

    /// Reads one pixel.
    pub fn get(&self, x: usize, y: usize) -> Option<Rgb565> {
        if x < self.width && y < self.height {
            Some(Rgb565(self.pixels[y * self.width + x]))
        } else {
            None
        }
    }
}

/// A 3D point or direction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    #[inline]
    pub fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    #[inline]
    pub fn cross(self, other: Self) -> Self {
        Self::new(
            self.y * other.z - self.z * other.y,
            self.z * other.x - self.x * other.z,
            self.x * other.y - self.y * other.x,
        )
    }
}

impl core::ops::Sub for Vec3 {
    type Output = Self;

    #[inline]
    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y, self.z - other.z)
    }
}

/// A model transform: rotation plus translation.
#[derive(Debug, Clone, Copy)]
pub struct Transform {
    pub rotation: [[f32; 3]; 3],
    pub translation: Vec3,
}

impl Transform {
    pub const fn identity() -> Self {
        Self {
            rotation: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            translation: Vec3::new(0.0, 0.0, 0.0),
        }
    }

    #[inline]
    pub fn apply(self, point: Vec3) -> Vec3 {
        let r = self.rotation;
        Vec3::new(
            r[0][0] * point.x + r[0][1] * point.y + r[0][2] * point.z + self.translation.x,
            r[1][0] * point.x + r[1][1] * point.y + r[1][2] * point.z + self.translation.y,
            r[2][0] * point.x + r[2][1] * point.y + r[2][2] * point.z + self.translation.z,
        )
    }
}

/// A perspective camera.
#[derive(Debug, Clone, Copy)]
pub struct Camera {
    pub position: Vec3,
    pub focal_length: f32,
}

impl Camera {
    pub const fn new(position: Vec3, focal_length: f32) -> Self {
        Self {
            position,
            focal_length,
        }
    }

    /// Projects a world-space point into screen space.
    pub fn project(self, point: Vec3, width: usize, height: usize) -> Option<ScreenVertex> {
        self.project_with_inverse(point, width, height)
            .map(|(vertex, _)| vertex)
    }

    /// Projects a shared mesh vertex once for [`rasterize_front_face`].
    ///
    /// Returns `None` at or behind the near plane, for nonfinite projections,
    /// or when either rounded screen coordinate is outside [-256, 256).
    #[inline]
    pub fn project_raster(self, point: Vec3, width: usize, height: usize) -> Option<RasterVertex> {
        let (vertex, inverse) = self.project_with_inverse(point, width, height)?;
        RasterVertex::new(vertex, inverse)
    }

    #[inline]
    fn project_with_inverse(
        self,
        point: Vec3,
        width: usize,
        height: usize,
    ) -> Option<(ScreenVertex, f32)> {
        let relative = point - self.position;
        if relative.z <= NEAR_PLANE || !relative.z.is_finite() {
            return None;
        }

        let half_width = width as f32 * 0.5;
        let half_height = height as f32 * 0.5;
        let inverse = 1.0 / relative.z;
        let scale = self.focal_length * inverse;
        Some((
            ScreenVertex {
                x: half_width + relative.x * scale,
                y: half_height - relative.y * scale,
                z: relative.z,
            },
            inverse,
        ))
    }
}

/// A projected vertex.
#[derive(Debug, Clone, Copy)]
pub struct ScreenVertex {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// A mesh vertex with a flat color.
#[derive(Debug, Clone, Copy)]
pub struct Vertex {
    pub position: Vec3,
    pub color: Rgb565,
}

/// A triangle face, indexing three mesh vertices.
#[derive(Debug, Clone, Copy)]
pub struct Face {
    pub indices: [u16; 3],
}

/// Invalid input to [`Mesh::new`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeshError {
    /// A vertex contains NaN or infinity.
    InvalidPosition,
    /// A face refers to a missing vertex.
    InvalidIndex,
}

impl core::fmt::Display for MeshError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::InvalidPosition => "mesh vertex position must be finite",
            Self::InvalidIndex => "face index outside the vertex slice",
        })
    }
}

impl core::error::Error for MeshError {}

/// A validated triangle mesh. Reuse it across calls to [`render_mesh`].
#[derive(Debug, Clone, Copy)]
pub struct Mesh<'a> {
    vertices: &'a [Vertex],
    faces: &'a [Face],
}

impl<'a> Mesh<'a> {
    /// Checks and borrows both slices without allocating.
    ///
    /// # Errors
    ///
    /// Rejects nonfinite positions and indices outside `vertices`.
    pub fn new(vertices: &'a [Vertex], faces: &'a [Face]) -> Result<Self, MeshError> {
        for vertex in vertices {
            let Vec3 { x, y, z } = vertex.position;
            if !x.is_finite() || !y.is_finite() || !z.is_finite() {
                return Err(MeshError::InvalidPosition);
            }
        }
        for face in faces {
            if face
                .indices
                .iter()
                .any(|&i| usize::from(i) >= vertices.len())
            {
                return Err(MeshError::InvalidIndex);
            }
        }
        Ok(Self { vertices, faces })
    }

    /// Model-space positions and flat colors.
    pub const fn vertices(&self) -> &'a [Vertex] {
        self.vertices
    }

    /// Triangles indexing [`Self::vertices`].
    pub const fn faces(&self) -> &'a [Face] {
        self.faces
    }
}

/// A projected triangle ready for rasterization.
#[derive(Debug, Clone, Copy)]
pub struct ScreenTriangle {
    pub a: ScreenVertex,
    pub b: ScreenVertex,
    pub c: ScreenVertex,
    pub color: Rgb565,
}

const SUBPIXEL: i32 = 64;
const HALF: i32 = SUBPIXEL / 2;
const DEPTH_BITS: u32 = 14;
const DEPTH_UNIT: f32 = (1 << DEPTH_BITS) as f32;

/// Cached screen coordinates in 1/64 pixels and scaled reciprocal depth.
/// Fill a scratch array with [`Camera::project_raster`] before drawing faces.
#[derive(Clone, Copy, Debug, Default)]
pub struct RasterVertex {
    x: i16,
    y: i16,
    reciprocal: f32,
}

impl RasterVertex {
    #[inline]
    fn new(vertex: ScreenVertex, inverse: f32) -> Option<Self> {
        // With 15-bit signed coordinates each product in an edge determinant
        // fits in 30 bits, leaving room for the subtraction and coverage bias.
        let point = Point::snap(vertex);
        if !(-16384..16384).contains(&point.x)
            || !(-16384..16384).contains(&point.y)
            || !vertex.x.is_finite()
            || !vertex.y.is_finite()
        {
            return None;
        }
        Some(Self {
            x: point.x as i16,
            y: point.y as i16,
            reciprocal: RECIPROCAL_SCALE * inverse,
        })
    }

    fn point(self) -> Point {
        Point {
            x: self.x.into(),
            y: self.y.into(),
        }
    }
}

#[derive(Clone, Copy)]
struct Point {
    x: i32,
    y: i32,
}

impl Point {
    fn snap(vertex: ScreenVertex) -> Self {
        let snap = |v: f32| (v * SUBPIXEL as f32 + 0.5_f32.copysign(v)) as i32;
        Self {
            x: snap(vertex.x),
            y: snap(vertex.y),
        }
    }

    fn edge(self, b: Self, p: Self) -> i32 {
        (b.x - self.x) * (p.y - self.y) - (b.y - self.y) * (p.x - self.x)
    }
}

// Edge values increase toward the interior after winding normalization.
struct Edge {
    start: i32,
    dx: i32,
    dy: i32,
}

impl Edge {
    fn new(a: Point, b: Point, origin: Point) -> Self {
        let dx = a.y - b.y;
        let dy = b.x - a.x;
        // For a downward Y axis, a top edge runs right and a left edge runs up.
        // Bias the opposite edges by one exact unit to give each shared sample
        // a single owner. Discard fractional bits only after applying the bias.
        let exclusive = dx < 0 || (dx == 0 && dy < 0);
        Self {
            start: (a.edge(b, origin) - i32::from(exclusive)) >> SUBPIXEL.ilog2(),
            dx,
            dy,
        }
    }
}

/// Rasterizes a projected triangle and returns the number of pixels written.
///
/// Clear depth to `u16::MAX` before a frame. Interpolate reciprocal camera
/// distance, which is linear in screen space. Reject nonfinite inputs and
/// triangles that cross the near plane. Pixel centers on shared edges belong
/// to the triangle with a top or left edge there, independent of winding.
///
/// # Panics
///
/// Panics if the depth buffer and framebuffer dimensions differ.
pub fn rasterize_triangle(
    fb: &mut Framebuffer<'_>,
    depth: &mut [u16],
    triangle: ScreenTriangle,
) -> u32 {
    assert_eq!(depth.len(), fb.pixels.len(), "depth buffer size mismatch");

    let vertices = [triangle.a, triangle.b, triangle.c];
    if vertices
        .iter()
        .any(|v| !v.x.is_finite() || !v.y.is_finite() || !v.z.is_finite() || v.z < NEAR_PLANE)
    {
        return 0;
    }
    let [Some(a), Some(b), Some(c)] = vertices.map(|v| RasterVertex::new(v, 1.0 / v.z)) else {
        return rasterize_wide(fb, depth, triangle);
    };
    rasterize_fixed::<false>(fb, depth, [a, b, c], triangle.color)
}

/// Draws one front face using cached [`Camera::project_raster`] vertices.
/// A front face has negative signed area in screen coordinates (Y down).
/// Clear depth to `u16::MAX` before the frame.
///
/// # Panics
///
/// Panics if the depth buffer and framebuffer dimensions differ.
pub fn rasterize_front_face(
    fb: &mut Framebuffer<'_>,
    depth: &mut [u16],
    vertices: [RasterVertex; 3],
    color: Rgb565,
) {
    assert_eq!(depth.len(), fb.pixels.len(), "depth buffer size mismatch");
    rasterize_fixed::<true>(fb, depth, vertices, color);
}

#[inline]
fn rasterize_fixed<const FRONT_ONLY: bool>(
    fb: &mut Framebuffer<'_>,
    depth: &mut [u16],
    vertices: [RasterVertex; 3],
    color: Rgb565,
) -> u32 {
    let [a, mut b, mut c] = vertices.map(RasterVertex::point);
    let mut area = a.edge(b, c);
    if area == 0 || (FRONT_ONLY && area > 0) {
        return 0;
    }

    let bounds = |a: i32, b: i32, c: i32, limit: usize| {
        let start = (a.min(b).min(c) + HALF - 1).max(0) / SUBPIXEL;
        let end = (a.max(b).max(c) + HALF).max(0) / SUBPIXEL;
        (start as usize, (end as usize).min(limit))
    };
    let (x_start, x_end) = bounds(a.x, b.x, c.x, fb.width);
    let (y_start, y_end) = bounds(a.y, b.y, c.y, fb.height);
    if x_start >= x_end || y_start >= y_end {
        return 0;
    }

    let [za, mut zb, mut zc] = vertices.map(|v| v.reciprocal);
    if area < 0 {
        core::mem::swap(&mut b, &mut c);
        core::mem::swap(&mut zb, &mut zc);
        area = -area;
    }

    let origin = Point {
        x: x_start as i32 * SUBPIXEL + HALF,
        y: y_start as i32 * SUBPIXEL + HALF,
    };
    let mut ab = Edge::new(a, b, origin);
    let mut bc = Edge::new(b, c, origin);
    let mut ca = Edge::new(c, a, origin);

    // Reciprocal depth is affine in screen space. The edge biases are only
    // for coverage, so evaluate the plane relative to vertex A.
    let inverse_area = -1.0 / area as f32;
    let db = (zb - za) * inverse_area;
    let dc = (zc - za) * inverse_area;
    let dx = db * ca.dx as f32 + dc * ab.dx as f32;
    let dy = db * ca.dy as f32 + dc * ab.dy as f32;
    let row_z = u16::MAX as f32 - za + dx * (origin.x - a.x) as f32 + dy * (origin.y - a.y) as f32;
    let step_x = dx * SUBPIXEL as f32;
    let step_y = dy * SUBPIXEL as f32;
    // Q14 retains sub-unit slopes across the watch face. A very thin triangle
    // can put the first sample or one step outside the signed fixed-point range.
    const LIMIT: f32 = 131072.0;
    if row_z.abs() >= LIMIT || step_x.abs() >= LIMIT || step_y.abs() >= LIMIT {
        let [a, b, c] = vertices.map(|v| ScreenVertex {
            x: v.x as f32 / SUBPIXEL as f32,
            y: v.y as f32 / SUBPIXEL as f32,
            z: RECIPROCAL_SCALE / v.reciprocal,
        });
        return rasterize_wide(fb, depth, ScreenTriangle { a, b, c, color });
    }
    let mut row_z = (row_z * DEPTH_UNIT) as i32;
    let step_x = (step_x * DEPTH_UNIT) as i32;
    let step_y = (step_y * DEPTH_UNIT) as i32;
    let mut written = 0;
    for y in y_start..y_end {
        let row = y * fb.width + x_start..y * fb.width + x_end;
        let colors = &mut fb.pixels[row.clone()];
        let keys = &mut depth[row];
        let (mut e0, mut e1, mut e2) = (ab.start, bc.start, ca.start);
        let mut z = row_z;
        for x in 0..keys.len() {
            if e0 | e1 | e2 >= 0 {
                let key = (z >> DEPTH_BITS).max(0);
                if key < i32::from(keys[x]) {
                    colors[x] = color.0;
                    keys[x] = key as u16;
                    written += 1;
                }
            }
            e0 += ab.dx;
            e1 += bc.dx;
            e2 += ca.dx;
            // Off-triangle extrapolations can wrap. Addition modulo 2^32
            // restores the correct value by the first covered pixel.
            z = z.wrapping_add(step_x);
        }
        ab.start += ab.dy;
        bc.start += bc.dy;
        ca.start += ca.dy;
        row_z = row_z.wrapping_add(step_y);
    }
    written
}

// Keep finite projections outside the fixed-point guard band renderable. Form
// edge equations symmetrically so reversing an edge negates the same terms.
#[cold]
fn rasterize_wide(fb: &mut Framebuffer<'_>, depth: &mut [u16], triangle: ScreenTriangle) -> u32 {
    fn edge(a: ScreenVertex, b: ScreenVertex, x: f32, y: f32) -> f32 {
        (b.y - y) * (a.x - x) - (b.x - x) * (a.y - y)
    }
    let mut vertices = [triangle.a, triangle.b, triangle.c];
    for v in &mut vertices {
        let snapped = Point::snap(*v);
        if v.x.abs() < 65536.0 {
            v.x = snapped.x as f32 / SUBPIXEL as f32;
        }
        if v.y.abs() < 65536.0 {
            v.y = snapped.y as f32 / SUBPIXEL as f32;
        }
    }
    let [a, mut b, mut c] = vertices;
    let area = edge(a, b, c.x, c.y);
    if !area.is_normal() {
        return 0;
    }
    if area < 0.0 {
        core::mem::swap(&mut b, &mut c);
    }
    let bounds = |a: f32, b: f32, c: f32, limit: usize| {
        a.min(b).min(c) as usize..((a.max(b).max(c) + 1.0) as usize).min(limit)
    };
    let edges = [(b, c), (c, a), (a, b)];
    let inclusive = edges.map(|(a, b)| a.y > b.y || (a.y == b.y && b.x > a.x));
    let [za, zb, zc] = [a, b, c].map(|v| RECIPROCAL_SCALE / v.z / area.abs());
    let mut written = 0;
    for y in bounds(a.y, b.y, c.y, fb.height) {
        for x in bounds(a.x, b.x, c.x, fb.width) {
            let weights = edges.map(|(a, b)| edge(a, b, x as f32 + 0.5, y as f32 + 0.5));
            if (0..3).all(|i| weights[i] > 0.0 || (weights[i] == 0.0 && inclusive[i])) {
                let z = weights[0] * za + weights[1] * zb + weights[2] * zc;
                let key = (u16::MAX as f32 - z) as u16;
                let index = y * fb.width + x;
                if key < depth[index] {
                    fb.pixels[index] = triangle.color.0;
                    depth[index] = key;
                    written += 1;
                }
            }
        }
    }
    written
}

/// Renders a mesh with backface culling and a z-buffer.
///
/// # Panics
///
/// Panics if a triangle reaches rasterization with a mismatched depth buffer.
pub fn render_mesh(
    fb: &mut Framebuffer<'_>,
    depth: &mut [u16],
    mesh: &Mesh<'_>,
    camera: Camera,
    transform: Transform,
) -> u32 {
    let mut written = 0;

    for face in mesh.faces {
        let va = mesh.vertices[face.indices[0] as usize];
        let vb = mesh.vertices[face.indices[1] as usize];
        let vc = mesh.vertices[face.indices[2] as usize];

        let pa = transform.apply(va.position);
        let pb = transform.apply(vb.position);
        let pc = transform.apply(vc.position);

        let normal = (pb - pa).cross(pc - pa);
        let view = pa - camera.position;
        if normal.dot(view) >= 0.0 {
            continue;
        }

        let sa = camera.project(pa, fb.width, fb.height);
        let sb = camera.project(pb, fb.width, fb.height);
        let sc = camera.project(pc, fb.width, fb.height);

        if let (Some(a), Some(b), Some(c)) = (sa, sb, sc) {
            let triangle = ScreenTriangle {
                a,
                b,
                c,
                color: va.color,
            };
            written += rasterize_triangle(fb, depth, triangle);
        }
    }

    written
}

/// Upscales a framebuffer by 2x using nearest-neighbor replication.
///
/// # Panics
///
/// Panics unless each destination dimension is twice the source dimension.
pub fn upscale_2x(src: &Framebuffer<'_>, dst: &mut Framebuffer<'_>) {
    assert_eq!(dst.width, src.width * 2, "destination width must be 2x");
    assert_eq!(dst.height, src.height * 2, "destination height must be 2x");

    for (y, row) in src.pixels.chunks_exact(src.width).enumerate() {
        let dy = y * 2;
        for (x, &color) in row.iter().enumerate() {
            let dx = x * 2;
            let base = dy * dst.width + dx;
            dst.pixels[base] = color;
            dst.pixels[base + 1] = color;
            dst.pixels[base + dst.width] = color;
            dst.pixels[base + dst.width + 1] = color;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vertex(x: f32, y: f32, z: f32) -> ScreenVertex {
        ScreenVertex { x, y, z }
    }

    #[test]
    fn framebuffer_rejects_invalid_layouts_before_slicing() {
        let mut pixels = [0; 4];
        for (width, height, error) in [
            (0, 1, FramebufferError::Empty),
            (1, 0, FramebufferError::Empty),
            (usize::MAX / 2 + 2, 2, FramebufferError::AreaOverflow),
            (2, 3, FramebufferError::BufferTooSmall),
        ] {
            assert_eq!(
                Framebuffer::new(width, height, &mut pixels).unwrap_err(),
                error
            );
        }
    }

    #[test]
    fn framebuffer_views_preserve_dimensions_and_spare_storage() {
        let mut pixels = [7; 8];
        let mut fb = Framebuffer::new(3, 2, &mut pixels).unwrap();
        assert_eq!((fb.width(), fb.height()), (3, 2));
        fb.pixels_mut().fill(0);
        fb.row_mut(1).fill(1);
        fb.set(2, 1, Rgb565(2));
        fb.set(3, 0, Rgb565(3));
        fb.set(0, usize::MAX, Rgb565(4));
        assert_eq!(fb.get(2, 1), Some(Rgb565(2)));
        assert_eq!(fb.get(0, 2), None);
        assert_eq!(fb.pixels(), [0, 0, 0, 1, 1, 2]);
        assert_eq!(pixels, [0, 0, 0, 1, 1, 2, 7, 7]);
    }

    #[test]
    fn shared_edges_have_one_owner_at_subpixel_offsets() {
        // Move a pair of triangles through pixel centers. Clear depth before
        // the second face so a double draw cannot hide behind a depth tie.
        for step in -31..=32 {
            let offset = step as f32 / 64.0;
            let corner = |x, y| vertex(x + offset, y + offset, 2.0);
            let [a, b, c, d] = [
                corner(0.0, 0.0),
                corner(4.0, 0.0),
                corner(4.0, 4.0),
                corner(0.0, 4.0),
            ];
            for pair in [[[a, b, c], [a, c, d]], [[d, c, a], [a, b, c]]] {
                let mut pixels = [0; 16];
                let mut fb = Framebuffer::new(4, 4, &mut pixels).unwrap();
                let mut count = 0;
                for [a, b, c] in pair {
                    let face = ScreenTriangle {
                        a,
                        b,
                        c,
                        color: Rgb565(1),
                    };
                    count += rasterize_triangle(&mut fb, &mut [u16::MAX; 16], face);
                }
                assert_eq!(count, 16);
                assert_eq!(pixels, [1; 16]);
            }
        }
    }

    #[test]
    fn cached_projection_matches_two_sided_rasterization_and_rejects_backfaces() {
        let camera = Camera::new(Vec3::new(0.0, 0.0, 0.0), 15.0);
        let points = [
            Vec3::new(-1.0, -0.9, 2.0),
            Vec3::new(0.8, -1.0, 3.0),
            Vec3::new(0.4, 1.0, 4.0),
        ];
        let [a, b, c] = points.map(|p| camera.project(p, 16, 16).unwrap());
        let mut expected = [0; 256];
        let mut keys = [u16::MAX; 256];
        let color = Rgb565(123);
        let count = rasterize_triangle(
            &mut Framebuffer::new(16, 16, &mut expected).unwrap(),
            &mut keys,
            ScreenTriangle { a, b, c, color },
        );
        assert!(count > 0);
        let [a, b, c] = points.map(|p| camera.project_raster(p, 16, 16).unwrap());
        let mut pixels = [0; 256];
        let mut depth = [u16::MAX; 256];
        let mut fb = Framebuffer::new(16, 16, &mut pixels).unwrap();
        rasterize_front_face(&mut fb, &mut depth, [a, c, b], color);
        assert_eq!(depth, [u16::MAX; 256]);
        rasterize_front_face(&mut fb, &mut depth, [a, b, c], color);
        assert_eq!(pixels, expected);
        assert_eq!(depth, keys);
    }

    #[test]
    fn incremental_depth_matches_direct_barycentric_evaluation() {
        let mut state = 17u32;
        let mut coordinate = || {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (state >> 16) as f32 / 2048.0 - 8.0
        };
        for _ in 0..500 {
            let face = ScreenTriangle {
                a: vertex(coordinate(), coordinate(), 0.4),
                b: vertex(coordinate(), coordinate(), 2.0),
                c: vertex(coordinate(), coordinate(), 9.0),
                color: Rgb565(1),
            };
            let mut pixels = [0; 256];
            let mut expected = [0; 256];
            let mut depth = [u16::MAX; 256];
            let mut keys = [u16::MAX; 256];
            rasterize_triangle(
                &mut Framebuffer::new(16, 16, &mut pixels).unwrap(),
                &mut depth,
                face,
            );
            rasterize_wide(
                &mut Framebuffer::new(16, 16, &mut expected).unwrap(),
                &mut keys,
                face,
            );
            assert_eq!(pixels, expected, "{face:?}");
            for (actual, reference) in depth.into_iter().zip(keys) {
                assert!(
                    actual.abs_diff(reference) <= 1,
                    "{face:?}: {actual} vs {reference}"
                );
            }
        }
    }

    #[test]
    fn wide_and_invalid_projections_are_handled_before_integer_edge_math() {
        let mut pixels = [0; 16];
        let mut depth = [u16::MAX; 16];
        let mut fb = Framebuffer::new(4, 4, &mut pixels).unwrap();
        let face = ScreenTriangle {
            a: vertex(-500.0, -500.0, 1.0),
            b: vertex(1000.0, -500.0, 2.0),
            c: vertex(-500.0, 1000.0, 3.0),
            color: Rgb565(1),
        };
        for a in [
            vertex(f32::NAN, 0.0, 1.0),
            vertex(0.0, f32::INFINITY, 2.0),
            vertex(0.0, 0.0, 0.01),
            face.b,
        ] {
            assert_eq!(
                rasterize_triangle(&mut fb, &mut depth, ScreenTriangle { a, ..face }),
                0
            );
        }
        assert_eq!(rasterize_triangle(&mut fb, &mut depth, face), 16);
    }

    #[test]
    fn rgb565_packs_primary_colors() {
        assert_eq!(Rgb565::from_rgb(255, 0, 0).0, 0xf800);
        assert_eq!(Rgb565::from_rgb(0, 255, 0).0, 0x07e0);
        assert_eq!(Rgb565::from_rgb(0, 0, 255).0, 0x001f);
    }

    #[test]
    fn full_screen_triangle_covers_framebuffer() {
        let mut pixels = [0u16; 16];
        let mut depth = [u16::MAX; 16];
        let mut fb = Framebuffer::new(4, 4, &mut pixels).unwrap();
        let triangle = ScreenTriangle {
            a: ScreenVertex {
                x: -1.0,
                y: -1.0,
                z: 1.0,
            },
            b: ScreenVertex {
                x: 9.0,
                y: -1.0,
                z: 1.0,
            },
            c: ScreenVertex {
                x: -1.0,
                y: 9.0,
                z: 1.0,
            },
            color: Rgb565::from_rgb(255, 0, 0),
        };
        let written = rasterize_triangle(&mut fb, &mut depth, triangle);
        assert_eq!(written, 16);
        assert!(fb.pixels.iter().all(|&pixel| pixel == 0xf800));
    }

    #[test]
    fn depth_buffer_rejects_farther_pixels() {
        let mut pixels = [0u16; 16];
        let mut depth = [u16::MAX; 16];
        let mut fb = Framebuffer::new(4, 4, &mut pixels).unwrap();

        let near = ScreenTriangle {
            a: ScreenVertex {
                x: -1.0,
                y: -1.0,
                z: 1.0,
            },
            b: ScreenVertex {
                x: 9.0,
                y: -1.0,
                z: 1.0,
            },
            c: ScreenVertex {
                x: -1.0,
                y: 9.0,
                z: 1.0,
            },
            color: Rgb565::from_rgb(255, 0, 0),
        };
        let far = ScreenTriangle {
            a: ScreenVertex {
                x: -1.0,
                y: -1.0,
                z: 5.0,
            },
            b: ScreenVertex {
                x: 9.0,
                y: -1.0,
                z: 5.0,
            },
            c: ScreenVertex {
                x: -1.0,
                y: 9.0,
                z: 5.0,
            },
            color: Rgb565::from_rgb(0, 0, 255),
        };

        assert_eq!(rasterize_triangle(&mut fb, &mut depth, near), 16);
        assert_eq!(rasterize_triangle(&mut fb, &mut depth, far), 0);
        assert!(fb.pixels.iter().all(|&pixel| pixel == 0xf800));
    }

    #[test]
    fn perspective_depth_preserves_occlusion_in_both_draw_orders() {
        let near = ScreenTriangle {
            a: ScreenVertex {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
            b: ScreenVertex {
                x: 2.0,
                y: 0.0,
                z: 9.0,
            },
            c: ScreenVertex {
                x: 0.0,
                y: 2.0,
                z: 9.0,
            },
            color: Rgb565(1),
        };
        // At (0.5, 0.5) reciprocal interpolation yields z=1.8. Linear
        // interpolation of camera-space z would incorrectly give z=5.
        let far = ScreenTriangle {
            a: ScreenVertex { z: 3.0, ..near.a },
            b: ScreenVertex { z: 3.0, ..near.b },
            c: ScreenVertex { z: 3.0, ..near.c },
            color: Rgb565(2),
        };
        for order in [[near, far], [far, near]] {
            let mut pixels = [0];
            let mut depth = [u16::MAX];
            let mut fb = Framebuffer::new(1, 1, &mut pixels).unwrap();
            for triangle in order {
                rasterize_triangle(&mut fb, &mut depth, triangle);
            }
            assert_eq!(pixels[0], 1);
        }
    }

    #[test]
    fn upscale_replicates_pixels() {
        let mut src_pixels = [1u16, 2, 3, 4];
        let mut dst_pixels = [0u16; 16];
        let src = Framebuffer::new(2, 2, &mut src_pixels).unwrap();
        let mut dst = Framebuffer::new(4, 4, &mut dst_pixels).unwrap();
        upscale_2x(&src, &mut dst);
        assert_eq!(dst.pixels, [1, 1, 2, 2, 1, 1, 2, 2, 3, 3, 4, 4, 3, 3, 4, 4]);
    }

    #[test]
    fn projection_rejects_behind_camera() {
        let camera = Camera::new(Vec3::new(0.0, 0.0, 0.0), 100.0);
        assert!(
            camera
                .project(Vec3::new(0.0, 0.0, -1.0), 233, 233)
                .is_none()
        );
        assert!(camera.project(Vec3::new(0.0, 0.0, 1.0), 233, 233).is_some());
    }

    #[test]
    fn mesh_checks_all_indices_and_positions_before_drawing() {
        let vertex = Vertex {
            position: Vec3::new(0.0, 0.0, 0.0),
            color: Rgb565(0),
        };
        let vertices = [vertex; 3];
        for indices in [[3, 1, 2], [0, u16::MAX, 2], [0, 1, 3]] {
            assert_eq!(
                Mesh::new(&vertices, &[Face { indices }]).unwrap_err(),
                MeshError::InvalidIndex
            );
        }
        for position in [
            Vec3::new(f32::NAN, 0.0, 0.0),
            Vec3::new(0.0, f32::INFINITY, 0.0),
            Vec3::new(0.0, 0.0, f32::NEG_INFINITY),
        ] {
            assert_eq!(
                Mesh::new(&[Vertex { position, ..vertex }], &[]).unwrap_err(),
                MeshError::InvalidPosition
            );
        }
    }

    #[test]
    fn render_mesh_draws_a_front_facing_triangle() {
        let vertices = [
            Vertex {
                position: Vec3::new(-1.0, -1.0, 0.0),
                color: Rgb565::from_rgb(255, 255, 255),
            },
            Vertex {
                position: Vec3::new(0.0, 1.0, 0.0),
                color: Rgb565::from_rgb(255, 255, 255),
            },
            Vertex {
                position: Vec3::new(1.0, -1.0, 0.0),
                color: Rgb565::from_rgb(255, 255, 255),
            },
        ];
        let faces = [Face { indices: [0, 1, 2] }];
        let mesh = Mesh::new(&vertices, &faces).unwrap();
        assert_eq!(mesh.vertices().len(), 3);
        assert_eq!(mesh.faces()[0].indices, [0, 1, 2]);

        let mut pixels = [0u16; 64];
        let mut depth = [u16::MAX; 64];
        let mut fb = Framebuffer::new(8, 8, &mut pixels).unwrap();
        let camera = Camera::new(Vec3::new(0.0, 0.0, -5.0), 100.0);
        let written = render_mesh(&mut fb, &mut depth, &mesh, camera, Transform::identity());
        assert!(written > 0);
    }
}
