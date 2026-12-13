//! Direct I/O helpers. Linux only; on other systems the module is empty and the tests skip.

#[cfg(target_os = "linux")]
pub mod dio;
