#![no_std]
#![forbid(unsafe_code)]

//! Compact mesh and animation asset format for Familiar.
//!
//! The host baker produces indexed triangles with per-vertex colors and bone
//! IDs. The application build reads the asset and prepares static render data.
//!
//! ```
//! use familiar_assets::{Bone, MeshBuilder, encode_asset, parse_asset};
//!
//! let mut builder = MeshBuilder::new();
//! builder.push_uv_sphere([0.0; 3], 1.0, 0xf800, 0, 4, 8)?;
//! let mesh = builder.build();
//! let bones = [Bone { center: [0.0; 3], radius: 1.0 }];
//! let bytes = encode_asset(&mesh, &bones)?;
//! let asset = parse_asset(&bytes)?;
//! assert_eq!(asset.mesh(), &mesh);
//! assert_eq!(asset.bones(), bones);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

extern crate alloc;

#[cfg(test)]
extern crate std;

use alloc::vec::Vec;

/// Render vertices are in world space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    pub position: [f32; 3],
    pub color: u16,
    pub bone: u8,
}

impl Vertex {
    fn has_finite_position(&self) -> bool {
        self.position.iter().all(|axis| axis.is_finite())
    }
}

/// One triangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Face {
    pub indices: [u16; 3],
    pub bone: u8,
}

impl Face {
    fn indices_in_bounds(&self, vertex_count: usize) -> bool {
        self.indices.iter().all(|&i| usize::from(i) < vertex_count)
    }
}

/// Finite vertices and triangles that index them. Bone IDs are checked
/// against a specific table by [`MeshAsset::new`] and [`encode_asset`].
#[derive(Debug, Clone, PartialEq)]
pub struct Mesh {
    vertices: Vec<Vertex>,
    faces: Vec<Face>,
}

/// A skeletal bone with a spherical influence radius.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bone {
    pub center: [f32; 3],
    pub radius: f32,
}

/// Axis-aligned mesh bounds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl Bounds {
    pub fn center(self) -> [f32; 3] {
        [
            (self.min[0] + self.max[0]) * 0.5,
            (self.min[1] + self.max[1]) * 0.5,
            (self.min[2] + self.max[2]) * 0.5,
        ]
    }

    pub fn size(self) -> [f32; 3] {
        [
            self.max[0] - self.min[0],
            self.max[1] - self.min[1],
            self.max[2] - self.min[2],
        ]
    }
}

/// Camera and viewport for projection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub camera: [f32; 3],
    pub focus: [f32; 3],
    pub scale: f32,
    pub width: u16,
    pub height: u16,
}

impl View {
    pub const fn new(
        camera: [f32; 3],
        focus: [f32; 3],
        scale: f32,
        width: u16,
        height: u16,
    ) -> Self {
        Self {
            camera,
            focus,
            scale,
            width,
            height,
        }
    }
}

/// Projected vertex in screen space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProjectedVertex {
    pub x: f32,
    pub y: f32,
    pub depth: f32,
}

/// A projected triangle ready for rasterization.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClippedTriangle {
    pub a: ProjectedVertex,
    pub b: ProjectedVertex,
    pub c: ProjectedVertex,
    pub bone: u8,
}

/// Geometry construction failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetsError {
    InvalidGeometry,
    TooManyVertices,
}

impl core::fmt::Display for AssetsError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::InvalidGeometry => "invalid geometry or triangle index",
            Self::TooManyVertices => "vertex count exceeds the mesh limit",
        })
    }
}

impl core::error::Error for AssetsError {}

/// Binary asset magic.
pub const ASSET_MAGIC: &[u8; 8] = b"FAMMESH1";

/// A mesh paired with a validated bone table.
#[derive(Debug, Clone, PartialEq)]
pub struct MeshAsset {
    mesh: Mesh,
    bones: Vec<Bone>,
}

impl MeshAsset {
    /// Pairs a mesh with its bone table using the same checks as [`encode_asset`].
    ///
    /// # Errors
    ///
    /// Rejects counts outside the file format, missing bones, nonfinite
    /// centers and nonpositive or nonfinite radii.
    pub fn new(mesh: Mesh, bones: Vec<Bone>) -> Result<Self, AssetFormatError> {
        validate_asset(&mesh, &bones)?;
        Ok(Self { mesh, bones })
    }

