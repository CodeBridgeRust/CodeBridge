//! Test-only panic probe (`tests/ffi_panic_safety.rs`).
//!
//! The FFI layer cannot force the generator to panic from the outside, so the
//! emitter sink checks this flag on every write: when armed, the first write
//! raises a panic *inside* the emitter, which `ffi_wrap_json` must catch before
//! it reaches the `extern "C"` boundary.
//!
//! The flag is thread-local, so arming it in one test does not affect the
//! generation runs of tests running concurrently on other threads.

use std::cell::Cell;

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
}

/// Arm the probe: the next emitter write panics.
pub fn arm() {
    ARMED.with(|flag| flag.set(true));
}

/// Disarm the probe.
pub fn disarm() {
    ARMED.with(|flag| flag.set(false));
}

/// Whether the probe is currently armed.
pub fn armed() -> bool {
    ARMED.with(|flag| flag.get())
}
