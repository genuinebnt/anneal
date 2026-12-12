`Slot<T>` is a heap cell that owns one `T` through a raw pointer, like a `Box`. A raw pointer makes the type
neither `Send` nor `Sync`, so the author added two `unsafe impl`s to make it usable across threads. They work
for `Slot<String>` and they are wrong for `Slot<Rc<u32>>`: safe code can now send the `Rc` to another thread.

Fix the two `unsafe impl` lines so that `Slot<T>` is `Send` and `Sync` exactly when it is sound to be. Do not
change anything else: the methods are correct.

The tests check a table of types with a trait probe, and run the slot on real threads.
