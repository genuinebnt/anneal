# High-Performance Computing

Parallel scans and reductions, stencils, scaling laws, roofline, MPI-style collectives, sample sort, sparse kernels.

Run any recipe from the `cookbook/` directory: `cargo run --release --example <name>` (the name is the file name without `.rs`). Each file starts with a header: what it shows, `LEVEL`, `COMMON USES` and `Read:` links.

7 examples. A link to a folder is an example split into a crate under `crates/`: run it with `cargo run --release -p <crate>` and check it with `cargo test -p <crate>`.

| Example | What it shows | Level | Common uses | Crates |
|---|---|---|---|---|
| [`parallel_prefix_scan_reduction`](parallel_prefix_scan_reduction.rs) | parallel prefix scan and reduction: Hillis-Steele, Blelloch, blocked 3-phase, segmented, compaction | advanced | radix sort histograms -> offsets, filter/compaction in columnar engines, parallel tokenizers (segmented scan), | std only |
| [`jacobi_stencil_tiling`](jacobi_stencil_tiling.rs) | 2-D Jacobi/heat stencil: naive, tiled, rayon row-parallel, halo exchange with threads and channels | advanced | weather/CFD/finite-difference codes, Gaussian blur and convolution kernels, Game of Life, multigrid smoothers; | rayon |
| [`scaling_laws_amdahl_gustafson_roofline`](scaling_laws_amdahl_gustafson_roofline.rs) | scaling laws: Amdahl, Gustafson, Karp-Flatt, USL fit, STREAM bandwidth and the roofline model | intermediate | capacity planning for services (USL), HPC strong/weak scaling reports, "is this loop memory- or compute-bound" triage (roofline), STREAM as the sta... | std only |
| [`mpi_collectives_simulation`](mpi_collectives_simulation.rs) | MPI-style collectives over a simulated message-passing network (threads + channels) with alpha-beta cost models | advanced | data-parallel deep learning gradient sync (ring and tree allreduce in NCCL-style libraries), MPI implementations (MPICH/Open MPI pick algorithms by... | std only |
| [`sparse_kernels_spmv_csr`](../../crates/cb-sparse-kernels-spmv-csr/) | sparse kernels: CSR/CSC/COO/ELL/SELL-C-sigma SpMV, merge-path SpMV, SpGEMM, SpTRSV, RCM reordering | advanced | PageRank and BFS-as-linear-algebra, sparse linear solvers, recommender factorisation, circuit simulation, sparse tensors in ML. | std only |
| [`parallel_sample_sort_radix`](parallel_sample_sort_radix.rs) | parallel sample sort and parallel LSD/MSD radix sort (histogram + prefix-sum scatter) | advanced | sorting 64-bit keys fast (columnar databases, graph edge lists, suffix-array construction), partitioning for hash/sort-merge joins, rendering (sort... | rayon |
| [`loop_optimization_ladder`](loop_optimization_ladder.rs) | the loop optimisation ladder: measured steps on dot product, prefix sum, convolution, histogram and friends | advanced | squeezing the last 2-10x out of scan/aggregate kernels (columnar databases), image/video filters, checksum and hash loops, histogram-based sorting... | std only |
