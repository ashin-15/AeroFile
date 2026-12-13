use crate::engine::{Engine, Peer};
use anyhow::{Context, Result};
use mdns_sd::{DaemonEvent, ServiceDaemon, ServiceEvent, ServiceInfo};
use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::Arc,
    thread::{self, JoinHandle},
};
const SERVICE: &str = "_aerofile._udp.local.";
pub(crate) fn device_name() -> String {
    std::fs::read_to_string("/etc/hostname")
        .ok()
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Linux".into())
}
pub fn pairing_addr(node: &Engine) -> iroh::EndpointAddr {
    let mut addr = node.ep.addr();
    if let Ok(interfaces) = if_addrs::get_if_addrs() {
        let active: std::collections::BTreeSet<_> = interfaces
            .iter()
            .filter(|iface| iface.is_oper_up() && !iface.is_loopback())
            .map(if_addrs::Interface::ip)
            .collect();
        addr.addrs.retain(|route| match route {
            iroh::TransportAddr::Ip(socket) => active.contains(&socket.ip()),
            _ => true,
        });
    }
    addr
}
pub fn root() -> Result<PathBuf> {
    Ok(directories::ProjectDirs::from("sh", "AeroFile", "AeroFile")
        .context("No application data directory")?
        .data_dir()
        .into())
}
pub(crate) fn interface_scale_path() -> Result<PathBuf> {
    Ok(directories::ProjectDirs::from("sh", "AeroFile", "AeroFile")
        .context("No application configuration directory")?
        .config_dir()
        .join("interface-scale"))
}
pub fn staging_dir(target: &Path, _: &Path) -> Result<tempfile::TempDir> {
    Ok(tempfile::tempdir_in(
        target.parent().context("Invalid destination")?,
    )?)
}
pub fn publish(source: &Path, target: &Path) -> Result<()> {
    std::fs::hard_link(source, target).context("Choose an unused filename in a writable folder")?;
    Ok(())
}
pub fn pick_file(n: &Arc<Engine>) -> JoinHandle<()> {
    let node = n.clone();
    thread::spawn(move || {
        if let Some(paths) = rfd::FileDialog::new().pick_files() {
            node.add_files(paths, 0);
        }
    })
}
pub fn destination(name: &str, code: &str, n: &Engine) -> Option<JoinHandle<()>> {
    // Keep the answer tied to this offer even if its sender disconnects while the picker is open.
    let request = {
        let mut view = n.view.lock().unwrap();
        let request = view.request.take_if(|request| request.code == code)?;
        view.notice = "Choosing a save location".into();
        request
    };
    let view = n.view.clone();
    let name = name.to_owned();
    Some(thread::spawn(move || {
        let picker = rfd::FileDialog::new();
        let path = if request.files.is_empty() {
            picker.set_file_name(name).save_file()
        } else {
            picker.pick_folder()
        };
        let mut view = view.lock().unwrap();
        let cancelled = path.is_none();
        if request.answer.send(path).is_ok() && cancelled {
            view.notice = "You declined the request".into();
        }
    }))
}
pub fn open(path: &Path) -> Result<()> {
    std::process::Command::new("xdg-open").arg(path).spawn()?;
    Ok(())
}
pub struct Discovery {
    daemon: ServiceDaemon,
    info: ServiceInfo,
}
impl Discovery {
    pub fn start(n: Arc<Engine>) -> Result<Self> {
        let daemon = ServiceDaemon::new()?;
        let id = n.ep.id().to_string();
        let name = device_name();
        let instance = format!("AeroFile-{}", &id[..12]);
        let info = ServiceInfo::new(
            SERVICE,
            &instance,
            &format!("{instance}.local."),
            "",
            n.port,
            &[("id", id.as_str()), ("name", name.as_str())][..],
        )?
        .enable_addr_auto();
        let browse = daemon.browse(SERVICE)?;
        let monitor = daemon.monitor()?;
        let node = n.clone();
        std::thread::spawn(move || {
            while let Ok(event) = monitor.recv() {
                match event {
                    DaemonEvent::Announce(..)
                        if node.receiving.load(std::sync::atomic::Ordering::Acquire) =>
                    {
                        node.view.lock().unwrap().advertisement = "Discoverable nearby".into()
                    }
                    DaemonEvent::Error(e) => {
                        node.view.lock().unwrap().advertisement = format!("Discovery: {e}")
                    }
                    _ => {}
                }
            }
        });
        std::thread::spawn(move || {
            while let Ok(event) = browse.recv() {
                let mut v = n.view.lock().unwrap();
                match event {
                    ServiceEvent::ServiceResolved(s) => {
                        let Some(id) = s
                            .txt_properties
                            .get_property_val_str("id")
                            .and_then(|id| id.parse().ok())
                        else {
                            continue;
                        };
                        if id == n.ep.id() {
                            continue;
                        }
                        let mut addr = iroh::EndpointAddr::new(id);
                        for ip in &s.addresses {
                            addr = addr.with_ip_addr(SocketAddr::new(ip.to_ip_addr(), s.port));
                        }
                        v.nearby.insert(
                            s.fullname.clone(),
                            Peer {
                                name: s
                                    .txt_properties
                                    .get_property_val_str("name")
                                    .unwrap_or("Nearby device")
                                    .into(),
                                addr,
                            },
                        );
                    }
                    ServiceEvent::ServiceRemoved(_, key) => {
                        v.nearby.remove(&key);
                    }
                    _ => {}
                }
            }
        });
        Ok(Self { daemon, info })
    }
    pub fn advertise(&self, on: bool) -> Result<()> {
        if on {
            self.daemon.register(self.info.clone())?;
        } else {
            self.daemon.unregister(self.info.get_fullname())?;
        }
        Ok(())
    }
}

