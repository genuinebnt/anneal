# cb-lines-curves-fills

The 2D drawing primitives every graphics library starts with. Lines (Bresenham's integer walk and Xiaolin Wu's
anti-aliased one), midpoint circles and ellipses, flood fill and scanline polygon fill, Bezier and Catmull-Rom curves,
signed distance fields, and a 5x7 bitmap font.

Each primitive is checked against a slow, obvious oracle: 3000 random lines against the true line, 10,000 random
points against ray casting and winding numbers, flattened curves against their tolerance. Then the binary draws them
all into one labelled image.

This was once a single 1,200-line example file. It is now a crate with one module per kind of primitive, so you can
read them one at a time. The behaviour, the checks and the image are the same as before. `src/lib.rs` keeps the
original header: how each algorithm works and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-lines-curves-fills   # every check, then the composite image and an ASCII preview
cargo test --release -p cb-lines-curves-fills  # the same checks, one test each, plus unit tests
```

The image goes to `$COOKBOOK_GALLERY/r254_primitives.png` (and `.ppm`), or to `cookbook_gallery` in the system's
temp folder.

## Reading order

Each module uses only the modules above it.

| File | What it holds |
|---|---|
| `src/canvas.rs` | `Pt`, `Rgb` and the `Canvas`: bounds-checked `put`, alpha `blend`, conversion to 8-bit. |
| `src/lines.rs` | Bresenham, Xiaolin Wu, the distance to a segment, and thick lines with round caps. |
| `src/circles.rs` | Midpoint circles (one octant mirrored) and ellipses (two regions of one quadrant). |
| `src/fills.rs` | Flood fill with a stack, scanline polygons by even-odd or non-zero, the oracle, and SDFs. |
| `src/curves.rs` | De Casteljau, adaptive flattening, quadratic to cubic, Catmull-Rom as Bezier segments. |
| `src/font.rs` | A 5x7 bitmap font and text drawing at any integer scale. |
| `src/image.rs` | The PPM and PNG writers (by hand) and the terminal preview. |

The checks and the demo have their own files.

| File | What it holds |
|---|---|
| `src/checks/lines.rs` | Bresenham against the true line, Wu's coverage, circles and ellipses within a pixel. |
| `src/checks/fills.rs` | Flood fill across a diagonal wall, polygons against the oracles, SDF values. |
| `src/checks/curves.rs` | Flatness tolerance, Catmull-Rom through its points and C1, the font's pixel count. |
| `src/checks/mod.rs` | The list of checks and their seeded generator. |
| `src/demo.rs` | `run`: the old `main`. Every check in order, then six labelled panels in one image. |
| `tests/checks.rs` | One test for each check, and one that runs the whole demo. |
| `src/main.rs` | The binary: it calls `run`. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass. So the binary has to run the checks, and
the tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there.

The composite is drawn on the crate's own `Canvas`, which is not public. So the old `main` moved into the library as
`run`, in `src/demo.rs`, and the binary just calls it. `./study.sh --blank` keeps `demo.rs` as it is, because it only
draws with the primitives you write.

## What is public

Every primitive is `pub(crate)`: visible to the other modules and the checks, not to the outside world. The public
API is `run` and `checks`, one function per check.
