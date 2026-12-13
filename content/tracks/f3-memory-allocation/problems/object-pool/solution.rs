use std::cell::{Cell, RefCell};
use std::ops::{Deref, DerefMut};

/// A pool of reusable objects, for one thread.
pub struct Pool<T> {
    idle: RefCell<Vec<T>>,
    make: fn() -> T,
    reset: fn(&mut T),
    created: Cell<usize>,
}

/// An object on loan from a pool. Dropping it gives the object back.
pub struct Pooled<'a, T> {
    pool: &'a Pool<T>,
    item: Option<T>,
}

impl<T> Pool<T> {
    /// An empty pool. `make` builds a new object when none is idle; `reset` cleans an object as it comes back.
    pub fn new(make: fn() -> T, reset: fn(&mut T)) -> Pool<T> {
        Pool {
            idle: RefCell::new(Vec::new()),
            make,
            reset,
            created: Cell::new(0),
        }
    }

    /// Takes an idle object, or makes one.
    pub fn get(&self) -> Pooled<'_, T> {
        let item = self.idle.borrow_mut().pop().unwrap_or_else(|| {
            self.created.set(self.created.get() + 1);
            (self.make)()
        });
        Pooled {
            pool: self,
            item: Some(item),
        }
    }

    /// How many objects are waiting to be reused.
    pub fn idle(&self) -> usize {
        self.idle.borrow().len()
    }

    /// How many objects `make` has built.
    pub fn created(&self) -> usize {
        self.created.get()
    }
}

impl<T> Pooled<'_, T> {
    /// Keeps the object for good: it is not returned to the pool.
    pub fn detach(mut self) -> T {
        self.item.take().unwrap()
    }
}

impl<T> Deref for Pooled<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.item.as_ref().unwrap()
    }
}

impl<T> DerefMut for Pooled<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        self.item.as_mut().unwrap()
    }
}

impl<T> Drop for Pooled<'_, T> {
    fn drop(&mut self) {
        if let Some(mut item) = self.item.take() {
            (self.pool.reset)(&mut item);
            self.pool.idle.borrow_mut().push(item);
        }
    }
}
