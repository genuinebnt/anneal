//! RECIPE 256 (graphics): generative graphics: fractals, noise, L-systems, cellular automata, reaction-diffusion, contours.
//! LEVEL: intermediate
//! Use in: procedural textures and terrain, game worlds, generative art, simulation toys, map contouring.   Run: cargo run --release -p cb-fractals-noise-automata

//!
//! MANDELBROT: iterate z -> z^2 + c from z=0; c is in the set if |z| stays bounded. SMOOTH COLOURING removes the
//! visible bands of integer escape counts: mu = n + 1 - log2(ln|z_n|) is continuous. Points in the main CARDIOID or the
//! period-2 BULB never escape, so a closed-form test skips their (max-iteration) work; we assert identical results.
//! PERLIN (gradient) noise: random unit gradients on lattice points, dot with the offset vector, blend with the quintic
//! fade 6t^5-15t^4+10t^3 (zero first AND second derivative at lattice points). It is 0 at the lattice, bounded by
//! sqrt(2)/2 in 2D, deterministic from a seed, and CONTINUOUS. VALUE noise interpolates random lattice values instead.
//! fBm sums octaves: frequency x2, amplitude x0.5 each. WORLEY noise: one random feature point per cell; F1/F2 are the
//! distances to the nearest/second nearest point, so only the 3x3 neighbouring cells need checking.
//! L-SYSTEMS: parallel string rewriting then a TURTLE (F forward, +/- turn, [ ] push/pop state); fit to the canvas
//! using the bounding box. LIFE: a cell lives with 3 neighbours, or survives with 2. ELEMENTARY CA: the next cell is
//! bit (4l+2c+r) of the rule number; Rule 90 = left XOR right = Pascal's triangle mod 2 = Sierpinski triangle.
//! GRAY-SCOTT: du = Du lap(u) - u v^2 + F(1-u), dv = Dv lap(v) + u v^2 - (F+k) v. MARCHING SQUARES: classify each grid
//! cell's 4 corners as above/below the level (16 cases), interpolate the crossing on each edge; every crossing edge is
//! shared by exactly two cells, so contours close (we pad the field below the level to guarantee no open ends).
//! COMMON USES: games (terrain, caves, clouds, textures from noise), film VFX (procedural materials), GIS (contour lines,
//! isobars), medical imaging (iso-surfaces use marching cubes, the 3D cousin), generative art, biology/chemistry toy models.
//! Read: https://www.redblobgames.com/ and https://github.com/ssloy/tinyrenderer/wiki

// Read the modules in this order: noise (seeded randomness, Perlin, value, fBm and Worley noise), fractals
// (Mandelbrot, Julia and L-systems), automata (Life, elementary automata, Gray-Scott), contours (marching squares)
// and image (panes, PNG and the terminal preview). Each one uses only the modules before it. demo draws the mosaic.
mod automata; // Game of Life, elementary cellular automata, Gray-Scott reaction-diffusion
mod contours; // marching squares with interpolated crossings
mod fractals; // escape-time fractals and L-systems drawn by a turtle
mod image; // panes for the mosaic, a PPM and PNG writer, an ASCII preview
mod noise; // the seeded generator, a lattice hash, Perlin, value, fBm and Worley noise

pub mod checks;
mod demo; // the old main: every check in order, then the 3x3 mosaic

pub use demo::run;