    /// Geometry whose bone IDs index [`Self::bones`].
    pub fn mesh(&self) -> &Mesh {
        &self.mesh
    }

    /// Bones in ID order.
    pub fn bones(&self) -> &[Bone] {
        &self.bones
    }
}

/// Asset encode/decode failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetFormatError {
    TooManyVertices,
    TooManyFaces,
    TooManyBones,
    TooShort,
    BadMagic,
    Truncated,
    InvalidIndex,
    InvalidBone,
    InvalidGeometry,
    TrailingData,
}

impl core::fmt::Display for AssetFormatError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::TooManyVertices => "vertex count exceeds u16",
            Self::TooManyFaces => "face count exceeds u16",
            Self::TooManyBones => "bone count exceeds u8",
            Self::TooShort => "missing mesh header",
            Self::BadMagic => "unexpected mesh format",
            Self::Truncated => "incomplete mesh payload",
            Self::InvalidIndex => "face refers to a missing vertex",
            Self::InvalidBone => "vertex or face refers to a missing bone",
            Self::InvalidGeometry => "nonfinite geometry or nonpositive bone radius",
            Self::TrailingData => "extra bytes after the bone table",
        })
    }
}

impl core::error::Error for AssetFormatError {}

/// Builds meshes incrementally.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MeshBuilder {
    vertices: Vec<Vertex>,
    faces: Vec<Face>,
}

impl MeshBuilder {
    pub fn new() -> Self {
        Self {
            vertices: Vec::new(),
            faces: Vec::new(),
        }
    }

    /// Appends one vertex and returns its index.
    ///
    /// # Errors
    ///
    /// Rejects nonfinite positions and vertex counts that exceed `u16`.
    pub fn push_vertex(&mut self, vertex: Vertex) -> Result<u16, AssetsError> {
        if !vertex.has_finite_position() {
            return Err(AssetsError::InvalidGeometry);
        }
        if self.vertices.len() >= u16::MAX as usize {
            return Err(AssetsError::TooManyVertices);
        }
        let index = self.vertices.len() as u16;
        self.vertices.push(vertex);
        Ok(index)
    }

    /// Appends one face using existing vertex indices.
    ///
    /// # Errors
    ///
    /// Rejects any index that has no corresponding vertex.
    pub fn push_triangle(&mut self, a: u16, b: u16, c: u16, bone: u8) -> Result<(), AssetsError> {
        let face = Face {
            indices: [a, b, c],
            bone,
        };
        if !face.indices_in_bounds(self.vertices.len()) {
            return Err(AssetsError::InvalidGeometry);
        }
        self.faces.push(face);
        Ok(())
    }

    /// Adds a UV sphere with `rings` latitude bands and `segments` longitude steps.
    pub fn push_uv_sphere(
        &mut self,
        center: [f32; 3],
        radius: f32,
        color: u16,
        bone: u8,
        rings: usize,
        segments: usize,
    ) -> Result<(), AssetsError> {
        self.push_ellipsoid(center, [radius; 3], color, bone, rings, segments)
    }

    /// Adds an outward-facing ellipsoid with one radius per model axis.
    ///
    /// # Errors
    ///
    /// Rejects nonfinite coordinates, nonpositive radii, insufficient
    /// tessellation, and geometry exceeding the vertex index space.
    pub fn push_ellipsoid(
        &mut self,
        center: [f32; 3],
        radii: [f32; 3],
        color: u16,
        bone: u8,
        rings: usize,
        segments: usize,
    ) -> Result<(), AssetsError> {
        if rings < 2
            || segments < 3
            || center
                .into_iter()
                .zip(radii)
                .any(|(c, r)| r <= 0.0 || !(c.abs() + r).is_finite())
        {
            return Err(AssetsError::InvalidGeometry);
        }
        let remaining = (u16::MAX as usize).saturating_sub(self.vertices.len() + 2);
        if segments > remaining / (rings - 1) {
            return Err(AssetsError::TooManyVertices);
        }
        // Share both poles and close each ring by index. Duplicating the seam
        // leaves cracks after projection and produces zero-area polar faces.
        let pole = |y| Vertex {
            position: [center[0], center[1] + y, center[2]],
            color,
            bone,
        };
        let top = self.push_vertex(pole(radii[1]))?;
        let bottom = self.push_vertex(pole(-radii[1]))?;
        for ring in 1..rings {
            let row = self.vertices.len() as u16;
            let phi = core::f32::consts::PI * ring as f32 / rings as f32;
            let sin_phi = libm::sinf(phi);
            let cos_phi = libm::cosf(phi);
            for segment in 0..segments {
                let theta = core::f32::consts::TAU * segment as f32 / segments as f32;
                self.push_vertex(Vertex {
                    position: [
                        center[0] + radii[0] * sin_phi * libm::cosf(theta),
                        center[1] + radii[1] * cos_phi,
                        center[2] + radii[2] * sin_phi * libm::sinf(theta),
                    ],
                    color,
                    bone,
                })?;
            }
            for segment in 0..segments {
                let a = row + segment as u16;
                let b = row + ((segment + 1) % segments) as u16;
                if ring == 1 {
                    self.push_triangle(top, b, a, bone)?;
                } else {
                    let c = a - segments as u16;
                    let d = b - segments as u16;
                    self.push_triangle(c, d, a, bone)?;
                    self.push_triangle(d, b, a, bone)?;
                }
                if ring == rings - 1 {
                    self.push_triangle(a, b, bottom, bone)?;
                }
            }
        }
        Ok(())
    }

