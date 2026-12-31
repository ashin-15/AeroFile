use crate::{
    AppCore,
    engine::{Engine, Peer},
};
use android_activity::AndroidApp;
use anyhow::{Context, Result, ensure};
use jni::{
    JNIEnv, JavaVM,
    objects::{GlobalRef, JClass, JObject, JString, JValue},
    sys::{jboolean, jint},
};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};
static ACTIVITY: Mutex<Option<(JavaVM, GlobalRef)>> = Mutex::new(None);
static SAFE_INSETS: Mutex<[u32; 4]> = Mutex::new([0; 4]);
static ANIMATIONS: AtomicBool = AtomicBool::new(false);
const SMALLEST_SP: usize = 8;
/// Android's size in dp for each whole sp from `SMALLEST_SP` up, at the user's font size. A table
/// because Android 14 enlarges small text more than large text.
static FONT_SIZES: Mutex<[f32; 25]> = Mutex::new([0.; 25]);
static CORE: OnceLock<Arc<AppCore>> = OnceLock::new();
static NODE: OnceLock<Arc<Engine>> = OnceLock::new();
pub fn activity(app: &AndroidApp) {
    // The VM and Activity pointers are owned by Android for the lifetime of this entrypoint.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }.expect("Android JavaVM");
    let obj = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
    let global = vm
        .attach_current_thread()
        .unwrap()
        .new_global_ref(obj)
        .unwrap();
    *ACTIVITY.lock().unwrap() = Some((vm, global));
}
pub(crate) fn core() -> Result<Arc<AppCore>> {
    if let Some(c) = CORE.get() {
        call("browse", "")?;
        if let Some(discovery) = &c.discovery {
            discovery.advertise(c.node.receiving.load(Ordering::Acquire))?;
        }
        return Ok(c.clone());
    }
    let c = AppCore::start()?;
    Ok(CORE.get_or_init(|| c).clone())
}
fn call(method: &str, arg: &str) -> Result<String> {
    let (vm, obj) = {
        let guard = ACTIVITY.lock().unwrap();
        let (vm, obj) = guard.as_ref().context("Activity unavailable")?;
        // The Java VM lives for the process. The GlobalRef keeps this Activity alive for the call.
        (
            unsafe { JavaVM::from_raw(vm.get_java_vm_pointer()) }?,
            obj.clone(),
        )
    };
    let mut env = vm.attach_current_thread()?;
    let arg = env.new_string(arg)?;
    let value = env.call_method(
        obj,
        method,
        "(Ljava/lang/String;)Ljava/lang/String;",
        &[JValue::Object(&arg)],
    );
    if env.exception_check()? {
        env.exception_describe()?;
        env.exception_clear()?;
        anyhow::bail!("Android operation {method} failed")
    }
    let text = JString::from(value?.l()?);
    Ok(env.get_string(&text)?.into())
}
pub fn safe_insets() -> [u32; 4] {
    *SAFE_INSETS.lock().unwrap()
}
pub fn animations_enabled() -> bool {
    ANIMATIONS.load(Ordering::Relaxed)
}
pub fn sp(size: f32) -> f32 {
    let sizes = FONT_SIZES.lock().unwrap();
    let index = (size.round() as usize)
        .saturating_sub(SMALLEST_SP)
        .min(sizes.len() - 1);
    let dp = sizes[index];
    if dp > 0. {
        size * dp / (index + SMALLEST_SP) as f32
    } else {
        size
    }
}
pub fn device_name() -> Option<String> {
    call("deviceName", "")
        .ok()
        .filter(|name| !name.trim().is_empty())
}
pub fn report_error(node: &Engine, error: String) {
    node.view.lock().unwrap().android_error = Some(error);
}
pub fn pairing_addr(node: &Engine) -> iroh::EndpointAddr {
    node.ep.addr()
}
pub fn root() -> Result<PathBuf> {
    Ok(PathBuf::from(call("dataRoot", "")?))
}
pub fn staging_dir(_: &Path, root: &Path) -> Result<tempfile::TempDir> {
    Ok(tempfile::tempdir_in(root)?)
}
/// Every selected path is a copy `MainActivity.stage` made, alone in a `source-` folder.
pub fn release_source(path: &Path) {
    // Non-recursive on purpose. A copy that stays behind is swept at the next start.
    let _ = std::fs::remove_file(path);
    if let Some(folder) = path.parent() {
        let _ = std::fs::remove_dir(folder);
    }
}
pub fn publish(source: &Path, target: &Path) -> Result<()> {
    ensure!(
        call("saveVerified", &serde_json::to_string(&(source, target))?,)? == "saved",
        "Could not save to chosen document"
    );
    Ok(())
}
pub fn open(path: &Path) -> Result<()> {
    call(
        "openReceived",
        path.to_str().context("Invalid document URI")?,
    )?;
    Ok(())
}
pub fn copy_invitation(n: &Engine, link: &str) {
    if let Err(e) = call("copyInvitation", link) {
        report_error(n, e.to_string());
    }
}
pub fn share_invitation(n: &Engine, link: &str) {
    if let Err(error) = call("shareInvitation", link) {
        report_error(n, error.to_string());
    }
}
pub fn edit_target(n: &Engine, current: &str) {
    if let Err(e) = call("editTarget", current) {
        report_error(n, e.to_string());
    }
}
pub fn pick_file(n: &Engine) {
    if let Err(e) = call("pickFile", "") {
        report_error(n, e.to_string());
    }
}
pub fn scan(n: &Engine) {
    if let Err(e) = call("scanCode", "") {
        report_error(n, e.to_string());
    }
}
pub fn destination(name: &str, code: &str, batch: bool, n: &Arc<Engine>) {
    let args = serde_json::to_string(&(name, code, batch));
    if let Err(e) = args
        .map_err(anyhow::Error::from)
        .and_then(|args| call("pickDestination", &args))
    {
        n.view.lock().unwrap().selecting_destination = false;
        report_error(n, e.to_string());
    }
}
pub struct Discovery {
    node: Arc<Engine>,
}
impl Discovery {
    pub fn start(node: Arc<Engine>) -> Result<Self> {
        let _ = NODE.set(node.clone());
        call("browse", "")?;
        Ok(Self { node })
    }
    pub fn advertise(&self, on: bool) -> Result<()> {
        let msg = if on {
            format!("{} {}", self.node.ep.id(), self.node.port)
        } else {
            String::new()
        };
        call("advertise", &msg)?;
        Ok(())
    }
}
pub fn job() -> Result<()> {
    call("transferJob", "")?;
    Ok(())
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_sh_aerofile_MainActivity_event(
    mut env: JNIEnv,
    _: JObject,
    kind: JString,
    value: JString,
) {
    let Ok(kind) = env.get_string(&kind) else {
        return;
    };
    let Ok(value) = env.get_string(&value) else {
        return;
    };
    let value: String = value.into();
    let kind = kind.to_string_lossy();
    if kind == "insets" {
        let mut values = value.split_whitespace().map(str::parse::<u32>);
        if let (Some(Ok(left)), Some(Ok(top)), Some(Ok(right)), Some(Ok(bottom))) =
            (values.next(), values.next(), values.next(), values.next())
        {
            *SAFE_INSETS.lock().unwrap() = [left, top, right, bottom];
        }
        return;
    }
    if kind == "fontSizes" {
        let mut sizes = FONT_SIZES.lock().unwrap();
        for (size, dp) in sizes.iter_mut().zip(value.split_whitespace()) {
            *size = dp.parse().unwrap_or_default();
        }
        return;
    }
    if kind == "animations" {
        ANIMATIONS.store(value == "true", Ordering::Relaxed);
        return;
    }
    let Some(n) = NODE.get() else { return };
    match kind.as_ref() {
        "files" => {
            if let Ok(paths) = serde_json::from_str::<Vec<PathBuf>>(&value) {
                n.add_files(paths, 0);
            }
        }
        "link" => n.view.lock().unwrap().pasted = Some(value),
        "ad" => n.view.lock().unwrap().advertisement = value,
        "error" => report_error(n, value),
        "meter" => n.metering(value == "true"),
        "dest" => {
            if let Ok((code, path)) = serde_json::from_str::<(String, String)>(&value) {
                let mut view = n.view.lock().unwrap();
                if view.selecting_destination
                    && let Some(req) = view.request.take_if(|req| req.code == code)
                {
                    view.selecting_destination = false;
                    let _ = req.answer.send((!path.is_empty()).then(|| path.into()));
                }
            }
        }
        "lost" => {
            n.view.lock().unwrap().nearby.remove(&value);
        }
        "peer" => {
            if let Ok((key, name, id, routes)) =
                serde_json::from_str::<(String, String, String, Vec<String>)>(&value)
                && let Ok(id) = id.parse()
                && id != n.ep.id()
            {
                let mut addr = iroh::EndpointAddr::new(id);
                for socket in routes.iter().filter_map(|route| route.parse().ok()) {
                    addr = addr.with_ip_addr(socket);
                }
                if !addr.is_empty() {
                    n.view
                        .lock()
                        .unwrap()
                        .nearby
                        .insert(key, Peer { name, addr });
                }
            }
        }
        _ => {}
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_sh_aerofile_TransferJob_active(_: JNIEnv, _: JClass) -> jboolean {
    NODE.get().is_some_and(|n| n.slot.available_permits() == 0) as jboolean
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_sh_aerofile_TransferJob_stopped(_: JNIEnv, _: JClass, _reason: jint) {
    if let Some(n) = NODE.get() {
        n.interrupt_job();
    }
}

fn folder_uri(folder: &Path) -> Result<&str> {
    folder.to_str().context("Invalid Android folder URI")
}

pub fn check_batch_folder(folder: &Path) -> Result<()> {
    call("checkBatchFolder", folder_uri(folder)?)?;
    Ok(())
}

pub fn batch_stage(_: &Path, root: &Path, key: &str) -> Result<PathBuf> {
    let dir = root.join("batch-receive");
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join(key))
}

pub fn batch_clear_stage(stage: &Path) {
    let _ = std::fs::remove_file(stage);
}

pub fn batch_target(folder: &Path, name: &str) -> Result<String> {
    let names: std::collections::HashSet<String> =
        serde_json::from_str(&call("batchNames", folder_uri(folder)?)?)?;
    super::available_name(name, |candidate| Ok(names.contains(candidate)))
}

pub fn batch_reconcile(
    folder: &Path,
    stage: &Path,
    name: &str,
    key: &str,
) -> Result<Option<PathBuf>> {
    let uri = call(
        "reconcileBatchFile",
        &serde_json::to_string(&(folder_uri(folder)?, stage, name, key))?,
    )?;
    Ok((!uri.is_empty()).then(|| uri.into()))
}

pub fn batch_publish(folder: &Path, stage: &Path, name: &str, key: &str) -> Result<PathBuf> {
    std::fs::File::open(stage)?.sync_all()?;
    let uri = call(
        "publishBatchFile",
        &serde_json::to_string(&(folder_uri(folder)?, stage, name, key))?,
    )?;
    ensure!(!uri.is_empty(), "Could not verify the saved document");
    Ok(uri.into())
}

pub async fn import_batch_file(
    store: &iroh_blobs::store::fs::FsStore,
    batch: &Path,
    index: usize,
    path: &Path,
) -> Result<iroh_blobs::Hash> {
    use iroh_blobs::{
        BlobFormat,
        api::{blobs::AddPathOptions, proto::ImportMode},
    };
    let held = batch.join(format!("source-{index}"));
    // Kotlin gives us a private, immutable file. A hard link keeps its bytes alive
    // across restart or cache eviction without another full copy.
    if tokio::fs::hard_link(path, &held).await.is_ok() {
        Ok(store
            .add_path_with_opts(AddPathOptions {
                path: held,
                format: BlobFormat::Raw,
                mode: ImportMode::TryReference,
            })
            .await?
            .hash)
    } else {
        Ok(store.add_path(path).await?.hash)
    }
}
