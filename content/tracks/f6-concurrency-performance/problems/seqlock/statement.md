A `SeqLock<T>` holds a value that one thread updates and many threads read. The starter uses a `Mutex`: every
read takes the lock, so readers wait for each other and for the writer.

Make readers lock-free. `write(v)` is called by one thread at a time; `read()` may be called by any number of
threads at the same moment as a write, and must return a value from one complete `write`, never a mix of two
(a torn read).

- Keep a sequence number. Even means stable, odd means a write is in progress.
- `write`: make the number odd, write the data, make the number even.
- `read`: read the number, copy the data, read the number again. Use the copy only if both readings are the
  same even number. Otherwise try again.

The tests write `[i; 8]` while three threads read, and every read must have all eight words equal and never go
backwards. They also time three readers against the starter's mutex, with the writer pausing briefly between writes, and need 2 times.
