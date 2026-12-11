`Queue` is a bounded queue between producer and consumer threads. `push` waits for room, `pop` waits for an
item, and `close` ends it: pushes fail, and pops return `None` once the queue is empty.

The code compiles and the happy path works, but under load some threads sleep forever. Find the two places that
fail to wake a waiting thread and fix them.

Each test runs under a three-second limit and fails with a message if a thread is still waiting.