    /// Adds a cone along +Y with a base ring and a base cap.
    ///
    /// # Errors
    ///
    /// Rejects invalid extents, fewer than three segments or too many
    /// vertices before inserting any part of the cone.
    pub fn push_cone(
        &mut self,
        base_center: [f32; 3],
        base_radius: f32,
        height: f32,
        color: u16,
        bone: u8,
        segments: usize,
    ) -> Result<(), AssetsError> {
        let center = Vertex {
            position: base_center,
            color,
            bone,
        };
        self.cone(center, base_radius, height, segments, true)
    }

    /// Adds an open cone for ears and fins.
    ///
    /// # Errors
    ///
    /// Uses the same checks as [`Self::push_cone`] with one fewer vertex.
    pub fn push_triangle_normal(
        &mut self,
        base_center: [f32; 3],
        base_radius: f32,
        height: f32,
        color: u16,
        bone: u8,
        segments: usize,
    ) -> Result<(), AssetsError> {
        let center = Vertex {
            position: base_center,
            color,
            bone,
        };
        self.cone(center, base_radius, height, segments, false)
    }

    fn cone(
        &mut self,
        center: Vertex,
        radius: f32,
        height: f32,
        segments: usize,
        capped: bool,
    ) -> Result<(), AssetsError> {
        // Check the whole bounding box, including overflow of finite inputs,
        // before adding the first vertex. Both trigonometric factors are in [-1, 1].
        let [x, y, z] = center.position;
        if radius <= 0.0
            || height <= 0.0
            || segments < 3
            || !(x.abs() + radius).is_finite()
            || !(y + height).is_finite()
            || !(z.abs() + radius).is_finite()
        {
            return Err(AssetsError::InvalidGeometry);
        }
        let fixed = 1 + usize::from(capped);
        let remaining = (u16::MAX as usize).saturating_sub(self.vertices.len() + fixed);
        if segments > remaining {
            return Err(AssetsError::TooManyVertices);
        }
        let cap = capped.then(|| self.push_vertex(center)).transpose()?;
        let base = self.vertices.len() as u16;
        for segment in 0..segments {
            let theta = core::f32::consts::TAU * segment as f32 / segments as f32;
            self.push_vertex(Vertex {
                position: [
                    x + radius * libm::cosf(theta),
                    y,
                    z + radius * libm::sinf(theta),
                ],
                ..center
            })?;
        }
        let apex = self.push_vertex(Vertex {
            position: [x, y + height, z],
            ..center
        })?;
        for segment in 0..segments {
            let a = base + segment as u16;
            let b = base + ((segment + 1) % segments) as u16;
            self.push_triangle(a, apex, b, center.bone)?;
            if let Some(index) = cap {
                self.push_triangle(index, a, b, center.bone)?;
            }
        }
        Ok(())
    }

    /// Transfers the geometry checked during insertion without copying it.
    pub fn build(self) -> Mesh {
        Mesh {
            vertices: self.vertices,
            faces: self.faces,
        }
    }
}

