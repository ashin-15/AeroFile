use super::answer;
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
    let guard = ACTIVITY.lock().unwrap();
    let (vm, obj) = guard.as_ref().context("Activity unavailable")?;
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
pub fn destination(name: &str, n: &Arc<Engine>) {
    if let Err(e) = call("pickDestination", name) {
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
    if kind == "animations" {
        ANIMATIONS.store(value == "true", Ordering::Relaxed);
        return;
    }
    let Some(n) = NODE.get() else { return };
    match kind.as_ref() {
        "file" => n.view.lock().unwrap().selected_file = Some(value.into()),
        "link" => n.view.lock().unwrap().pasted = Some(value),
        "ad" => n.view.lock().unwrap().advertisement = value,
        "error" => report_error(n, value),
        "meter" => n.metering(value == "true"),
        "dest" => answer(
            n,
            if value.is_empty() {
                None
            } else {
                Some(value.into())
            },
        ),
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
