//! The heap limit, enforced in the allocator rather than by QuickJS.
//!
//! When QuickJS hits its own limit it tries to throw an `InternalError("out
//! of memory")`, but building that error needs memory too. Depending on
//! exactly where the limit falls, it often can't, and the script ends up
//! throwing a bare `null`. That happens on every platform (roughly half the
//! allocation patterns tried). Enforcing the limit here lets the host count
//! refusals and report out-of-memory reliably, whatever JS ends up throwing.

use std::sync::{
    Arc,
    atomic::{AtomicU64, AtomicUsize, Ordering},
};

use rquickjs::allocator::{Allocator, RustAllocator};

#[derive(Debug)]
pub(crate) struct Budget {
    limit: usize,
    used: AtomicUsize,
    refusals: AtomicU64,
}

impl Budget {
    pub fn new(limit: usize) -> Arc<Self> {
        Arc::new(Self {
            limit,
            used: AtomicUsize::new(0),
            refusals: AtomicU64::new(0),
        })
    }

    pub fn limit(&self) -> usize {
        self.limit
    }

    /// Number of allocations refused so far. Compare against an earlier
    /// value to tell whether anything ran out of memory in between.
    pub fn refusals(&self) -> u64 {
        self.refusals.load(Ordering::Relaxed)
    }

    fn admit(&self, additional: usize) -> bool {
        let ok = self.used.load(Ordering::Relaxed).saturating_add(additional) <= self.limit;
        if !ok {
            self.refusals.fetch_add(1, Ordering::Relaxed);
        }
        ok
    }
}

/// QuickJS allocator backed by Rust's global allocator, capped by a [`Budget`].
/// QuickJS serialises all calls (they happen under the runtime lock), so the
/// check-then-allocate sequences below don't race.
pub(crate) struct LimitedAllocator(pub Arc<Budget>);

unsafe impl Allocator for LimitedAllocator {
    fn alloc(&mut self, size: usize) -> *mut u8 {
        if !self.0.admit(size) {
            return std::ptr::null_mut();
        }
        let ptr = RustAllocator.alloc(size);
        if !ptr.is_null() {
            // SAFETY: `ptr` was just returned by RustAllocator.
            let usable = unsafe { RustAllocator::usable_size(ptr) };
            self.0.used.fetch_add(usable, Ordering::Relaxed);
        }
        ptr
    }

    fn calloc(&mut self, count: usize, size: usize) -> *mut u8 {
        let Some(total) = count.checked_mul(size) else {
            return std::ptr::null_mut();
        };
        if !self.0.admit(total) {
            return std::ptr::null_mut();
        }
        let ptr = RustAllocator.calloc(count, size);
        if !ptr.is_null() {
            // SAFETY: `ptr` was just returned by RustAllocator.
            let usable = unsafe { RustAllocator::usable_size(ptr) };
            self.0.used.fetch_add(usable, Ordering::Relaxed);
        }
        ptr
    }

    unsafe fn dealloc(&mut self, ptr: *mut u8) {
        if ptr.is_null() {
            return;
        }
        // SAFETY: the caller guarantees `ptr` came from this allocator.
        unsafe {
            let usable = RustAllocator::usable_size(ptr);
            self.0.used.fetch_sub(usable, Ordering::Relaxed);
            RustAllocator.dealloc(ptr);
        }
    }

    unsafe fn realloc(&mut self, ptr: *mut u8, new_size: usize) -> *mut u8 {
        if ptr.is_null() {
            return self.alloc(new_size);
        }
        // SAFETY: the caller guarantees `ptr` came from this allocator.
        let old = unsafe { RustAllocator::usable_size(ptr) };
        if new_size > old && !self.0.admit(new_size - old) {
            // Like C realloc: the old block stays valid.
            return std::ptr::null_mut();
        }
        // SAFETY: as above.
        let new = unsafe { RustAllocator.realloc(ptr, new_size) };
        if !new.is_null() {
            // SAFETY: `new` was just returned by RustAllocator.
            let usable = unsafe { RustAllocator::usable_size(new) };
            self.0.used.fetch_sub(old, Ordering::Relaxed);
            self.0.used.fetch_add(usable, Ordering::Relaxed);
        }
        new
    }

    unsafe fn usable_size(ptr: *mut u8) -> usize {
        // SAFETY: the caller guarantees `ptr` came from this allocator.
        unsafe { RustAllocator::usable_size(ptr) }
    }
}