impl Mesh {
    /// Validates and takes ownership of existing geometry. Use [`MeshBuilder`]
    /// for incremental construction.
    ///
    /// # Errors
    ///
    /// Rejects nonfinite positions and face indices outside `vertices`.
    pub fn new(vertices: Vec<Vertex>, faces: Vec<Face>) -> Result<Self, AssetFormatError> {
        if !vertices.iter().all(Vertex::has_finite_position) {
            return Err(AssetFormatError::InvalidGeometry);
        }
        if !faces
            .iter()
            .all(|face| face.indices_in_bounds(vertices.len()))
        {
            return Err(AssetFormatError::InvalidIndex);
        }
        Ok(Self { vertices, faces })
    }

    /// Vertices in index order.
    pub fn vertices(&self) -> &[Vertex] {
        &self.vertices
    }

    /// Triangles indexing [`Self::vertices`].
    pub fn faces(&self) -> &[Face] {
        &self.faces
    }

    pub fn vertex_count(&self) -> usize {
        self.vertices.len()
    }

    pub fn face_count(&self) -> usize {
        self.faces.len()
    }

    pub fn bounds(&self) -> Bounds {
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for vertex in &self.vertices {
            for axis in 0..3 {
                min[axis] = min[axis].min(vertex.position[axis]);
                max[axis] = max[axis].max(vertex.position[axis]);
            }
        }
        Bounds { min, max }
    }

    pub fn project(&self, view: &View) -> Vec<ProjectedVertex> {
        let forward = normalize(sub(view.focus, view.camera));
        let right = normalize(cross(forward, [0.0, 1.0, 0.0]));
        let up = cross(right, forward);
        let mut out = Vec::with_capacity(self.vertices.len());
        for vertex in &self.vertices {
            let relative = sub(vertex.position, view.camera);
            let depth = dot(relative, forward);
            let horizontal = dot(relative, right);
            let vertical = dot(relative, up);
            let safe_depth = if depth.abs() < 0.01 { 0.01 } else { depth };
            out.push(ProjectedVertex {
                x: view.width as f32 * 0.5 + horizontal * view.scale / safe_depth,
                y: view.height as f32 * 0.5 - vertical * view.scale / safe_depth,
                depth,
            });
        }
        out
    }

    pub fn clip(&self, view: &View) -> Vec<ClippedTriangle> {
        let projected = self.project(view);
        let mut out = Vec::with_capacity(self.faces.len());
        for face in &self.faces {
            let a = projected[usize::from(face.indices[0])];
            let b = projected[usize::from(face.indices[1])];
            let c = projected[usize::from(face.indices[2])];
            if a.depth <= 0.01 || b.depth <= 0.01 || c.depth <= 0.01 {
                continue;
            }
            let signed_area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
            if signed_area.abs() < 0.0001 {
                continue;
            }
            out.push(ClippedTriangle {
                a,
                b,
                c,
                bone: face.bone,
            });
        }
        out
    }
}

// The mesh already guarantees finite positions and in-bounds indices.
// The remaining checks depend on the file format and the supplied rig.
fn validate_asset(mesh: &Mesh, bones: &[Bone]) -> Result<(), AssetFormatError> {
    if mesh.vertex_count() > u16::MAX as usize {
        return Err(AssetFormatError::TooManyVertices);
    }
    if mesh.face_count() > u16::MAX as usize {
        return Err(AssetFormatError::TooManyFaces);
    }
    if bones.len() > u8::MAX as usize {
        return Err(AssetFormatError::TooManyBones);
    }
    if mesh
        .vertices
        .iter()
        .any(|v| usize::from(v.bone) >= bones.len())
        || mesh
            .faces
            .iter()
            .any(|f| usize::from(f.bone) >= bones.len())
    {
        return Err(AssetFormatError::InvalidBone);
    }
    for bone in bones {
        if !bone.center.iter().all(|v| v.is_finite())
            || !bone.radius.is_finite()
            || bone.radius <= 0.0
        {
            return Err(AssetFormatError::InvalidGeometry);
        }
    }
    Ok(())
}

