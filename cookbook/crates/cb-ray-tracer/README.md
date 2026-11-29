# cb-ray-tracer

A CPU ray tracer with two ways of shading: Whitted ray tracing (mirrors, glass and shadow rays) and path tracing
(light bouncing at random until it finds an emitter). A flattened BVH finds the closest hit fast. The checks prove the
renderer is correct, not just pretty: the BVH image equals the brute-force image, the thread count changes no pixel,
a white furnace keeps its energy, and the error falls as the samples grow.

This was once a single 1,900-line example file. It is now a crate, with one module for each stage of making a
picture, so you can read one stage at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps
the original header: the formulas, the limits and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-ray-tracer   # run every check, then render the gallery and print an ASCII preview
cargo test --release -p cb-ray-tracer  # the same checks, one test each, plus unit tests
```

The gallery's PNG files go to `$COOKBOOK_GALLERY`, or to `cookbook_gallery` in the system's temp folder.

One regression only fails with overflow checks on, so `check.sh` runs the tests a second time with them:

```sh
cargo test --release -p cb-ray-tracer --config 'profile.release.package.cb-ray-tracer.overflow-checks=true'
```

## Reading order

Read the modules in the order a picture is made.

| File | Stage |
|---|---|
| `src/math.rs` | `Vec3`, a random stream per pixel, sampling directions, Fresnel (Schlick) and refraction. |
| `src/shapes.rs` | Rays, materials, spheres, triangles, planes, lights and the environment, with the ray tests. |
| `src/bvh.rs` | The bounding volume hierarchy in one flat `Vec`, and the slab test for its boxes. |
| `src/scene.rs` | The closest hit with or without the BVH (the same answer either way), shadow rays, mesh helpers. |
| `src/camera.rs` | Rays from pixels: a pinhole, or a thin lens for depth of field. |
| `src/integrators.rs` | What a ray sees: Whitted shading and the path tracer. |
| `src/render.rs` | Supersampling inside a pixel, and bands of rows shared out between threads. |
| `src/image.rs` | A PNG writer by hand, sRGB, an ASCII preview, and two measures over a whole image. |

The checks have their own files.

| File | What it holds |
|---|---|
| `src/corpus/scenes.rs` | The three scenes the checks and the gallery render, and the base render settings. |
| `src/checks.rs` | The regressions and the six numbered checks. The binary and the tests both run them. |
| `src/gallery.rs` | The final images: three PNG files and the preview. |
| `tests/checks.rs` | One test for each check, and one for the gallery. |
| `src/main.rs` | The binary: every check in the old order, the gallery, then the total time. |

Unit tests sit at the bottom of the module they test.

The modules form a chain: each stage uses only the stages above it in the table. The two statics that count
ray-primitive tests live in `shapes.rs`, next to the test they count, so `shapes` does not need `bvh`.

## Why the checks live in the library

The page tells readers to `cargo run` the project and see every check pass. So the binary has to run the checks, and
the tests have to run the same ones. Both can only reach the library, so `src/checks.rs` lives there and both call it.

The BVH speed-up check counts every ray-primitive test in the process. In `tests/checks.rs` it takes the write side
of a lock and the other tests take the read side, so nothing else renders while it counts.

## What is public

Everything except the checks and the gallery is `pub(crate)`. A stage is visible to the other stages, but not to the
outside world. The public API is `checks` and `gallery`, which the binary and the tests need.
