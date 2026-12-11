Latency metrics are recorded by every request thread and read by one reporter. The starter keeps the bucket
counts behind a `Mutex`, so every request waits for the lock.

`bucket_of` and `upper_bound` are given: values below 64 have a bucket each, and above that there are 32
buckets per power of two. Write the `Histogram` without a lock:

- `record(v)` adds one to `v`'s bucket and can be called from any number of threads at once.
- `count()` is the number of recorded values.
- `quantile(q)` returns `upper_bound` of the bucket that holds the value of rank `ceil(q * count)` (at
  least 1) in sorted order. `q` is clamped to 0 to 1. With nothing recorded it returns 0.

The tests record from eight threads and compare against sorting the values, and time four threads against
the starter's mutex (3 times faster needed).
