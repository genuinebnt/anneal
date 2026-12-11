A thread pool keeps one counter per worker. Worker `i` only touches slot `i`, so nothing is shared, and yet
eight workers bumping their slots run no faster than one. A `Slot` is 8 bytes, so eight slots share one
64-byte cache line, and every bump pulls that line away from the other cores.

Change `Slot` so that each slot has a cache line of its own. Do not change anything else.

Slots must be at least 64 bytes and 64-byte aligned, so that the vector's elements start on line boundaries.
On x86-64 the tests also time four workers against the unpadded layout and need 3 times.
