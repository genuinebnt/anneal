# cb-software-rasterizer

What a GPU does, on the CPU, in plain Rust. Triangles go from model space to clip space, get clipped against the
near plane, divided by w and mapped to pixels. Exact integer edge functions decide which pixels they cover, a z-buffer
keeps the nearest, attributes are interpolated perspective-correct, and each pixel is shaded flat, Gouraud or Phong,
with or without a texture.

The checks prove the hard parts. Two triangulations of 5000 random quads cover the same pixels, each exactly once.
Barycentric weights sum to exactly 1. Draw order does not matter with a z-buffer. A triangle crossing the near plane
is clipped, not dropped. Then the binary renders a textured cube and sphere, and a sheet that compares affine with
perspective-correct texturing and the three kinds of shading.

This was once a single 1,220-line example file. It is now a crate with one module per stage of the pipeline, so you
can read them in the order a pixel is made. The behaviour, the checks and the images are the same as before.
`src/lib.rs` keeps the original header: the pipeline, the fill rule and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-software-rasterizer   # every check, then the two gallery images and an ASCII preview
cargo test --release -p cb-software-rasterizer  # the same checks, one test each, plus unit tests
```

The images go to `$COOKBOOK_GALLERY` (`r253_scene.png` and `r253_compare.png`, with `.ppm` copies), or to
`cookbook_gallery` in the system's temp folder. The time for the 24 cube frames depends on your machine. It is
printed, never asserted.

## Reading order

Each module uses only the modules above it.

| File | Stage |
|---|---|
| `src/math.rs` | 3-vectors, 4x4 matrices, rotations, `look_at` and the perspective projection. |
| `src/raster.rs` | Snapping to 1/256 pixel, edge functions, the top-left rule, coverage, Bresenham. |
| `src/texture.rs` | A checker texture, repeat or clamp, nearest or bilinear. |
| `src/pipeline.rs` | Vertices and materials, lighting, near-plane clipping, and the `Frame`: draw, fill, z-buffer, wireframe. |
| `src/mesh.rs` | A cube and a UV sphere, wound outward, and drawing a whole mesh. |
| `src/image.rs` | The PPM and PNG writers (by hand) and the terminal preview. |

The checks and the demo have their own files.

| File | What it holds |
|---|---|
| `src/corpus/mod.rs` | The standard camera and settings, a receding plane, test triangles, the two textures, the generator. |
| `src/checks/coverage.rs` | The fill rule on 5000 random quads, exact barycentrics, Bresenham's ends and steps. |
| `src/checks/pipeline.rs` | Textures, winding, the z-buffer, culling and clipping, affine against perspective, culling's savings. |
| `src/checks/mod.rs` | The list of checks. |
| `src/demo.rs` | `run`: the old `main`. Every check in order, the main scene, the comparison sheet. |
| `tests/checks.rs` | One test for each check, and one that runs the whole demo. |
| `src/main.rs` | The binary: it calls `run`. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass. So the binary has to run the checks, and
the tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there.

The gallery images are drawn with the crate's own `Frame` and meshes, which are not public. So the old `main` moved
into the library as `run`, in `src/demo.rs`, and the binary just calls it. The old `main` was one long function; its
checks are now functions of their own, and `run` calls them in the same order, so the output is the same.
The comparison sheet reuses the two planes that `test_texture_warp` renders, as before. `./study.sh --blank` keeps
`demo.rs` as it is, because it only draws with the stages you write.

## What is public

Every stage is `pub(crate)`: visible to the other stages and the checks, not to the outside world. The public API is
`run` and `checks`, one function per check.

The crate allows clippy's `needless_range_loop`: matrix, vertex and attribute loops read best with an index, the way
the maths is written.
