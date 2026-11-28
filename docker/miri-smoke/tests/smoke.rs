use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};

use miri_smoke::Slot;

fn exchange(publish: std::sync::atomic::Ordering, read: std::sync::atomic::Ordering) {
    static SLOT: Slot = Slot::new();
    let t = std::thread::spawn(move || SLOT.publish(7, publish));
    while SLOT.read(read).is_none() {
        std::hint::spin_loop();
    }
    t.join().unwrap();
}

#[test]
fn sound() {
    exchange(Release, Acquire);
}

#[test]
fn racy() {
    exchange(Relaxed, Relaxed);
}
