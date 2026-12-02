#[cfg(not(target_os = "android"))]
mod linux;
#[cfg(not(target_os = "android"))]
pub use linux::*;
#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
pub use android::*;
#[cfg(target_os = "android")]
fn answer(n: &crate::engine::Engine, path: Option<std::path::PathBuf>) {
    let mut view = n.view.lock().unwrap();
    if !view.selecting_destination {
        return;
    }
    view.selecting_destination = false;
    if let Some(req) = view.request.take() {
        let _ = req.answer.send(path);
    }
}