pub fn check_batch_folder(folder: &Path) -> Result<()> {
    tempfile::tempfile_in(folder).context("Choose a writable folder")?;
    Ok(())
}

pub fn batch_stage(folder: &Path, _: &Path, key: &str) -> Result<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};

    // The private staging directory is on the destination filesystem for no-replace publication.
    let dir = folder.join(format!(".aerofile-{key}.part"));
    match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            let metadata = std::fs::symlink_metadata(&dir)?;
            anyhow::ensure!(
                metadata.is_dir() && metadata.permissions().mode() & 0o077 == 0,
                "The batch staging path is in use"
            );
        }
        Err(error) => return Err(error.into()),
    }
    Ok(dir.join("verified"))
}

pub fn batch_clear_stage(stage: &Path) {
    let _ = std::fs::remove_file(stage);
    if let Some(parent) = stage.parent() {
        let _ = std::fs::remove_dir(parent);
    }
}

pub fn batch_target(folder: &Path, name: &str) -> Result<String> {
    super::available_name(name, |candidate| {
        match std::fs::symlink_metadata(folder.join(candidate)) {
            Ok(_) => Ok(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error.into()),
        }
    })
}

pub fn batch_reconcile(
    folder: &Path,
    stage: &Path,
    name: &str,
    _: &str,
) -> Result<Option<PathBuf>> {
    use std::os::unix::fs::MetadataExt;
    let target = folder.join(name);
    match std::fs::symlink_metadata(&target) {
        Ok(final_meta) => {
            let staged_meta = std::fs::symlink_metadata(stage)
                .context("A destination file exists and its save could not be confirmed")?;
            anyhow::ensure!(
                staged_meta.is_file()
                    && staged_meta.dev() == final_meta.dev()
                    && staged_meta.ino() == final_meta.ino(),
                "The destination filename is now in use"
            );
            Ok(Some(target))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub fn batch_publish(folder: &Path, stage: &Path, name: &str, _: &str) -> Result<PathBuf> {
    let target = folder.join(name);
    std::fs::File::open(stage)?.sync_all()?;
    publish(stage, &target)?;
    std::fs::File::open(folder)?.sync_all()?;
    Ok(target)
}

pub async fn import_batch_file(
    store: &iroh_blobs::store::fs::FsStore,
    _: &Path,
    _: usize,
    path: &Path,
) -> Result<iroh_blobs::Hash> {
    Ok(store.add_path(path).await?.hash)
}
