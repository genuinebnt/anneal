//! Direct I/O helpers: `O_DIRECT` on Linux (`dio`), and on macOS, which has neither `O_DIRECT` nor `io_uring`, `F_NOCACHE`
//! with POSIX asynchronous reads completed through `kqueue` (`mac`). Both read into the buffers of `buf`.

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod buf;
#[cfg(target_os = "linux")]
pub mod dio;
#[cfg(target_os = "macos")]
pub mod mac;
