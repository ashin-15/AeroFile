#[cfg(not(target_os = "android"))]
fn main() -> eframe::Result {
    if std::env::var_os("DISPLAY").is_some_and(|display| !display.is_empty())
        && std::env::var_os("AEROFILE_NATIVE_WAYLAND").is_none()
    {
        // Winit 0.30 delivers file drop events through its X11 backend. On a Wayland
        // session with XWayland, let winit use that display before it creates any threads.
        // SAFETY: this runs on process startup before the application starts any threads.
        unsafe {
            std::env::remove_var("WAYLAND_DISPLAY");
            std::env::remove_var("WAYLAND_SOCKET");
        }
    }
    aerofile::desktop()
}
#[cfg(target_os = "android")]
fn main() {}
