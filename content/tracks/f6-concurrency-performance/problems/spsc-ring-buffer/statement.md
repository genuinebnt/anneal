Write a single-producer, single-consumer ring buffer. `channel(cap)` returns a `Producer` and a `Consumer`,
each owned by one thread. The queue holds at most `cap` items.

- `push(x)` stores `x` or returns `Err(x)` if the queue is full. It never blocks.
- `pop()` takes the oldest item or returns `None` if the queue is empty. It never blocks.
- Items come out in the order they went in. Items still in the queue when both ends are gone are dropped,
  once each.

The starter is a `Mutex<VecDeque>`. It is correct and the tests time it: moving a million items between two
threads must be at least 1.5 times faster with your ring.
