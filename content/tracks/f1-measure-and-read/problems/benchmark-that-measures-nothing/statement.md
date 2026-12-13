`ns_per_call(iters, f)` runs the closure `f` exactly `iters` times and returns the average time of one
call in nanoseconds. With `iters == 0` it returns `0.0` and never calls `f`.

The starter compiles and looks right. In a release build it reports almost nothing for any work that has no
visible effect, because the compiler sees that the result of `f()` is thrown away and removes the call.

Fix it so that the measured time is the time of the work. The tests time a loop with a known cost and compare.
`f` may return any type, and may keep state between calls.
