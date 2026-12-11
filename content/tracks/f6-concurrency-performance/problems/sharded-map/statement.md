A cache is shared by many threads and read much more often than it is written. The starter keeps one
`HashMap` behind one `Mutex`, so every operation waits for every other.

Make `ShardedMap` split its keys over `shards` independently locked maps, chosen by the key's hash. `new(0)`
makes one shard. `insert`, `get`, `remove` and `len` behave exactly as on a `HashMap`. `len` is the sum of the
shards and need not be a snapshot while writers run.

The tests run four threads of mostly reads against your map and against the starter's single mutex, and
need yours to be at least 2 times faster.
