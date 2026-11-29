//! `amd_fidelityfx_loader_xbox.dll`: PC FidelityFX on Windows, MetalFX on macOS.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{module, serving, use_host_dir};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::{enable, module, serving};
