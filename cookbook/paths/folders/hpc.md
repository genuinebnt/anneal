# Chapter `hpc`: suggested reading order

Ordered simple -> intermediate -> advanced (then alphabetical). Skim `Use in:` and `COMMON USES` in each header first. Cross-chapter order is in [the tracks](../tracks/).

| # | Recipe | Level | What it is |
|---|---|---|---|
| 1 | [`scaling_laws_amdahl_gustafson_roofline`](../../examples/hpc/scaling_laws_amdahl_gustafson_roofline.rs) | intermediate | scaling laws: Amdahl, Gustafson, Karp-Flatt, USL fit, STREAM bandwidth and the roofline model |
| 2 | [`jacobi_stencil_tiling`](../../examples/hpc/jacobi_stencil_tiling.rs) | advanced | 2-D Jacobi/heat stencil: naive, tiled, rayon row-parallel, halo exchange with threads and channels |
| 3 | [`loop_optimization_ladder`](../../examples/hpc/loop_optimization_ladder.rs) | advanced | the loop optimisation ladder: measured steps on dot product, prefix sum, convolution, histogram and friends |
| 4 | [`mpi_collectives_simulation`](../../examples/hpc/mpi_collectives_simulation.rs) | advanced | MPI-style collectives over a simulated message-passing network (threads + channels) with alpha-beta cost models |
| 5 | [`parallel_prefix_scan_reduction`](../../examples/hpc/parallel_prefix_scan_reduction.rs) | advanced | parallel prefix scan and reduction: Hillis-Steele, Blelloch, blocked 3-phase, segmented, compaction |
| 6 | [`parallel_sample_sort_radix`](../../examples/hpc/parallel_sample_sort_radix.rs) | advanced | parallel sample sort and parallel LSD/MSD radix sort (histogram + prefix-sum scatter) |
| 7 | [`sparse_kernels_spmv_csr`](../../examples/hpc/sparse_kernels_spmv_csr.rs) | advanced | sparse kernels: CSR/CSC/COO/ELL/SELL-C-sigma SpMV, merge-path SpMV, SpGEMM, SpTRSV, RCM reordering |
