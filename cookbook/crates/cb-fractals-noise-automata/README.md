# cb-fractals-noise-automata

Generative graphics: pictures made by rules instead of by hand. Mandelbrot and Julia sets with smooth colouring,
Perlin, value, fBm and Worley noise, L-systems drawn by a turtle, the Game of Life, the elementary cellular automata,
Gray-Scott reaction-diffusion, and contour lines by marching squares.

Each idea is checked by an invariant, not by eye. The cardioid shortcut changes no pixel, noise is bounded and
continuous, the Koch snowflake closes, rule 90 is Pascal's triangle mod 2, and every contour is a closed loop. Then
the binary draws all nine as one 3x3 mosaic.

This was once a single 1,060-line example file. It is now a crate with one module per family of ideas, so you can read
them one at a time. The behaviour, the checks and the image are the same as before. `src/lib.rs` keeps the original
header: the formulas and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-fractals-noise-automata   # every check, then the mosaic and an ASCII preview
cargo test --release -p cb-fractals-noise-automata  # the same checks, one test each, plus unit tests
```

The mosaic goes to `$COOKBOOK_GALLERY/r256_mosaic.png` (and `.ppm`), or to `cookbook_gallery` in the system's temp
folder.

## Reading order

Each module uses only the modules above it.

| File | What it holds |
|---|---|
| `src/noise.rs` | The seeded generator, a lattice hash, then Perlin, value, fBm and Worley noise. |
| `src/fractals.rs` | Escape-time fractals with smooth colouring, and L-systems: rewriting, the turtle, fitting to a canvas. |
| `src/automata.rs` | The Game of Life on a torus, elementary cellular automata, and Gray-Scott reaction-diffusion. |
| `src/contours.rs` | Marching squares: 16 corner cases, saddles, and the interpolated crossing on each edge. |
| `src/image.rs` | A palette, panes with Bresenham lines, the PPM and PNG writers, and the terminal preview. |

The checks and the demo have their own files.

| File | What it holds |
|---|---|
| `src/checks/fractals.rs` | The cardioid shortcut, smooth colouring, Julia, and the L-system segment counts. |
| `src/checks/noise.rs` | Bounds, determinism, continuity and lattice values of the noise; Worley against a wider search. |
| `src/checks/automata.rs` | Blinker, block and glider; rule 90 against Pascal's triangle; Gray-Scott in range with a pattern. |
| `src/checks/contours.rs` | Every crossing edge used by exactly two segments; loops counted by union-find. |
| `src/checks/mod.rs` | The list of checks, and the noise seed of the demo. |
| `src/demo.rs` | `run`: the old `main`. Every check in order, then the nine panes of the mosaic. |
| `tests/checks.rs` | One test for each check, and one that runs the whole demo. |
| `src/main.rs` | The binary: it calls `run`. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass. So the binary has to run the checks, and
the tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there.

The mosaic paints the L-system segments and the Gray-Scott field that the checks return. So the old `main` moved into
the library as `run`, in `src/demo.rs`, and the binary just calls it. `./study.sh --blank` keeps `demo.rs` as it is,
because it only draws what the stage modules compute.

## What is public

Every stage is `pub(crate)`: visible to the other stages and the checks, not to the outside world. The public API is
`run` and `checks`. Two checks return internal types to the demo (`GrayScott`) or take one (`Noise`), so `checks` adds
`check_gray_scott` and `check_marching_squares`, which run them on their own for the tests.

`Life::cells` lists the live cells. Only the unit tests use it, so it is compiled only for them.