/// Encodes a mesh and bone table into the fixed asset format.
///
/// # Errors
///
/// Returns the same errors as [`MeshAsset::new`] before allocating output.
pub fn encode_asset(mesh: &Mesh, bones: &[Bone]) -> Result<Vec<u8>, AssetFormatError> {
    validate_asset(mesh, bones)?;

    let mut out = Vec::with_capacity(
        ASSET_MAGIC.len() + 5 + mesh.vertex_count() * 15 + mesh.face_count() * 7 + bones.len() * 16,
    );
    out.extend_from_slice(ASSET_MAGIC);
    out.extend_from_slice(&(mesh.vertex_count() as u16).to_le_bytes());
    out.extend_from_slice(&(mesh.face_count() as u16).to_le_bytes());
    out.push(bones.len() as u8);

    for vertex in &mesh.vertices {
        for axis in vertex.position {
            out.extend_from_slice(&axis.to_le_bytes());
        }
        out.extend_from_slice(&vertex.color.to_le_bytes());
        out.push(vertex.bone);
    }

    for face in &mesh.faces {
        for index in face.indices {
            out.extend_from_slice(&index.to_le_bytes());
        }
        out.push(face.bone);
    }

    for bone in bones {
        for axis in bone.center {
            out.extend_from_slice(&axis.to_le_bytes());
        }
        out.extend_from_slice(&bone.radius.to_le_bytes());
    }

    Ok(out)
}

/// Decodes the fixed asset format.
///
/// # Errors
///
/// Rejects an invalid header, a payload of the wrong size, invalid geometry
/// or an out-of-range vertex or bone reference.
pub fn parse_asset(bytes: &[u8]) -> Result<MeshAsset, AssetFormatError> {
    if bytes.len() < 13 {
        return Err(AssetFormatError::TooShort);
    }
    if bytes[..8] != ASSET_MAGIC[..] {
        return Err(AssetFormatError::BadMagic);
    }

    let vertex_count = u16::from_le_bytes([bytes[8], bytes[9]]);
    let face_count = u16::from_le_bytes([bytes[10], bytes[11]]);
    let bone_count = bytes[12];

    let expected = 13
        + usize::from(vertex_count) * 15
        + usize::from(face_count) * 7
        + usize::from(bone_count) * 16;
    if bytes.len() < expected {
        return Err(AssetFormatError::Truncated);
    }
    if bytes.len() > expected {
        return Err(AssetFormatError::TrailingData);
    }

    let mut offset = 13;
    let mut vertices = Vec::with_capacity(usize::from(vertex_count));
    for _ in 0..vertex_count {
        let position = [
            read_f32(bytes, offset),
            read_f32(bytes, offset + 4),
            read_f32(bytes, offset + 8),
        ];
        offset += 12;
        let color = u16::from_le_bytes([bytes[offset], bytes[offset + 1]]);
        offset += 2;
        let bone = bytes[offset];
        offset += 1;
        vertices.push(Vertex {
            position,
            color,
            bone,
        });
    }

    let mut faces = Vec::with_capacity(usize::from(face_count));
    for _ in 0..face_count {
        let indices = [
            u16::from_le_bytes([bytes[offset], bytes[offset + 1]]),
            u16::from_le_bytes([bytes[offset + 2], bytes[offset + 3]]),
            u16::from_le_bytes([bytes[offset + 4], bytes[offset + 5]]),
        ];
        offset += 6;
        let bone = bytes[offset];
        offset += 1;
        faces.push(Face { indices, bone });
    }

    let mut bones = Vec::with_capacity(usize::from(bone_count));
    for _ in 0..bone_count {
        let center = [
            read_f32(bytes, offset),
            read_f32(bytes, offset + 4),
            read_f32(bytes, offset + 8),
        ];
        offset += 12;
        let radius = read_f32(bytes, offset);
        offset += 4;
        bones.push(Bone { center, radius });
    }

    MeshAsset::new(Mesh::new(vertices, faces)?, bones)
}

