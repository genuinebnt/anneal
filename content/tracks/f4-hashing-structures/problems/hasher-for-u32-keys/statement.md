`FastMap<V>` is a `HashMap` keyed by `u32` that should hash faster than the default SipHash. Implement
`U32Hasher`: `write_u32` and `finish` (and `write` for other types).

The starter hashes a key to itself. That is fast and works for `0..n`, and it is a trap: a table takes its
slot from the low bits of the hash and a tag from the top 7 bits, so keys like `i * 4096` (a page offset,
a bitmask, an aligned id) all land in one slot and the table becomes a linked list.

Your hash must spread strided keys: for the 20,000 keys `i << 12`, at least 14,000 distinct values in the low
16 bits, and at least 120 of the 128 possible top-7-bit tags. It must also be at least 1.5 times faster than
the default hasher on random keys.
