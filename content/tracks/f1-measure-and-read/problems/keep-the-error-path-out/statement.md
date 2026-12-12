`checked_total(xs)` adds the numbers in `xs`. It returns `Ok(total)`, or `Err` with the text
`overflow at index {i}` for the first index `i` at which the running total no longer fits a `u32`.

The starter builds the message inline with `format!`. The rare case drags a string allocation and the formatting
code into the function that runs on every call, and into the instruction cache with it.

Change it so that `checked_total` itself calls neither a formatting function nor an allocator: its assembly
should only call a helper where the error is built. Keep the output exactly as it is.

The tests build the library in release mode and read the assembly of `checked_total`.
