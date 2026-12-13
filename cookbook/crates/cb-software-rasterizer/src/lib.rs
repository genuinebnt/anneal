//! RECIPE 253 (graphics): a complete software rasterizer: transforms, near-plane clipping, edge functions, z-buffer, shading, textures.
//! LEVEL: advanced
//! Use in: understanding what a GPU does; software fallbacks, CPU previews, tools that need deterministic pixels.   Run: cargo run --release -p cb-software-rasterizer

//!
//! PIPELINE: model -> world -> view -> projection gives CLIP space (x,y,z,w). Anything with z < -w is behind the near
//! plane, so each triangle is clipped against that plane with SUTHERLAND-HODGMAN IN CLIP SPACE (before dividing by w,
//! because w can be zero or negative there). Then the PERSPECTIVE DIVIDE (x/w, y/w, z/w) gives NDC, and the VIEWPORT
//! transform maps NDC to pixels (y flipped). Vertices are snapped to 1/256 pixel integers so everything below is exact.
//!
//! RASTERISATION: the EDGE FUNCTION E(a,b,p) = (b-a) x (p-a) is positive on one side of edge a->b. A pixel centre is
//! inside when all three edge functions are >= 0, and E_i / area are the BARYCENTRIC weights (they sum to exactly 1).
//! TOP-LEFT FILL RULE: a pixel centre exactly ON an edge is drawn only if that edge is a top or left edge. For two
//! triangles sharing an edge, the edge is top/left for exactly one of them (directions are opposite), so every pixel is
//! covered exactly once: no gaps, no double blending. The test below proves it on 5000 random quads.
//!
//! DEPTH: z/w is affine in screen space, so it is interpolated linearly and compared against the Z-BUFFER (smaller wins).
//! PERSPECTIVE-CORRECT attributes: u/w and 1/w are affine in screen space, u itself is not. So interpolate u/w and 1/w
//! and divide: u = (sum l_i u_i/w_i) / (sum l_i / w_i). Plain affine interpolation makes textures swim and bend.
//! SHADING: flat (one colour per triangle), Gouraud (light at vertices, interpolate colour), Phong (interpolate the
//! normal, light every pixel, so highlights appear inside triangles). Textures: nearest or bilinear, repeat or clamp.
//! COMMON USES: games and engines (the same stages run on GPUs), CAD/CAE viewers, film previs, GIS terrain viewers,
//! medical-imaging mesh viewers, procedural-generation previews, software renderers such as the tinyrenderer tutorial.
//! Read: https://github.com/ssloy/tinyrenderer/wiki and https://www.redblobgames.com/

#![allow(clippy::needless_range_loop)] // matrix, vertex and attribute loops read best with an index, as in the maths

// Read the modules in the order a pixel is made: math (vectors and matrices), raster (the exact integer core: edge
// functions, the top-left rule, coverage), texture (sampling), pipeline (transform, clip, divide, rasterise, shade,
// z-buffer) and mesh (cubes and spheres). Each one uses only the modules before it. The scenes the checks render are
// in corpus/, the gallery images in demo.rs.
mod image; // the PPM and PNG writers and the terminal preview
mod math; // V3, M4, transforms, look_at and perspective
mod mesh; // a cube and a UV sphere with outward winding
mod pipeline; // vertices, materials, near-plane clipping, the Frame with its z-buffer
mod raster; // snapping, edge functions, the top-left fill rule, Bresenham
mod texture; // checker textures, repeat or clamp, nearest or bilinear

mod corpus; // the cameras, test triangles and textures the checks and the demo draw

pub mod checks;
mod demo; // the old main: every check, the gallery images and the preview

pub use demo::run;
