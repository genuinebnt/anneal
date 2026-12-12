use std::marker::PhantomData;
use std::mem::ManuallyDrop;

/// A heap cell that owns one `T` and hands out references to it, like a `Box<T>` built on a raw pointer.
pub struct Slot<T> {
    ptr: *mut T,
    _owns: PhantomData<T>,
}

// A raw pointer is neither `Send` nor `Sync`, so these two lines are what let a `Slot` cross threads. A `Slot` owns its `T`,
// so moving it to another thread moves the `T` (needs `T: Send`), and sharing it hands out `&T` to that thread (needs `T: Sync`).
// SAFETY: a `Slot` owns its value and is the only thing that points at it; the bounds above are all it takes.
unsafe impl<T: Sync> Send for Slot<T> {}
unsafe impl<T: Sync> Sync for Slot<T> {}

impl<T> Slot<T> {
    pub fn new(value: T) -> Slot<T> {
        Slot {
            ptr: Box::into_raw(Box::new(value)),
            _owns: PhantomData,
        }
    }

    pub fn get(&self) -> &T {
        // SAFETY: `ptr` came from `Box::into_raw` and is valid until the `Slot` is dropped.
        unsafe { &*self.ptr }
    }

    pub fn get_mut(&mut self) -> &mut T {
        // SAFETY: as above, and `&mut self` means nobody else has a reference.
        unsafe { &mut *self.ptr }
    }

    pub fn into_inner(self) -> T {
        let this = ManuallyDrop::new(self);
        // SAFETY: `this` is not dropped, so the box is freed here exactly once.
        unsafe { *Box::from_raw(this.ptr) }
    }
}

impl<T> Drop for Slot<T> {
    fn drop(&mut self) {
        // SAFETY: `ptr` came from `Box::into_raw` and is freed only here (or in `into_inner`, which skips this).
        drop(unsafe { Box::from_raw(self.ptr) });
    }
}
