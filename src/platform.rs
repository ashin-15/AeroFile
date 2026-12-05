#[cfg(not(target_os = "android"))]
mod linux;
#[cfg(not(target_os = "android"))]
pub use linux::*;
#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
pub use android::*;
fn available_name(
    name: &str,
    mut exists: impl FnMut(&str) -> anyhow::Result<bool>,
) -> anyhow::Result<String> {
    if !exists(name)? {
        return Ok(name.to_owned());
    }
    let path = std::path::Path::new(name);
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or(name);
    let extension = path.extension().and_then(|extension| extension.to_str());
    for number in 1..=10_000 {
        let suffix = match extension {
            Some(extension) if extension.len() < 200 => format!(" ({number}).{extension}"),
            _ => format!(" ({number})"),
        };
        let max = 255 - suffix.len();
        let end = stem.floor_char_boundary(stem.len().min(max));
        let candidate = format!("{}{suffix}", &stem[..end]);
        if !exists(&candidate)? {
            return Ok(candidate);
        }
    }
    anyhow::bail!("Could not find an unused destination name");
}
