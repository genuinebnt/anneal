`handle` parses one request line and appends one response line to `out`. It is correct, and it is slow: a
normal request makes 12 allocations, from `collect`, `to_string`, `format!` and `clone`. The service handles
a million requests a second.

Make `handle` allocate **nothing** as long as `out` already has room for the response (the tests give it
256 bytes). Do not change what it writes. The rules for the response lines are in the doc comment.

The allocation count is in the failing test output. Count the allocations in the source first.
