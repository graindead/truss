//! Display rendering results on windows.
pub mod compositor;
// Truss patch: rounded window corners.
#[cfg(target_os = "linux")]
pub mod corners;

pub use compositor::Compositor;
pub use wgpu::Surface;
