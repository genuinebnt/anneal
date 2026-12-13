`matmul(a, b, n)` returns the product of two row-major `n` x `n` matrices of `f32`. The starter is the
textbook triple loop `i, j, k`. It is correct and slow: the inner loop reads `b[k * n + j]` for increasing `k`,
a stride of `n` floats, so each read is a different cache line, and on a 384 x 384 matrix the whole of `b`
has been evicted by the time the next column starts.

Make it at least 4 times faster by blocking the loops into tiles that stay in cache, and by making the inner
loop walk along rows. Keep the answer exactly the same: the tests use whole-number entries, so a different
order of adding gives the same bits.

`n` can be anything from 0 up, not only a multiple of your tile size.
