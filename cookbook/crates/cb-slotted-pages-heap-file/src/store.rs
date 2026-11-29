//! Where pages live: the `PageStore` trait, a counted in-memory disk (`SimDisk`) and a real temp file addressed with
//! positional IO (`FileDisk`, `read_at` and `write_at`, so there is no seek position to race on).

use std::fs::{File, OpenOptions};
use std::os::unix::fs::FileExt;

use crate::page::{PAGE_SIZE, Page};

pub(crate) trait PageStore {
    fn read(&mut self, id: u32) -> Page;
    fn write(&mut self, id: u32, p: &Page);
    fn allocate(&mut self) -> u32;
    fn pages(&self) -> u32;
    fn io(&self) -> (u64, u64);
    fn flip_bit(&mut self, id: u32, byte: usize);
}

#[derive(Default)]
pub(crate) struct SimDisk {
    pages: Vec<Page>,
    reads: u64,
    writes: u64,
}
impl PageStore for SimDisk {
    fn read(&mut self, id: u32) -> Page {
        self.reads += 1;
        self.pages[id as usize].clone()
    }
    fn write(&mut self, id: u32, p: &Page) {
        self.writes += 1;
        self.pages[id as usize] = p.clone();
    }
    fn allocate(&mut self) -> u32 {
        self.pages.push(Page::zeroed());
        self.pages.len() as u32 - 1
    }
    fn pages(&self) -> u32 {
        self.pages.len() as u32
    }
    fn io(&self) -> (u64, u64) {
        (self.reads, self.writes)
    }
    fn flip_bit(&mut self, id: u32, byte: usize) {
        self.pages[id as usize].b[byte] ^= 1;
    }
}

/// A file of back-to-back pages addressed with positional IO (pread/pwrite): no seek state to race on.
pub(crate) struct FileDisk {
    f: File,
    path: std::path::PathBuf,
    n: u32,
    reads: u64,
    writes: u64,
}
impl FileDisk {
    pub(crate) fn create(tag: &str) -> FileDisk {
        let path =
            std::env::temp_dir().join(format!("cookbook_heap_{}_{tag}.db", std::process::id()));
        let f = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)
            .expect("create temp file");
        FileDisk {
            f,
            path,
            n: 0,
            reads: 0,
            writes: 0,
        }
    }
}
impl Drop for FileDisk {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}
impl PageStore for FileDisk {
    fn read(&mut self, id: u32) -> Page {
        self.reads += 1;
        let mut p = Page::zeroed();
        self.f
            .read_exact_at(&mut p.b, id as u64 * PAGE_SIZE as u64)
            .expect("pread");
        p
    }
    fn write(&mut self, id: u32, p: &Page) {
        self.writes += 1;
        self.f
            .write_all_at(&p.b, id as u64 * PAGE_SIZE as u64)
            .expect("pwrite");
    }
    fn allocate(&mut self) -> u32 {
        self.n += 1;
        self.f
            .write_all_at(&[0; PAGE_SIZE], (self.n as u64 - 1) * PAGE_SIZE as u64)
            .expect("extend");
        self.n - 1
    }
    fn pages(&self) -> u32 {
        self.n
    }
    fn io(&self) -> (u64, u64) {
        (self.reads, self.writes)
    }
    fn flip_bit(&mut self, id: u32, byte: usize) {
        let mut p = self.read(id);
        p.b[byte] ^= 1;
        self.write(id, &p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_stores_count_io_the_same_way() {
        fn run(d: &mut impl PageStore) -> (u64, u64) {
            let id = d.allocate();
            let mut p = Page::new_slotted(id);
            p.insert(&[4; 12]).unwrap();
            d.write(id, &p);
            assert_eq!(d.read(id).b, p.b);
            d.io()
        }
        let mut file = FileDisk::create("store_unit");
        assert_eq!(run(&mut SimDisk::default()), run(&mut file));
        assert_eq!(file.pages(), 1);
    }
}
