//! Memory that was needed for a while and isn't any more.

/// Give it back to the computer. The C library keeps it otherwise, for every
/// thread that once needed much: after a call with a shared screen that's
/// hundreds of megabytes.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub fn give_back() {
    unsafe extern "C" {
        fn malloc_trim(pad: usize) -> std::ffi::c_int;
    }
    std::thread::spawn(|| {
        let asked = std::time::Instant::now();
        // SAFETY: only touches what nobody uses; allocating meanwhile is fine.
        unsafe { malloc_trim(0) };
        tracing::debug!(took = ?asked.elapsed(), "gave memory back");
    });
}

/// Windows does so by itself.
#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
pub fn give_back() {}
