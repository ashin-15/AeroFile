#[cfg(not(target_os = "android"))]
fn main() -> eframe::Result {
    aerofile::desktop()
}
#[cfg(target_os = "android")]
fn main() {}
