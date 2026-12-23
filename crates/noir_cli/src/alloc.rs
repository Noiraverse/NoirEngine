//! A system allocator that counts live heap bytes, for the exam's memory
//! check. Only binaries that install it (`noir` does) have a count.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicIsize, Ordering};

static LIVE: AtomicIsize = AtomicIsize::new(0);

/// Install with `#[global_allocator] static A: Counting = Counting;`.
pub struct Counting;

// SAFETY: forwards every call to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    // A failed call (null) changes nothing, so it isn't counted (CODE-20).
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            LIVE.fetch_add(layout.size() as isize, Ordering::Relaxed);
        }
        p
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc_zeroed(layout) };
        if !p.is_null() {
            LIVE.fetch_add(layout.size() as isize, Ordering::Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size() as isize, Ordering::Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new: usize) -> *mut u8 {
        let p = unsafe { System.realloc(ptr, layout, new) };
        if !p.is_null() {
            LIVE.fetch_add(new as isize - layout.size() as isize, Ordering::Relaxed);
        }
        p
    }
}

/// Heap bytes allocated and not yet freed; 0 when [`Counting`] isn't the
/// global allocator.
pub fn live_bytes() -> isize {
    LIVE.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_allocation_counts_nothing() {
        let before = live_bytes();
        let huge = Layout::from_size_align(isize::MAX as usize / 2, 8).unwrap();
        // SAFETY: a null result is checked and nothing is written. Without `black_box`, a release
        // build leaves out an allocation that nothing uses, and takes it as one that worked.
        let p = std::hint::black_box(unsafe { Counting.alloc(huge) });
        assert!(p.is_null());
        assert_eq!(live_bytes(), before);
    }
}
