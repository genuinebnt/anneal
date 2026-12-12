`weighted_sum(values, weights)` returns the sum of `values[i] * weights[i]` over every index of `values`. Extra
weights past the end of `values` are ignored. When `weights` is shorter than `values` it panics.

The starter does that, but its loop checks `weights[i]` against the length of `weights` on every element, so each
iteration carries a compare and a branch to a panic. The compiler cannot remove them, because nothing tells it
that `weights` is at least as long as `values`.

Rewrite it so that the function's assembly contains no call to `panic_bounds_check`, and keep every behaviour: the
result, the ignored extra weights, and the panic when `weights` is too short.

The tests build the library in release mode and read the assembly of `weighted_sum`.
