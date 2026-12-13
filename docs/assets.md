# Playable pets and artwork

The [baker](../tools/asset-bake/src/main.rs) builds one mesh per species.
The [app build](../crates/familiar-app/build.rs) checks each file and
shades its triangles. The watch reads the resulting tables from flash.
Only the largest mesh determines projection scratch space.

[Add a playable species](../CONTRIBUTING.md#add-a-playable-species) · [Draw a visitor](#woodland-friends) · [Rebake](#bake-and-inspect)

## Mesh asset format

The eight-byte magic `FAMMESH1` precedes four little-endian sections.

| Section | Encoding |
| --- | --- |
| Header | `u16` vertex count, `u16` face count, `u8` bone count (little-endian) |
| Vertices | `f32` x, `f32` y, `f32` z, `u16` RGB565 color, `u8` bone ID |
| Faces | `u16` index ×3, `u8` bone ID |
| Bones | `f32` center ×3, `f32` radius |

File size is `13 + vertices × 15 + faces × 7 + bones × 16` bytes. The parser
requires this exact length. The format has no checksum.

Use [`MeshBuilder`](../crates/familiar-assets/src/lib.rs) to add shapes or
`Mesh::new(vertices, faces)` to import geometry. Both require finite
positions and valid triangle indices. `MeshAsset::new`, `encode_asset` and
`parse_asset` share the checks for bone references, finite centers and
positive finite radii. Read a decoded asset through `mesh()` and `bones()`,
then inspect the mesh with `vertices()` and `faces()`.

| Model | File | Vertices | Triangles | Bytes |
| --- | --- | ---: | ---: | ---: |
| [Fox](../tools/asset-bake/src/fox.rs) | `familiar.fpet` | 640 | 1,154 | 17,883 |
| [Kitten](../tools/asset-bake/src/kitten.rs) | `kitten.fpet` | 630 | 1,100 | 17,355 |

## Geometry and animation

In model space +Y points up and +Z points toward the viewer. Ellipsoids share
pole and seam vertices. Outward winding matters for both face lighting and
backface culling. The ears taper to points, and the eyes, muzzle, cheeks and
tail tip use separate geometry so the face remains readable as the pet turns.

| Bone IDs | Parts |
| --- | --- |
| 0, 1 | Body and mouth |
| 2, 3 | Eyes and highlights |
| 4, 5 | Ears |
| 6, 7 | Feet |
| 8, 9 | Arms |
| 10, 11 | Tail and head, including muzzle and nose |

Use [`Joint`](../crates/familiar-rig/src/lib.rs) names in the model and
animation code. Return each model’s pivots in `Joint::ALL` order.

- Use all 12 joints. Each triangle and its three vertices share one joint.
- Keep coordinates in −1.5 through +1.5. Avoid degenerate faces.
- Stay within 800 vertices and 1,200 triangles per pet. Test the silhouette
  during movement at every life stage.
- The first vertex sets the face color. Keep it above zero after shading.
  Miniatures treat zero as transparent. The build adjusts greens using
  the [panel measurements](driver-notes.md#measure-the-palette).

The [pose code](../crates/familiar-app/src/animation.rs) moves the head
independently from the torso and keeps the eyes, mouth and ears attached
during turns. Pure white vertices on eye joints mark highlights.
As the eye closes, the pose draws those highlights into the eye and bends
the lid into an arc. Keep that color convention when replacing the eyes.

The [renderer](../crates/familiar-app/src/scene.rs) projects
each vertex once per pose and reuses its coordinates and reciprocal depth
across adjacent triangles.

For a standalone [render](../crates/familiar-render/src/lib.rs), construct
`familiar_render::Mesh::new(&vertices, &faces)?` once and reuse it across
frames. `Framebuffer::new(width, height, pixels)?` rejects zero dimensions,
overflow and short buffers. Use `row_mut(y)` for horizontal spans and
`pixels_mut()` for the whole image.

## Wearable accessories

The [wardrobe](../crates/familiar-app/src/wardrobe.rs) defines small rigid
meshes in hundredths of a model unit. Headgear follows `Head` and scarves
follow `Body`. The pet and accessories share the pose, camera and depth
buffer so a tilted hat can occlude an ear. Changing an accessory leaves
the base asset unchanged.

Check both the 161×161 portrait and the 64×64 game view. The wardrobe tests
render beyond each viewport to catch clipping during a jump, greeting or
turn. Tests compare against a mask of the visible eyes for each species.
Use the [on-device wardrobe sweep](development.md#measure-animation)
to check new palette entries against the controller readback.

## Game scenery

The [landscape painter](../crates/familiar-app/src/landscape.rs) draws three
233×233 trails at compile time. Starcatch uses the same painter for its
[twilight sky](../crates/familiar-app/src/landscape/sky.rs). Each run of
same-color pixels stores an end offset and an RGB565 value. The offsets fit in 16 bits. Unpacking
fills the existing frame in one pass with no extra image buffer. Keep the
path at the same height across trails so the paws, logs and ground fruit
stay aligned.

The 64×64 running pet turns toward the trail and mirrors the projection.
Its stride follows distance traveled, and its legs tuck as it gains height.
The 112×112 picnic view uses the same rig and depth storage. Check the
paws and accessories at the top of a jump and as the pet follows a snack.

## Woodland friends

The [clearing](../crates/familiar-app/src/landscape/glade.rs) uses the same
packed format as the trails. Each [visitor](../crates/familiar-app/src/critters.rs)
uses three 19×17 poses. `animate` paints the back, wings and front in order.
Each layer pairs a top row offset with byte strings. Spaces leave earlier
pixels intact. The `color` function maps each other byte to RGB565.
Poses loop through 0, 1, 2, 1 with one `beat_ms` interval per pose.

The [catalog](../crates/familiar-app/src/friends/catalog.rs) connects each
sprite to its card, unlock rule and flower. Run the [album preview](../CONTRIBUTING.md#add-a-woodland-friend)
to inspect every portrait at triple scale. At home the
position follows a continuous arc and the 3D pet tilts its head to track
the visitor. A touch on the pet takes priority.

Keep each mushroom within 49×45 pixels. Check that an observer can follow
any mushroom between frames, including when two take opposite arcs over
the center. The pet looks away before the first swap to keep the guessing
round fair. Use the [Find Me replay](development.md#measure-animation)
to check movement and the reveal on the panel.

## Bake and inspect

The first command overwrites all tracked pet meshes. Use it after changing
geometry, pivots or colors. For just the fox, pass a file path in place of
`--all assets`.

```sh
cargo +1.96.0 run --locked -p asset-bake -- --all assets
cargo +1.96.0 test --locked -p familiar-assets -p asset-bake -p familiar-rig -p familiar-app
cargo +1.96.0 run --locked --release -p familiar-app --example pets -- motion
```

Inspect the portraits and `pets.apng` in `target/preview/`. Check the muzzle,
lids and highlights as the pet turns. Run the [game previews](development.md#host-checks-and-preview)
to inspect smaller views. CI rebakes every model and compares the bytes.
