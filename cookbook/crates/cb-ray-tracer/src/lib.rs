//! CAPSTONE 12 (graphics): a Whitted + path-tracing ray tracer with BVH, glass, soft shadows, depth of field and PNG output
//! LEVEL: capstone
//! Use in: learning how offline renderers work, synthetic image generation, a base for experiments with sampling and acceleration structures.   Run: cargo run --release -p cb-ray-tracer
//! OVERFLOW-CHECKS: the checkerboard regression only fails with them; `check.sh` runs this file a second time with them.
//!
//! WHAT: a self-contained CPU ray tracer. Scene = spheres, an infinite checkerboard plane and triangle meshes (a generated
//! icosphere, boxes, quads). Materials: Lambert, checker, Blinn-Phong, perfect mirror, dielectric glass (Fresnel by
//! Schlick, total internal reflection, optional Beer-Lambert absorption) and emissive. Lights: point (hard shadows) and
//! rectangular area lights (soft shadows by Monte-Carlo sampling). Camera: pinhole with vertical field of view plus an
//! optional thin lens (depth of field). Two integrators: a Whitted ray tracer (recursive mirror/glass + shadow rays) and
//! a unidirectional PATH TRACER (cosine-weighted hemisphere sampling, Russian roulette) used for a Cornell-box scene.
//! WHY: every piece is small, but they interact; the assertions at the end (BVH == brute force, thread count does not
//! change the image, white-furnace energy conservation, RMSE shrinking like 1/sqrt(N)) are the standard ways to know a
//! renderer is correct rather than merely pretty.
//! HOW (plain text):
//!   camera ray: dir = normalize(forward + (2s-1) tan(fov/2) aspect right + (1-2t) tan(fov/2) up); thin lens: pick a point on
//!     the lens disk, aim at the point where the pinhole ray crosses the focus plane, so only that plane stays sharp.
//!   sphere: |o + t d - c|^2 = r^2 -> quadratic. triangle: Moller-Trumbore. plane: t = (k - n.o) / (n.d).
//!   BVH: binary tree of axis-aligned boxes over triangles/spheres, median split on the longest centroid axis, stored in a
//!     flat Vec (depth-first: left child = index + 1, right child index stored), traversal with an explicit stack that
//!     skips boxes beyond the closest hit found so far. Planes are unbounded, so they are tested separately.
//!   determinism: the RNG for pixel (x, y) is seeded from (seed, x, y) only, and a hit tie is broken by primitive index,
//!     so the result does not depend on thread count, band order, or whether the BVH is used.
//!   Whitted shading at a diffuse hit: albedo * (ambient + sum over lights of light * max(0, n.l) / d^2 * visibility)
//!     + Blinn term ks * max(0, n.h)^shininess, with h = normalize(l + v).
//!   path tracing (Lambert): next dir ~ cos(theta)/pi so pdf cancels the cosine and throughput *= albedo; after 3 bounces
//!     Russian roulette keeps the path with probability p = clamp(max(throughput), .05, .95) and divides by p (this step
//!     adds no bias; the hard limit `max_depth` does cut off a little light).
//!     Glass picks reflection with probability R (Fresnel), refraction otherwise, so throughput needs no extra weight.
//!   white furnace: any closed lossless material inside uniform radiance 1 must look exactly 1; a deviation means the
//!     BRDF/refraction code creates or destroys energy. Convergence: RMSE of an N-sample image against a very
//!     high-sample reference falls like 1/sqrt(N).
//! LIMITS: the path tracer sees only the sky and emissive surfaces (it ignores point and area lights) and treats Blinn as
//!   matte. Whitted shadow rays treat glass as opaque. Area lights have no emitter-cosine term. Glass is always assumed to
//!   be surrounded by air. The convergence check tests that the error falls and drops by 2.5x from 1 to 64 samples, not
//!   the exact 1/sqrt(N) rate.
//! COMMON USES: film and product-visualisation offline renderers (the same ideas as PBRT/Cycles), game-engine lightmap
//!   baking and reference images, synthetic data generation for computer vision, teaching sampling/variance.
//! Read: https://raytracing.github.io/ and https://www.pbr-book.org/

// Read the modules in the order a picture is made: math, then shapes (what a scene holds and the ray tests), bvh and
// scene (finding the closest hit fast), camera (rays from pixels), integrators (what a ray sees), render (pixels and
// threads) and image (writing the result). The scenes the checks render are in corpus/.
mod bvh; // the flattened bounding volume hierarchy and the slab test
mod camera; // pinhole and thin-lens camera
mod image; // PNG writer, sRGB, ASCII preview, image measures
mod integrators; // Whitted ray tracing and path tracing
mod math; // Vec3, the per-pixel RNG, sampling, Fresnel and refraction
mod render; // supersampling and threads in bands
mod scene; // closest hit with or without the BVH, mesh helpers
mod shapes; // rays, materials, primitives, lights and the ray tests

mod corpus; // the scenes the checks and the gallery render

pub mod checks;
pub mod gallery;