fn read_f32(bytes: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let len = libm::sqrtf(dot(v, v));
    if len <= 0.0001 {
        [0.0, 0.0, 1.0]
    } else {
        [v[0] / len, v[1] / len, v[2] / len]
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    fn mesh_from_sphere() -> Mesh {
        let mut builder = MeshBuilder::new();
        builder
            .push_uv_sphere([0.0, 0.0, 0.0], 1.0, 0x1234, 1, 2, 4)
            .unwrap();
        builder.build()
    }

    #[test]
    fn sphere_counts_and_bounds() {
        let mesh = mesh_from_sphere();
        assert_eq!(mesh.vertex_count(), 6);
        assert_eq!(mesh.face_count(), 8);
        let bounds = mesh.bounds();
        assert!(bounds.min[0] >= -1.001 && bounds.max[0] <= 1.001);
        assert!(bounds.min[1] >= -1.001 && bounds.max[1] <= 1.001);
    }

    #[test]
    fn sphere_faces_point_outward_including_caps_and_seam() {
        let mut builder = MeshBuilder::new();
        builder.push_uv_sphere([0.0; 3], 1.0, 0, 0, 6, 10).unwrap();
        let mesh = builder.build();
        for face in mesh.faces {
            let [a, b, c] = face
                .indices
                .map(|index| mesh.vertices[usize::from(index)].position);
            assert!(dot(cross(sub(b, a), sub(c, a)), a) > 0.0);
        }
    }

    #[test]
    fn rejects_nonfinite_geometry_and_unversioned_trailers() {
        let (mesh, bones) = small_asset();
        let mut bytes = encode_asset(&mesh, &bones).unwrap();
        bytes.push(1);
        assert_eq!(parse_asset(&bytes), Err(AssetFormatError::TrailingData));
        bytes.pop();
        bytes[13..17].copy_from_slice(&f32::NAN.to_le_bytes());
        assert_eq!(parse_asset(&bytes), Err(AssetFormatError::InvalidGeometry));
    }

    #[test]
    fn failed_shapes_leave_the_builder_unchanged() {
        let mut builder = MeshBuilder::new();
        builder.push_cone([0.; 3], 0.5, 1., 1, 1, 4).unwrap();
        let before = builder.clone();
        for add in [MeshBuilder::push_cone, MeshBuilder::push_triangle_normal] {
            for (center, radius, height) in [
                ([0.; 3], f32::NAN, 1.),
                ([0.; 3], 1., f32::INFINITY),
                ([0., f32::MAX, 0.], 1., f32::MAX),
                ([0., 0., -f32::MAX], f32::MAX, 1.),
            ] {
                assert_eq!(
                    add(&mut builder, center, radius, height, 1, 1, 3),
                    Err(AssetsError::InvalidGeometry)
                );
                assert_eq!(builder, before);
            }
            for segments in [usize::MAX, usize::from(u16::MAX) - before.vertices.len()] {
                assert_eq!(
                    add(&mut builder, [0.; 3], 0.5, 1., 1, 1, segments),
                    Err(AssetsError::TooManyVertices)
                );
                assert_eq!(builder, before);
            }
        }
        assert_eq!(
            builder.push_uv_sphere([0., -f32::MAX, 0.], f32::MAX, 0, 0, 2, 4),
            Err(AssetsError::InvalidGeometry)
        );
        assert_eq!(builder, before);
    }

    #[test]
    fn cone_counts_include_base_cap() {
        let mut builder = MeshBuilder::new();
        builder
            .push_cone([0.0, 0.0, 0.0], 0.5, 1.0, 0x00FF, 2, 4)
            .unwrap();
        let mesh = builder.build();
        assert_eq!(mesh.vertex_count(), 6);
        assert_eq!(mesh.face_count(), 8);
    }

    #[test]
    fn triangle_normal_counts_side_faces_only() {
        let mut builder = MeshBuilder::new();
        builder
            .push_triangle_normal([0.0, 0.0, 0.0], 0.5, 1.0, 0x00FF, 2, 3)
            .unwrap();
        let mesh = builder.build();
        assert_eq!(mesh.vertex_count(), 4);
        assert_eq!(mesh.face_count(), 3);
    }

    #[test]
    fn projection_centers_and_depth() {
        let mesh = MeshBuilder::new().build();
        let view = View::new([0.0, 0.0, -5.0], [0.0, 0.0, 0.0], 233.0, 233, 233);
        let projected = mesh.project(&view);
        assert!(projected.is_empty());

        let mut builder = MeshBuilder::new();
        builder
            .push_vertex(Vertex {
                position: [0.0, 0.0, 0.0],
                color: 0,
                bone: 0,
            })
            .unwrap();
        let mesh = builder.build();
        let projected = mesh.project(&view);
        assert_eq!(projected.len(), 1);
        assert!((projected[0].x - 116.5).abs() < 0.001);
        assert!((projected[0].y - 116.5).abs() < 0.001);
        assert!((projected[0].depth - 5.0).abs() < 0.001);
    }

    #[test]
    fn clip_rejects_behind_camera_and_zero_area() {
        let mut builder = MeshBuilder::new();
        let a = builder
            .push_vertex(Vertex {
                position: [-1.0, -1.0, 0.0],
                color: 1,
                bone: 1,
            })
            .unwrap();
        let b = builder
            .push_vertex(Vertex {
                position: [1.0, -1.0, 0.0],
                color: 1,
                bone: 1,
            })
            .unwrap();
        let c = builder
            .push_vertex(Vertex {
                position: [0.0, 1.0, 0.0],
                color: 1,
                bone: 1,
            })
            .unwrap();
        builder.push_triangle(a, b, c, 1).unwrap();
        let mesh = builder.build();
        let view = View::new([0.0, 0.0, -5.0], [0.0, 0.0, 0.0], 233.0, 233, 233);
        assert_eq!(mesh.clip(&view).len(), 1);

        let mut builder = MeshBuilder::new();
        let a = builder
            .push_vertex(Vertex {
                position: [-1.0, -1.0, -10.0],
                color: 1,
                bone: 1,
            })
            .unwrap();
        let b = builder
            .push_vertex(Vertex {
                position: [1.0, -1.0, -10.0],
                color: 1,
                bone: 1,
            })
            .unwrap();
        let c = builder
            .push_vertex(Vertex {
                position: [0.0, 1.0, -10.0],
                color: 1,
                bone: 1,
            })
            .unwrap();
        builder.push_triangle(a, b, c, 1).unwrap();
        assert_eq!(builder.build().clip(&view).len(), 0);
    }

    #[test]
    fn invalid_geometry_and_indices_are_rejected() {
        let mut builder = MeshBuilder::new();
        assert_eq!(
            builder.push_uv_sphere([0.0, 0.0, 0.0], 1.0, 0, 0, 0, 4),
            Err(AssetsError::InvalidGeometry)
        );
        assert_eq!(
            builder.push_triangle(0, 1, 2, 0),
            Err(AssetsError::InvalidGeometry)
        );
        assert_eq!(
            builder.push_cone([0.0, 0.0, 0.0], 0.0, 1.0, 0, 0, 4),
            Err(AssetsError::InvalidGeometry)
        );
    }

    #[test]
    fn owned_mesh_and_builder_reject_invalid_input_before_projection() {
        let (mesh, _) = small_asset();
        for coordinate in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut vertices = mesh.vertices().to_vec();
            vertices[2].position[1] = coordinate;
            let mut builder = MeshBuilder::new();
            assert_eq!(
                builder.push_vertex(vertices[2]),
                Err(AssetsError::InvalidGeometry)
            );
            assert_eq!(builder.push_vertex(mesh.vertices()[0]), Ok(0));
            assert_eq!(
                Mesh::new(vertices, mesh.faces().to_vec()),
                Err(AssetFormatError::InvalidGeometry)
            );
        }
        for i in 0..3 {
            let mut faces = mesh.faces().to_vec();
            faces[0].indices[i] = mesh.vertex_count() as u16;
            assert_eq!(
                Mesh::new(mesh.vertices().to_vec(), faces),
                Err(AssetFormatError::InvalidIndex)
            );
        }
    }

    #[test]
    fn bounds_center_and_size() {
        let bounds = Bounds {
            min: [-1.0, -2.0, -3.0],
            max: [1.0, 2.0, 3.0],
        };
        assert_eq!(bounds.center(), [0.0, 0.0, 0.0]);
        assert_eq!(bounds.size(), [2.0, 4.0, 6.0]);
    }

    #[test]
    fn empty_mesh_bounds_are_infinite() {
        let mesh = MeshBuilder::new().build();
        let bounds = mesh.bounds();
        assert!(bounds.min[0].is_infinite());
        assert!(bounds.max[0].is_infinite());
    }

    fn small_asset() -> (Mesh, Vec<Bone>) {
        let mut builder = MeshBuilder::new();
        let a = builder
            .push_vertex(Vertex {
                position: [-1.0, 0.0, 0.0],
                color: 0xF800,
                bone: 0,
            })
            .unwrap();
        let b = builder
            .push_vertex(Vertex {
                position: [1.0, 0.0, 0.0],
                color: 0xF800,
                bone: 0,
            })
            .unwrap();
        let c = builder
            .push_vertex(Vertex {
                position: [0.0, 1.0, 0.0],
                color: 0xF800,
                bone: 1,
            })
            .unwrap();
        builder.push_triangle(a, b, c, 1).unwrap();
        let bones = vec![
            Bone {
                center: [0.0, 0.0, 0.0],
                radius: 1.0,
            },
            Bone {
                center: [0.0, 1.0, 0.0],
                radius: 0.5,
            },
        ];
        (builder.build(), bones)
    }

    #[test]
    fn asset_roundtrip_preserves_mesh_and_bones() {
        let (mesh, bones) = small_asset();
        let bytes = encode_asset(&mesh, &bones).unwrap();
        let parsed = parse_asset(&bytes).unwrap();
        assert_eq!(parsed.mesh(), &mesh);
        assert_eq!(parsed.bones(), bones);
        assert_eq!(&bytes[..8], &ASSET_MAGIC[..]);
    }

    #[test]
    fn encoding_checks_vertex_and_face_bones_separately() {
        let (mesh, bones) = small_asset();
        let bytes = encode_asset(&mesh, &bones).unwrap();
        let face_offset = 13 + mesh.vertex_count() * 15;
        for (vertex, offset) in [(true, 13 + 14), (false, face_offset + 6)] {
            let mut vertices = mesh.vertices().to_vec();
            let mut faces = mesh.faces().to_vec();
            let missing = bones.len() as u8;
            if vertex {
                vertices[0].bone = missing;
            } else {
                faces[0].bone = missing;
            }
            let invalid = Mesh::new(vertices, faces).unwrap();
            assert_eq!(
                encode_asset(&invalid, &bones),
                Err(AssetFormatError::InvalidBone)
            );
            assert_eq!(
                MeshAsset::new(invalid, bones.clone()),
                Err(AssetFormatError::InvalidBone)
            );
            let mut damaged = bytes.clone();
            damaged[offset] = missing;
            assert_eq!(parse_asset(&damaged), Err(AssetFormatError::InvalidBone));
        }
    }

    #[test]
    fn encoding_and_decoding_require_finite_bones_with_positive_radii() {
        let (mesh, bones) = small_asset();
        let bytes = encode_asset(&mesh, &bones).unwrap();
        let last_bone = bytes.len() - 16;
        for (offset, value) in [
            (0, f32::NAN),
            (8, f32::NEG_INFINITY),
            (12, 0.0),
            (12, -1.0),
            (12, f32::INFINITY),
            (12, f32::NAN),
        ] {
            let mut invalid = bones.clone();
            let bone = invalid.last_mut().unwrap();
            if offset == 12 {
                bone.radius = value;
            } else {
                bone.center[offset / 4] = value;
            }
            assert_eq!(
                encode_asset(&mesh, &invalid),
                Err(AssetFormatError::InvalidGeometry)
            );
            let mut damaged = bytes.clone();
            let start = last_bone + offset;
            damaged[start..start + 4].copy_from_slice(&value.to_le_bytes());
            assert_eq!(
                parse_asset(&damaged),
                Err(AssetFormatError::InvalidGeometry)
            );
        }
    }

    #[test]
    fn asset_rejects_bad_magic_and_truncation() {
        let (mesh, bones) = small_asset();
        let bytes = encode_asset(&mesh, &bones).unwrap();
        assert_eq!(parse_asset(&bytes[..7]), Err(AssetFormatError::TooShort));
        let mut bad = bytes.clone();
        bad[0] = b'X';
        assert_eq!(parse_asset(&bad), Err(AssetFormatError::BadMagic));
        assert_eq!(
            parse_asset(&bytes[..bytes.len() - 1]),
            Err(AssetFormatError::Truncated)
        );
    }

    #[test]
    fn asset_rejects_invalid_indices() {
        let (mesh, bones) = small_asset();
        let bytes = encode_asset(&mesh, &bones).unwrap();
        let vertex_bytes = mesh.vertex_count() * 15;
        let mut bad_index = bytes;
        let face_offset = 13 + vertex_bytes;
        bad_index[face_offset] = 0xFF;
        bad_index[face_offset + 1] = 0xFF;
        assert_eq!(parse_asset(&bad_index), Err(AssetFormatError::InvalidIndex));
    }
}
