//! RECIPE 254 (graphics): 2D drawing primitives: lines, circles, fills, Bezier and Catmull-Rom curves, SDFs, bitmap text.
//! LEVEL: intermediate
//! Use in: drawing libraries, plotting, UI/vector renderers, game sprites, map rendering, image tooling.   Run: cargo run --release -p cb-lines-curves-fills

//!
//! BRESENHAM: step along the major axis; keep an integer error term of how far the pixel is from the true line; bump
//! the minor coordinate when the error crosses half a pixel. No floats, 8-connected, hits both endpoints.
//! XIAOLIN WU: same walk but plots TWO pixels per column with coverage (1-f, f) where f is the fractional line height,
//! so the two always sum to 1 and the edge looks anti-aliased. MIDPOINT circle/ellipse: walk one octant (quadrant for the
//! ellipse, in two regions where the slope passes 1) deciding between two candidate pixels by the sign of the implicit
//! function at their midpoint, then mirror. THICK lines: distance from pixel centre to the SEGMENT (a capsule SDF) <= r
//! gives round caps for free.
//! FLOOD FILL uses an explicit stack, so a 400x300 canvas cannot overflow the call stack (recursion would). 4-connected
//! fill cannot cross a diagonal 1-pixel wall; 8-connected can, so the choice matters. SCANLINE POLYGON fill: for each
//! scanline find edge crossings at y+0.5 (half-open rule so vertices count once), sort by x, then fill spans by EVEN-ODD
//! (toggle) or NON-ZERO winding (sum of +-1 directions). BEZIER via de Casteljau: repeated lerp; the same step splits
//! the curve in two, which gives ADAPTIVE flattening: subdivide until the control points are within `tol` of the chord.
//! CATMULL-ROM spline passes through its points: each segment is the Bezier with controls p1+(p2-p0)/6 and p2-(p3-p1)/6.
//! SDFs return signed distance (negative inside); smooth-min blends shapes into blobs.
//! COMMON USES: vector graphics and font rasterisers, plotting libraries, GIS map rendering, CAD sketchers, game UI and
//! sprite tools, procedural textures (SDF text and shapes), image annotation in medical-imaging viewers.
//! Read: https://www.redblobgames.com/ and https://github.com/ssloy/tinyrenderer/wiki

// Read the modules in this order: canvas (points, colours, pixels), lines (Bresenham, Wu, thick lines), circles
// (midpoint circles and ellipses), fills (flood fill, scanline polygons, signed distance fields), curves (Bezier and
// Catmull-Rom) and font (5x7 bitmap text). Each one uses only the modules before it. demo draws the composite image.
mod canvas; // Pt, Rgb and the Canvas: put, blend, convert to 8-bit
mod circles; // midpoint circle and ellipse, one octant or quadrant mirrored
mod curves; // de Casteljau, adaptive flattening, Catmull-Rom as Bezier segments
mod fills; // flood fill with a stack, even-odd and non-zero polygons, SDFs
mod font; // a 5x7 bitmap font and text drawing
mod image; // the PPM and PNG writers and the terminal preview
mod lines; // Bresenham, Xiaolin Wu, distance to a segment, thick lines

pub mod checks;
mod demo; // the old main: every check, then the composite image

pub use demo::run;
