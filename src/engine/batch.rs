use super::*;
use std::{
    collections::HashSet,
    time::{Instant, SystemTime},
};

pub(super) const ALPN: &[u8] = b"aerofile/offer/2";
pub const MAX_FILES: usize = 256;
const FRAME_LIMIT: usize = 256 * 1024;
pub(super) const SINGLE_CACHE: &str = "incoming-single";
const RETENTION: i64 = 7 * 24 * 60 * 60;
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Clone, Debug)]
pub struct SelectedFile {
    pub path: PathBuf,
    pub size: u64,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Manifest {
    id: String,
    files: Vec<Offer>,
    /// The sender's name. Only on the wire: a renamed device must still match what was approved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    from: Option<String>,
}

impl Manifest {
    fn validate(&self) -> Result<u64> {
        ensure!(
            self.id.len() == 32 && self.id.bytes().all(|byte| byte.is_ascii_hexdigit()),
            "Invalid batch ID"
        );
        ensure!(
            (2..=MAX_FILES).contains(&self.files.len()),
            "Invalid batch file count"
        );
        self.files.iter().try_fold(0u64, |total, file| {
            ensure!(
                !file.name.is_empty()
                    && file.name.len() <= 255
                    && !file.name.contains(['/', '\\'])
                    && !file.name.chars().any(char::is_control)
                    && !matches!(file.name.as_str(), "." | ".."),
                "Invalid filename"
            );
            total.checked_add(file.size).context("Batch size overflow")
        })
    }
}

// An item's index in the immutable manifest is its stable ID, including for identical files.
#[derive(Serialize, Deserialize)]
enum Response {
    Accepted,
    Declined,
    Saved(usize),
    Finished,
    Interrupted { saved: usize },
}

pub(super) fn initialize(db: &Database) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS batch_outgoing (
            id TEXT PRIMARY KEY, route TEXT NOT NULL, manifest TEXT NOT NULL,
            verify INTEGER NOT NULL, touched INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS batch_incoming (
            peer TEXT NOT NULL, id TEXT NOT NULL, manifest TEXT NOT NULL, folder TEXT NOT NULL,
            PRIMARY KEY(peer, id)
        );
        CREATE TABLE IF NOT EXISTS batch_items (
            peer TEXT NOT NULL, id TEXT NOT NULL, item INTEGER NOT NULL,
            target TEXT NOT NULL, saved_path TEXT,
            PRIMARY KEY(peer, id, item)
        );",
    )?;
    Ok(())
}

/// A link here would lead a write or a removal outside private storage.
pub(super) fn linked(path: &Path) -> bool {
    path.symlink_metadata()
        .is_ok_and(|metadata| metadata.is_symlink())
}

pub(super) fn linked_store(dir: &Path) -> bool {
    linked(dir)
        || ["data", "temp", "blobs.db", "last-attempt"]
            .iter()
            .any(|name| linked(&dir.join(name)))
}

/// Every file a transfer was saved to. A person can save into any writable folder, private
/// storage included, so cleanup never removes one of these.
pub(super) fn recorded(db: &Database) -> Result<Vec<PathBuf>> {
    let mut query = db.prepare("SELECT path FROM receipts")?;
    let paths = query
        .query_map([], |row| row.get::<_, String>(0).map(PathBuf::from))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(paths)
}

/// Only a receipt with the same file name is looked up on disk. The rest of the history can
/// point at slow or unreachable places.
fn is_recorded(path: &Path, saved: &[PathBuf]) -> bool {
    let mut same_name = saved
        .iter()
        .filter(|saved| saved.file_name() == path.file_name())
        .peekable();
    same_name.peek().is_some()
        && std::fs::canonicalize(path).is_ok_and(|path| {
            same_name.any(|saved| std::fs::canonicalize(saved).is_ok_and(|saved| saved == path))
        })
}

fn remove_private(path: &Path, saved: &[PathBuf]) -> std::io::Result<()> {
    if is_recorded(path, saved) {
        return Ok(());
    }
    match std::fs::remove_file(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

/// Removes the files the blob store in `dir` keeps for `hashes`, then each folder nothing else
/// is in. Never recursive: whatever the store did not write stays.
fn remove_store(dir: &Path, hashes: &[Hash], saved: &[PathBuf]) -> std::io::Result<()> {
    if linked_store(dir) {
        return Err(std::io::Error::other("Not removing a linked store"));
    }
    let data = dir.join("data");
    for hash in hashes {
        for kind in ["data", "obao4", "sizes4", "bitfield"] {
            remove_private(&data.join(format!("{}.{kind}", hash.to_hex())), saved)?;
        }
    }
    remove_private(&dir.join("blobs.db"), saved)?;
    for folder in [data, dir.join("temp"), dir.to_owned()] {
        let _ = std::fs::remove_dir(folder);
    }
    Ok(())
}

/// A single receive's store is named by the only hash it holds. Anything else is not ours.
pub(super) fn remove_single(dir: &Path, saved: &[PathBuf]) -> std::io::Result<()> {
    let name = dir.file_name().and_then(|name| name.to_str());
    let Some(hash) = name.and_then(|name| {
        name.parse::<Hash>()
            .ok()
            .filter(|hash| hash.to_hex() == name)
    }) else {
        return Ok(());
    };
    if linked_store(dir) {
        return Err(std::io::Error::other("Not removing a linked store"));
    }
    remove_private(&dir.join("last-attempt"), saved)?;
    remove_store(dir, &[hash], saved)
}

/// The store earlier versions shared between single receives. It lists what it holds.
pub(super) async fn remove_shared_store(dir: &Path, saved: &[PathBuf]) -> Result<()> {
    ensure!(!linked_store(dir), "Not removing a linked store");
    let hashes = if dir.join("blobs.db").is_file() {
        let store = FsStore::load(dir).await?;
        let hashes = store.blobs().list().hashes().await;
        store.shutdown().await?;
        hashes?
    } else {
        Vec::new()
    };
    Ok(remove_store(dir, &hashes, saved)?)
}

impl View {
    pub fn remove_file(&mut self, path: &Path) {
        self.files.retain(|file| file.path != path);
        self.release_unused(&[path.to_owned()]);
    }
}

impl Engine {
    pub fn add_files(&self, paths: Vec<PathBuf>, missing_path: usize) {
        let mut invalid = missing_path;
        let mut overflow = 0;
        let mut unavailable = Vec::new();
        let mut files = Vec::new();
        for path in paths {
            match std::fs::canonicalize(&path).and_then(|canonical| {
                let metadata = std::fs::metadata(&canonical)?;
                ensure_regular_readable(&canonical, &metadata)?;
                Ok((canonical, metadata))
            }) {
                Ok((canonical, metadata)) if metadata.is_file() => files.push(SelectedFile {
                    path: canonical,
                    size: metadata.len(),
                }),
                _ => {
                    invalid += 1;
                    if unavailable.len() < 3
                        && let Some(name) = path.file_name()
                    {
                        unavailable.push(name.to_string_lossy().into_owned());
                    }
                }
            }
        }
        let mut view = self.view.lock().unwrap();
        let mut seen: HashSet<_> = view.files.iter().map(|file| file.path.clone()).collect();
        for file in files {
            if seen.insert(file.path.clone()) {
                if view.files.len() == MAX_FILES {
                    overflow += 1;
                } else {
                    view.files.push(file);
                }
            }
        }
        let mut messages = Vec::new();
        if invalid > 0 {
            let names = if unavailable.is_empty() {
                String::new()
            } else {
                format!(" ({})", unavailable.join(", "))
            };
            messages.push(format!(
                "Skipped {invalid} folders or unreadable entries{names}."
            ));
        }
        if overflow > 0 {
            messages.push(format!(
                "Skipped {overflow} entries. Select up to {MAX_FILES} files."
            ));
        }
        view.selection_notice = messages.join(" ");
    }

    #[cfg(test)]
    pub async fn send_selection(
        self: &Arc<Self>,
        addr: EndpointAddr,
        paths: Vec<PathBuf>,
        verify: bool,
    ) -> Result<()> {
        ensure!(
            (1..=MAX_FILES).contains(&paths.len()),
            "Select up to {MAX_FILES} files"
        );
        self.perform(Job::Send {
            device: short_id(addr.id),
            name: None,
            target: Target::Address(addr),
            paths,
            verify,
        })
        .await
    }

    pub(super) async fn prepare_batch(
        &self,
        target: Target,
        device: String,
        name: Option<String>,
        paths: Vec<PathBuf>,
        verify: bool,
    ) -> Result<()> {
        // A remembered route is resolved first, so it is stored with the batch.
        let addr = match &target {
            Target::Address(addr) => addr.clone(),
            Target::Route(route) => match resolve(route).await {
                Ok(addr) => addr,
                Err(error) => {
                    self.phase(Phase::Connecting);
                    return Err(error);
                }
            },
        };
        self.expire_batches()?;
        let outgoing = self.root.join("outgoing");
        tokio::fs::create_dir_all(&outgoing).await?;
        let id = format!("{:032x}", rand::random::<u128>());
        let scratch = tempfile::Builder::new()
            .prefix(&id)
            .rand_bytes(0)
            .tempdir_in(&outgoing)?;
        let store = FsStore::load(scratch.path()).await?;
        let prepared = async {
            let mut files = Vec::with_capacity(paths.len());
            for (index, path) in paths.iter().enumerate() {
                let metadata = tokio::fs::metadata(path).await?;
                ensure!(metadata.is_file(), "Select regular files");
                let name = path
                    .file_name()
                    .context("Missing filename")?
                    .to_string_lossy()
                    .into();
                let hash =
                    crate::platform::import_batch_file(&store, scratch.path(), index, path).await?;
                let iroh_blobs::api::proto::BlobStatus::Complete { size } =
                    store.blobs().status(hash).await?
                else {
                    bail!("Missing prepared file");
                };
                files.push(Offer { name, size, hash });
            }
            let manifest = Manifest {
                id,
                files,
                from: None,
            };
            manifest.validate()?;
            // Leaves room for the sender's name, added when the batch is sent.
            ensure!(
                serde_json::to_vec(&manifest)?.len() <= FRAME_LIMIT - 1024,
                "Too much batch metadata"
            );
            Ok::<_, anyhow::Error>(manifest)
        }
        .await;
        store.shutdown().await?;
        let manifest = prepared?;

        if let Err(error) = self.db.lock().unwrap().execute(
            "INSERT INTO batch_outgoing VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                manifest.id,
                invite(&addr),
                serde_json::to_string(&manifest)?,
                verify,
                now()
            ],
        ) {
            return Err(error.into());
        }
        let _staged = scratch.keep();
        self.refresh_batches()?;
        let files = manifest
            .files
            .iter()
            .zip(&paths)
            .map(|(offer, path)| Item {
                name: offer.name.clone(),
                size: offer.size,
                path: Some(path.clone()),
            })
            .collect::<Vec<_>>();
        let id = manifest.id.clone();
        self.batches.lock().unwrap().insert(
            id.clone(),
            Sources {
                device,
                files: files.clone(),
            },
        );
        self.update(|transfer| {
            transfer.total = files.iter().map(|file| file.size).sum();
            transfer.files = files;
            transfer.retry = Some(Job::Resume(id));
        });
        self.phase(Phase::Connecting);
        self.run_batch(addr, name, &manifest, verify).await
    }

    /// The files and device of a batch, from this run if possible and from its manifest if not.
    pub(super) fn batch_sources(&self, id: &str) -> Sources {
        if let Some(sources) = self.batches.lock().unwrap().get(id) {
            return sources.clone();
        }
        let stored: Option<(String, String)> = self
            .db
            .lock()
            .unwrap()
            .query_row(
                "SELECT route, manifest FROM batch_outgoing WHERE id = ?",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .ok();
        let route = stored.as_ref().and_then(|(route, _)| {
            url::Url::parse(route)
                .ok()?
                .query_pairs()
                .find(|(key, _)| key == "id")?
                .1
                .parse()
                .ok()
        });
        let files = stored
            .and_then(|(_, manifest)| serde_json::from_str::<Manifest>(&manifest).ok())
            .map(|manifest| {
                manifest
                    .files
                    .into_iter()
                    .map(|offer| Item {
                        name: offer.name,
                        size: offer.size,
                        path: None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        Sources {
            device: route.map_or_else(
                || "the recipient".into(),
                |id| self.identify(id, None).label(),
            ),
            files,
        }
    }

    #[cfg(test)]
    pub async fn resume_batch(self: &Arc<Self>, id: String) -> Result<()> {
        self.perform(Job::Resume(id)).await
    }

    pub(super) async fn resume(&self, id: String) -> Result<()> {
        self.expire_batches()?;
        let (route, manifest, verify): (String, String, bool) = self
            .db
            .lock()
            .unwrap()
            .query_row(
                "SELECT route, manifest, verify FROM batch_outgoing WHERE id = ?",
                [&id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .map_err(|_| {
                self.update(|transfer| transfer.retry = None);
                self.phase(Phase::Preparing);
                anyhow::anyhow!("This batch is no longer available")
            })?;
        let manifest: Manifest = serde_json::from_str(&manifest)?;
        let addr = self.locate(Target::Route(route)).await?;
        let name = self.identify(addr.id, None).name;
        self.db.lock().unwrap().execute(
            "UPDATE batch_outgoing SET touched = ? WHERE id = ?",
            params![now(), id],
        )?;
        #[cfg(target_os = "android")]
        crate::platform::job()?;
        self.run_batch(addr, name, &manifest, verify).await
    }

    pub fn discard_batch(self: &Arc<Self>, id: &str) -> Result<()> {
        let _slot = self
            .clone()
            .try_slot()
            .context("Another transfer is active")?;
        let mut view = self.view.lock().unwrap();
        if matches!(&view.transfer, Some(Transfer { retry: Some(Job::Resume(current)), .. }) if current == id)
        {
            view.transfer = None;
        }
        drop(view);
        self.batches.lock().unwrap().remove(id);
        self.remove_batch(id)
    }

    fn remove_batch(&self, id: &str) -> Result<()> {
        self.db
            .lock()
            .unwrap()
            .execute("DELETE FROM batch_outgoing WHERE id = ?", [id])?;
        let _ = std::fs::remove_dir_all(self.root.join("outgoing").join(id));
        self.refresh_batches()
    }

    pub(super) fn expire_batches(&self) -> Result<()> {
        let expired = {
            let db = self.db.lock().unwrap();
            let mut query = db.prepare("SELECT id FROM batch_outgoing WHERE touched < ?")?;
            query
                .query_map([now() - RETENTION], |row| row.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        for id in expired {
            self.remove_batch(&id)?;
        }
        self.clean_batch_cache("incoming-batches")?;
        self.clean_batch_cache("outgoing")?;
        self.clean_batch_cache(SINGLE_CACHE)?;
        Ok(())
    }

    fn clean_batch_cache(&self, name: &str) -> Result<()> {
        if linked(&self.root.join(name)) {
            return Ok(());
        }
        let dirs = match std::fs::read_dir(self.root.join(name)) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        for entry in dirs.flatten() {
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            let modified = entry
                .path()
                .join("last-attempt")
                .metadata()
                .and_then(|marker| marker.modified())
                .or_else(|_| metadata.modified());
            if metadata.is_dir()
                && modified
                    .ok()
                    .and_then(|time| time.elapsed().ok())
                    .is_some_and(|age| age.as_secs() >= RETENTION as u64)
            {
                if name == "outgoing" {
                    let known: bool = self.db.lock().unwrap().query_row(
                        "SELECT EXISTS(SELECT 1 FROM batch_outgoing WHERE id = ?)",
                        [entry.file_name().to_string_lossy().as_ref()],
                        |row| row.get(0),
                    )?;
                    if known {
                        continue;
                    }
                }
                let _ = if name == SINGLE_CACHE {
                    // Its own statement, so the database is unlocked before any file is touched.
                    let saved = recorded(&self.db.lock().unwrap())?;
                    remove_single(&entry.path(), &saved)
                } else {
                    std::fs::remove_dir_all(entry.path())
                };
            }
        }
        Ok(())
    }

    pub(super) fn refresh_batches(&self) -> Result<()> {
        let rows = {
            let db = self.db.lock().unwrap();
            let mut query =
                db.prepare("SELECT id, manifest FROM batch_outgoing ORDER BY touched DESC")?;
            query
                .query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        let resumable = rows
            .into_iter()
            .map(|(id, manifest)| {
                let manifest: Manifest = serde_json::from_str(&manifest)?;
                Ok::<_, anyhow::Error>((
                    id,
                    format!(
                        "{} files · {}",
                        manifest.files.len(),
                        manifest.files[0].name
                    ),
                ))
            })
            .collect::<Result<Vec<_>>>()?;
        self.view.lock().unwrap().resumable = resumable;
        Ok(())
    }

    async fn run_batch(
        &self,
        addr: EndpointAddr,
        name: Option<String>,
        manifest: &Manifest,
        verify: bool,
    ) -> Result<()> {
        let compare = verify && !self.trusted(addr.id);
        let conn = self
            .connect(addr.clone(), ALPN, compare.then_some(pairing::BATCH_ALPN))
            .await?;
        self.show_code(&conn, addr, name)?;
        let result = self.serve_batch(&conn, manifest, compare).await;
        // A failure is reported from the connection as the peer left it, so only close on success.
        if result.is_ok() {
            conn.close(0u32.into(), b"finished");
        }
        result
    }

    async fn serve_batch(
        &self,
        conn: &Connection,
        manifest: &Manifest,
        compare: bool,
    ) -> Result<()> {
        let total = manifest.validate()?;
        let held = pairing::is_held(conn.alpn());
        if held {
            self.compare_first(conn).await?;
        }
        let (mut offer, mut reply) = conn.open_bi().await?;
        let mut message = serde_json::to_value(manifest)?;
        if let Some(from) = self.own_name() {
            message["from"] = from.into();
        }
        offer.write_all(&serde_json::to_vec(&message)?).await?;
        offer.finish()?;
        if compare && !held {
            self.require_codes(conn).await?;
        }
        self.phase(Phase::Waiting);
        match timeout(Duration::from_secs(190), read_response(&mut reply)).await?? {
            Response::Declined => {
                self.update(|transfer| transfer.retry = None);
                self.phase(Phase::Declined);
                return self.remove_batch(&manifest.id);
            }
            Response::Accepted => {}
            Response::Interrupted { saved } if saved <= manifest.files.len() => {
                bail!(
                    "Recipient saved {saved}/{} files. Ask them to choose a folder and resume.",
                    manifest.files.len()
                );
            }
            _ => bail!("Unexpected batch response"),
        }
        let store = FsStore::load(self.root.join("outgoing").join(&manifest.id)).await?;
        let result = async {
            let mut allowed = false;
            let mut saved = HashSet::new();
            let mut saved_bytes = 0;
            let mut transferred = 0u64;
            let mut unreported = 0u64;
            self.progress(0, 0);
            let by_hash: HashMap<_, _> = manifest.files.iter().map(|file| (file.hash, file)).collect();
            let mut tick = Instant::now();
            loop {
                // Keep the read alive while serving a blob stream. A cancelled frame read could
                // consume only part of a frame and leave the next read out of sync.
                let mut response = std::pin::pin!(read_response(&mut reply));
                let frame = loop {
                    tokio::select! {
                        frame = &mut response => break frame?,
                        pair = provider::StreamPair::accept(conn, EventSender::DEFAULT) => {
                            let mut pair = pair?;
                            let BlobRequest::Get(req) = timeout(Duration::from_secs(10), pair.read_request()).await?? else {
                                bail!("Unexpected batch content request");
                            };
                            let file = by_hash.get(&req.hash).context("Content is outside this batch")?;
                            let (bytes, _) = requested_bytes(&req, file)?;
                            tokio::select! {
                                result = self.network_gate(&mut allowed) => result?,
                                _ = conn.closed() => bail!("Recipient disconnected. Resume from Transfers."),
                            }
                            if transferred == 0 {
                                self.progress(saved_bytes, 0);
                            }
                            provider::handle_get(pair, (*store).clone(), req).await?;
                            transferred = transferred.saturating_add(bytes).min(file.size);
                            let done = (saved_bytes + transferred).min(total);
                            unreported += bytes.min(file.size);
                            if tick.elapsed() >= PROGRESS_INTERVAL || done == total {
                                self.progress(done, std::mem::take(&mut unreported));
                                tick = Instant::now();
                            }
                        }
                    }
                };
                match frame {
                    Response::Saved(index) if index < manifest.files.len() && saved.insert(index) => {
                        saved_bytes += manifest.files[index].size;
                        transferred = 0;
                        self.confirmed(&manifest.id, index);
                        self.progress(saved_bytes, std::mem::take(&mut unreported));
                        self.update(|transfer| transfer.saved = saved.len());
                    }
                    Response::Finished if saved.len() == manifest.files.len() => {
                        // Record the success before any await that a late stop could cancel.
                        self.saved();
                        self.batches.lock().unwrap().remove(&manifest.id);
                        self.remove_batch(&manifest.id)?;
                        break Ok(());
                    }
                    Response::Interrupted { saved } if saved <= manifest.files.len() => {
                        bail!("Recipient saved {saved}/{} files. Check the recipient and resume from Transfers.", manifest.files.len());
                    }
                    _ => bail!("Unexpected batch status"),
                }
            }
        }.await;
        store.shutdown().await?;
        result
    }

    pub(super) async fn receive_batch(&self, conn: Connection, offered: Offered) -> Result<()> {
        let Offered {
            mut reply,
            mut stream,
        } = offered;
        let wire = timeout(Duration::from_secs(10), stream.read_to_end(FRAME_LIMIT)).await??;
        let mut manifest: Manifest = serde_json::from_slice(&wire)?;
        let claimed = manifest.from.take();
        let total = manifest.validate()?;
        let peer = conn.remote_id();
        let peer_text = peer.to_string();
        let existing: Option<(String, String)> = {
            use rusqlite::OptionalExtension;
            self.db
                .lock()
                .unwrap()
                .query_row(
                    "SELECT manifest, folder FROM batch_incoming WHERE peer = ? AND id = ?",
                    params![peer_text, manifest.id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?
        };
        self.learn_name(peer, claimed.as_deref())?;
        let from = self.identify(peer, claimed.as_deref());
        self.incoming_transfer(&from, &manifest.files);
        let folder = if let Some((original, folder)) = existing {
            ensure!(
                serde_json::from_str::<Manifest>(&original)? == manifest,
                "Batch changed after approval"
            );
            let folder = PathBuf::from(folder);
            let (pending, saved): (u16, u16) = self.db.lock().unwrap().query_row(
                "SELECT count(*) - count(saved_path), count(saved_path)
                 FROM batch_items WHERE peer = ? AND id = ?",
                params![peer_text, manifest.id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            if usize::from(saved) == manifest.files.len()
                || check_folder(folder.clone()).await.is_ok()
            {
                folder
            } else {
                ensure!(
                    pending == 0,
                    "Reopen the original folder to check the interrupted save"
                );
                let Some(new_folder) = self
                    .choose_batch_folder(
                        &conn,
                        &from,
                        &manifest,
                        total,
                        "Choose a new folder for pending files",
                        true,
                    )
                    .await?
                else {
                    write_response(
                        &mut reply,
                        &Response::Interrupted {
                            saved: usize::from(saved),
                        },
                    )
                    .await?;
                    reply.finish()?;
                    let _ = timeout(Duration::from_secs(5), conn.closed()).await;
                    return Ok(());
                };
                self.db.lock().unwrap().execute(
                    "UPDATE batch_incoming SET folder = ? WHERE peer = ? AND id = ?",
                    params![
                        new_folder
                            .to_str()
                            .context("Unsupported destination path")?,
                        peer_text,
                        manifest.id
                    ],
                )?;
                new_folder
            }
        } else {
            let label = format!("{} files", manifest.files.len());
            let Some(folder) = self
                .choose_batch_folder(&conn, &from, &manifest, total, &label, false)
                .await?
            else {
                self.phase(Phase::Declined);
                write_response(&mut reply, &Response::Declined).await?;
                reply.finish()?;
                let _ = timeout(Duration::from_secs(5), conn.closed()).await;
                return Ok(());
            };
            self.db.lock().unwrap().execute(
                "INSERT INTO batch_incoming VALUES (?1, ?2, ?3, ?4)",
                params![
                    peer_text,
                    manifest.id,
                    serde_json::to_string(&manifest)?,
                    folder.to_str().context("Unsupported destination path")?
                ],
            )?;
            folder
        };
        #[cfg(target_os = "android")]
        crate::platform::job()?;
        write_response(&mut reply, &Response::Accepted).await?;
        self.phase(Phase::Transferring);
        let cache = self
            .root
            .join("incoming-batches")
            .join(format!("{peer_text}-{}", manifest.id));
        ensure!(
            !linked_store(&cache) && !linked(&self.root.join("incoming-batches")),
            "AeroFile's private storage is linked elsewhere"
        );
        let incoming = FsStore::load(&cache).await?;
        tokio::fs::write(cache.join("last-attempt"), now().to_string()).await?;
        let mut saved = 0;
        let result = self
            .download_batch(&conn, &mut reply, &manifest, &folder, &incoming, &mut saved)
            .await;
        let shutdown = incoming.shutdown().await;
        if let Err(error) = result {
            let _ = write_response(&mut reply, &Response::Interrupted { saved }).await;
            let _ = reply.finish();
            let _ = timeout(Duration::from_secs(5), conn.closed()).await;
            bail!("Saved {saved}/{} files. {error:#}", manifest.files.len());
        }
        shutdown?;
        self.saved();
        let _ = tokio::fs::remove_dir_all(cache).await;
        write_response(&mut reply, &Response::Finished).await?;
        reply.finish()?;
        let _ = timeout(Duration::from_secs(5), conn.closed()).await;
        Ok(())
    }

    async fn choose_batch_folder(
        &self,
        conn: &Connection,
        from: &Device,
        manifest: &Manifest,
        total: u64,
        label: &str,
        replacement: bool,
    ) -> Result<Option<PathBuf>> {
        let (answer, decision) = oneshot::channel();
        self.view.lock().unwrap().request = Some(Request {
            offer: Offer {
                name: label.into(),
                size: total,
                hash: manifest.files[0].hash,
            },
            files: manifest.files.clone(),
            from: from.clone(),
            code: code(conn)?,
            answer,
            replacement,
        });
        let chosen = tokio::select! {
            decision = timeout(Duration::from_secs(180), decision) => decision??,
            _ = conn.closed() => bail!("Sender disconnected"),
        };
        if let Some(folder) = &chosen {
            check_folder(folder.clone()).await?;
        }
        Ok(chosen)
    }

    async fn download_batch(
        &self,
        conn: &Connection,
        reply: &mut iroh::endpoint::SendStream,
        manifest: &Manifest,
        folder: &Path,
        incoming: &FsStore,
        saved: &mut usize,
    ) -> Result<()> {
        use rusqlite::OptionalExtension;
        let peer = conn.remote_id().to_string();
        let mut stop = std::pin::pin!(self.stopped());
        let mut completed_bytes = 0;
        let mut allowed = false;
        let mut tick = Instant::now();
        let mut unreported = 0;
        self.progress(0, 0);
        for (index, file) in manifest.files.iter().enumerate() {
            tokio::select! {
                biased;
                _ = &mut stop => bail!("Transfer stopped. Ask the sender to resume."),
                _ = std::future::ready(()) => {}
            }
            let record: Option<(String, Option<String>)> = self.db.lock().unwrap().query_row(
                "SELECT target, saved_path FROM batch_items WHERE peer = ? AND id = ? AND item = ?",
                params![peer, manifest.id, index as u16],
                |row| Ok((row.get(0)?, row.get(1)?)),
            ).optional()?;
            if !matches!(record, Some((_, Some(_)))) {
                let key = format!("{}-{}-{index}", &peer[..12], manifest.id);
                let stage = crate::platform::batch_stage(folder, &self.root, &key)?;
                let pending = record.map(|(target, _)| target);
                let reconciled = if let Some(target) = &pending {
                    let folder = folder.to_owned();
                    let stage = stage.clone();
                    let target = target.clone();
                    let key = key.clone();
                    let hash = file.hash;
                    tokio::task::spawn_blocking(move || {
                        let path =
                            crate::platform::batch_reconcile(&folder, &stage, &target, &key)?;
                        if path.is_some() {
                            let mut input = std::fs::File::open(&stage)?;
                            let mut hasher = bao_tree::blake3::Hasher::new();
                            std::io::copy(&mut input, &mut hasher)?;
                            ensure!(
                                Hash::from(hasher.finalize()) == hash,
                                "The published file changed during recovery"
                            );
                        }
                        Ok::<_, anyhow::Error>(path.map(|path| (target, path)))
                    })
                    .await??
                } else {
                    None
                };
                let (target, path) = if let Some(saved) = reconciled {
                    saved
                } else {
                    let scratch =
                        tempfile::tempdir_in(stage.parent().context("Missing staging folder")?)?;
                    let verified = scratch.path().join("verified");
                    for offset in (0..file.size.max(1)).step_by(WINDOW as usize) {
                        tokio::select! {
                            result = self.network_gate(&mut allowed) => result?,
                            _ = conn.closed() => bail!("Sender disconnected"),
                            _ = &mut stop => bail!("Transfer stopped. Ask the sender to resume."),
                        }
                        let end = offset.saturating_add(WINDOW).min(file.size);
                        let request = if file.size == 0 {
                            GetRequest::blob(file.hash)
                        } else {
                            GetRequest::blob_ranges(
                                file.hash,
                                ChunkRanges::from(
                                    ChunkNum(offset / 1024)..ChunkNum(end.div_ceil(1024)),
                                ),
                            )
                        };
                        let local = incoming.remote().local_for_request(request).await?;
                        if !local.is_complete() {
                            unreported += end - offset;
                            tokio::select! {
                                result = incoming.remote().execute_get(conn.clone(), local.missing()) => { result?; }
                                _ = &mut stop => bail!("Transfer stopped. Ask the sender to resume."),
                            }
                        }
                        if tick.elapsed() >= PROGRESS_INTERVAL {
                            self.progress(completed_bytes + end, std::mem::take(&mut unreported));
                            tick = Instant::now();
                        }
                    }
                    incoming.export(file.hash, &verified).await?;
                    ensure!(
                        verified.metadata()?.len() == file.size,
                        "Offered file size differs from verified size"
                    );
                    let target = if let Some(target) = pending {
                        target
                    } else {
                        let folder = folder.to_owned();
                        let name = file.name.clone();
                        let target = tokio::task::spawn_blocking(move || {
                            crate::platform::batch_target(&folder, &name)
                        })
                        .await??;
                        self.db.lock().unwrap().execute(
                            "INSERT INTO batch_items VALUES (?1, ?2, ?3, ?4, NULL)",
                            params![peer, manifest.id, index as u16, target],
                        )?;
                        target
                    };
                    tokio::fs::rename(&verified, &stage).await?;
                    let folder = folder.to_owned();
                    let staged = stage.clone();
                    tokio::task::spawn_blocking(move || {
                        crate::platform::batch_publish(&folder, &staged, &target, &key)
                            .map(|path| (target, path))
                    })
                    .await??
                };
                {
                    let mut db = self.db.lock().unwrap();
                    let transaction = db.transaction()?;
                    let saved_path = path.to_str().context("Unsupported saved path")?;
                    transaction.execute(
                        "UPDATE batch_items SET saved_path = ? WHERE peer = ? AND id = ? AND item = ?",
                        params![saved_path, peer, manifest.id, index as u16],
                    )?;
                    transaction.execute(
                        "INSERT INTO receipts(peer,name,hash,path) VALUES(?,?,?,?)",
                        params![peer, target, file.hash.to_string(), saved_path],
                    )?;
                    transaction.commit()?;
                }
                crate::platform::batch_clear_stage(&stage);
                self.view.lock().unwrap().completed = Some(path);
            }
            *saved += 1;
            completed_bytes += file.size;
            self.progress(completed_bytes, std::mem::take(&mut unreported));
            self.update(|transfer| transfer.saved = *saved);
            write_response(reply, &Response::Saved(index)).await?;
        }
        Ok(())
    }
}

fn ensure_regular_readable(path: &Path, metadata: &std::fs::Metadata) -> std::io::Result<()> {
    if !metadata.is_file() {
        return Err(std::io::Error::other("Not a regular file"));
    }
    std::fs::File::open(path)?;
    Ok(())
}

async fn check_folder(folder: PathBuf) -> Result<()> {
    tokio::task::spawn_blocking(move || crate::platform::check_batch_folder(&folder)).await?
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

async fn write_response(
    stream: &mut iroh::endpoint::SendStream,
    response: &Response,
) -> Result<()> {
    let data = serde_json::to_vec(response)?;
    stream.write_u16(data.len().try_into()?).await?;
    stream.write_all(&data).await?;
    Ok(())
}

async fn read_response(stream: &mut iroh::endpoint::RecvStream) -> Result<Response> {
    let len = stream.read_u16().await? as usize;
    ensure!((1..=128).contains(&len), "Invalid batch response size");
    let mut bytes = [0u8; 128];
    stream.read_exact(&mut bytes[..len]).await?;
    Ok(serde_json::from_slice(&bytes[..len])?)
}

#[cfg(all(test, not(target_os = "android")))]
mod tests {
    use super::*;

    async fn endpoint(root: PathBuf) -> Result<Arc<Engine>> {
        Engine::start_configured(root, Default::default(), RelayMode::Disabled, Some(0)).await
    }

    async fn pending_request(receiver: &Engine) -> Result<Request> {
        Ok(timeout(Duration::from_secs(10), async {
            loop {
                if let Some(request) = receiver.view.lock().unwrap().request.take() {
                    return request;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await?)
    }

    #[test]
    fn manifest_rejects_unsafe_names_count_and_size_overflow() {
        let offer = Offer {
            name: "file".into(),
            size: 8,
            hash: Hash::new(b"contents"),
        };
        let mut manifest = Manifest {
            id: "a".repeat(32),
            files: vec![offer.clone(); 2],
            from: None,
        };
        assert_eq!(manifest.validate().unwrap(), 16);
        for name in ["", ".", "..", "nested/file", "nested\\file", "line\nbreak"] {
            manifest.files[0].name = name.into();
            assert!(manifest.validate().is_err());
        }
        manifest.files[0] = offer.clone();
        manifest.files[0].size = u64::MAX;
        assert!(manifest.validate().is_err());
        manifest.files = vec![offer; MAX_FILES + 1];
        assert!(manifest.validate().is_err());
    }

    #[test]
    fn selection_merges_paths_and_keeps_same_name_from_other_folders() -> Result<()> {
        let rt = tokio::runtime::Runtime::new()?;
        rt.block_on(async {
            let root = tempfile::tempdir()?;
            let node = endpoint(root.path().join("state")).await?;
            let first = root.path().join("first");
            let second = root.path().join("second");
            std::fs::create_dir(&first)?;
            std::fs::create_dir(&second)?;
            let a = first.join("example");
            let b = second.join("example");
            std::fs::write(&a, b"a")?;
            std::fs::write(&b, b"bb")?;
            node.add_files(vec![a.clone(), a.clone(), first], 1);
            {
                let view = node.view.lock().unwrap();
                assert_eq!(view.files.len(), 1);
                assert!(view.selection_notice.contains("Skipped 2"));
            }
            node.add_files(vec![a, b], 0);
            assert_eq!(node.view.lock().unwrap().files.len(), 2);
            node.ep.close().await;
            Ok(())
        })
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn batch_uses_one_approval_and_keeps_conflicting_names() -> Result<()> {
        let root = tempfile::tempdir()?;
        let sender = endpoint(root.path().join("sender")).await?;
        let receiver = endpoint(root.path().join("receiver")).await?;
        receiver.receiving.store(true, Ordering::Release);
        let addr = resolve(&format!("127.0.0.1:{}", receiver.port)).await?;
        let destination = root.path().join("dest");
        let source = root.path().join("source");
        std::fs::create_dir(&destination)?;
        std::fs::create_dir(&source)?;
        let occupied = destination.join("shared.txt");
        std::fs::write(&occupied, b"existing")?;
        let large = vec![42; WINDOW as usize + 13];
        let first = source.join("shared.txt");
        let second = root.path().join("shared.txt");
        std::fs::write(&first, &large)?;
        std::fs::write(&second, [])?;
        let send = tokio::spawn({
            let sender = sender.clone();
            async move {
                sender
                    .send_selection(addr, vec![first, second], false)
                    .await
            }
        });
        let request = pending_request(&receiver).await?;
        assert_eq!(request.files.len(), 2);
        assert_eq!(request.offer.size, large.len() as u64);
        assert!(!destination.join("shared (1).txt").exists());
        request.answer.send(Some(destination.clone())).unwrap();
        timeout(Duration::from_secs(30), send).await???;
        assert_eq!(std::fs::read(occupied)?, b"existing");
        assert_eq!(std::fs::read(destination.join("shared (1).txt"))?, large);
        assert_eq!(std::fs::read(destination.join("shared (2).txt"))?, b"");
        assert!(sender.view.lock().unwrap().resumable.is_empty());
        tokio::join!(sender.ep.close(), receiver.ep.close());
        Ok(())
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "runs a 256-file and 2 GiB local benchmark in a temporary directory"]
    async fn compares_batch_and_legacy_throughput() -> Result<()> {
        let sources = tempfile::tempdir()?;
        let mut small_files = Vec::with_capacity(MAX_FILES);
        for index in 0..MAX_FILES {
            let path = sources.path().join(format!("small-{index}.bin"));
            std::fs::write(&path, vec![index as u8; 4096])?;
            small_files.push(path);
        }
        let large = sources.path().join("large.bin");
        std::fs::File::create(&large)?.set_len(2 * 1024 * 1024 * 1024 + 1)?;
        let mixed = vec![large, small_files[0].clone(), small_files[1].clone()];
        for (name, files) in [
            ("256 small files", small_files),
            ("mixed 2 GiB batch", mixed),
        ] {
            let legacy = measure_delivery(&files, false).await?;
            let batch = measure_delivery(&files, true).await?;
            println!(
                "{name}: legacy {legacy:.3?}, batch {batch:.3?}, {:.2}x legacy throughput",
                legacy.as_secs_f64() / batch.as_secs_f64()
            );
        }
        Ok(())
    }

    async fn measure_delivery(files: &[PathBuf], batch: bool) -> Result<Duration> {
        let root = tempfile::tempdir()?;
        let sender = endpoint(root.path().join("sender")).await?;
        let receiver = endpoint(root.path().join("receiver")).await?;
        let destination = root.path().join("dest");
        std::fs::create_dir(&destination)?;
        receiver.receiving.store(true, Ordering::Release);
        let address = resolve(&format!("127.0.0.1:{}", receiver.port)).await?;
        let start = Instant::now();
        let selections: Vec<_> = if batch {
            vec![files.to_vec()]
        } else {
            files.iter().cloned().map(|file| vec![file]).collect()
        };
        for paths in selections {
            let target = if batch {
                destination.clone()
            } else {
                destination.join(paths[0].file_name().unwrap())
            };
            let send = tokio::spawn({
                let sender = sender.clone();
                let address = address.clone();
                async move { sender.send_selection(address, paths, false).await }
            });
            let request = pending_request(&receiver).await?;
            request.answer.send(Some(target)).unwrap();
            timeout(Duration::from_secs(180), send).await???;
            timeout(Duration::from_secs(5), async {
                while receiver.slot.available_permits() == 0 {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
            })
            .await?;
        }
        let elapsed = start.elapsed();
        for source in files {
            let target = destination.join(source.file_name().unwrap());
            assert_eq!(source.metadata()?.len(), target.metadata()?.len());
        }
        tokio::join!(sender.ep.close(), receiver.ep.close());
        Ok(elapsed)
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn batch_replays_publication_after_both_apps_restart() -> Result<()> {
        let root = tempfile::tempdir()?;
        let sender_root = root.path().join("sender");
        let receiver_root = root.path().join("receiver");
        let sender = endpoint(sender_root.clone()).await?;
        let receiver = endpoint(receiver_root.clone()).await?;
        let destination = root.path().join("dest");
        std::fs::create_dir(&destination)?;
        let first = root.path().join("first");
        let second = root.path().join("second");
        std::fs::write(&first, b"first file")?;
        std::fs::write(&second, b"second file")?;
        let addr = EndpointAddr::new(receiver.ep.id())
            .with_ip_addr(format!("127.0.0.1:{}", receiver.port).parse()?);
        // Receiving is disabled. Preparation should still survive a failed connection.
        assert!(
            sender
                .send_selection(addr, vec![first, second], false)
                .await
                .is_err()
        );
        let (id, raw_manifest): (String, String) = sender.db.lock().unwrap().query_row(
            "SELECT id, manifest FROM batch_outgoing",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let peer = sender.ep.id().to_string();
        let receiver_id = receiver.ep.id();
        receiver.db.lock().unwrap().execute(
            "INSERT INTO batch_incoming VALUES (?1, ?2, ?3, ?4)",
            params![peer, id, raw_manifest, destination.to_str()],
        )?;
        receiver.db.lock().unwrap().execute(
            "INSERT INTO batch_items VALUES (?1, ?2, 0, 'first', NULL)",
            params![peer, id],
        )?;
        let key = format!("{}-{id}-0", &peer[..12]);
        let stage = crate::platform::batch_stage(&destination, &receiver_root, &key)?;
        std::fs::write(&stage, b"first file")?;
        let first_target = crate::platform::batch_publish(&destination, &stage, "first", &key)?;
        let original = std::fs::metadata(&first_target)?;
        // The file exists, but the receipt transaction did not run before the crash.
        tokio::join!(sender.ep.close(), receiver.ep.close());
        drop(sender);
        drop(receiver);

        let sender = endpoint(sender_root).await?;
        let receiver = endpoint(receiver_root.clone()).await?;
        assert_eq!(receiver.ep.id(), receiver_id);
        receiver.receiving.store(true, Ordering::Release);
        let address = format!("127.0.0.1:{}", receiver.port).parse()?;
        sender.view.lock().unwrap().nearby.insert(
            "receiver".into(),
            Peer {
                name: "receiver".into(),
                addr: EndpointAddr::new(receiver_id).with_ip_addr(address),
            },
        );
        // A linked marker would have the receiver overwrite whatever it points at.
        let cache = receiver_root
            .join("incoming-batches")
            .join(format!("{peer}-{id}"));
        let outside = root.path().join("outside");
        std::fs::write(&outside, b"not ours")?;
        std::fs::create_dir_all(&cache)?;
        std::os::unix::fs::symlink(&outside, cache.join("last-attempt"))?;
        let refused = timeout(Duration::from_secs(20), sender.resume_batch(id.clone())).await?;
        assert!(refused.is_err());
        assert_eq!(std::fs::read(&outside)?, b"not ours");
        std::fs::remove_file(cache.join("last-attempt"))?;
        timeout(Duration::from_secs(10), async {
            while receiver.slot.available_permits() == 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await?;

        timeout(Duration::from_secs(20), sender.resume_batch(id)).await??;
        use std::os::unix::fs::MetadataExt;
        assert_eq!(original.ino(), std::fs::metadata(first_target)?.ino());
        assert_eq!(std::fs::read(destination.join("second"))?, b"second file");
        assert_eq!(std::fs::read_dir(destination)?.count(), 2);
        assert!(receiver.view.lock().unwrap().request.is_none());
        assert!(sender.view.lock().unwrap().resumable.is_empty());
        tokio::join!(sender.ep.close(), receiver.ep.close());
        Ok(())
    }

    /// Sends one file and returns the content bytes the recipient asked for. With `interrupt`,
    /// the receiver is paused after that many verified windows and then stopped, and the second
    /// value is how far it had got.
    async fn send_one(
        sender: &Arc<Engine>,
        receiver: &Arc<Engine>,
        source: &Path,
        target: &Path,
        interrupt: Option<u64>,
    ) -> Result<(Option<u64>, u64)> {
        let addr = resolve(&format!("127.0.0.1:{}", receiver.port)).await?;
        timeout(Duration::from_secs(10), async {
            while receiver.slot.available_permits() == 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await?;
        receiver.meter.send_replace(interrupt == Some(0));
        let send = tokio::spawn({
            let sender = sender.clone();
            let source = source.to_owned();
            async move {
                sender
                    .send_file(Target::Address(addr), None, &source, false)
                    .await
            }
        });
        let request = pending_request(receiver).await?;
        request.answer.send(Some(target.to_owned())).unwrap();
        let mut reached = 0;
        if let Some(windows) = interrupt {
            let done = |view: &View| view.transfer.as_ref().map_or(0, |transfer| transfer.done);
            if windows > 0 {
                timeout(Duration::from_secs(20), async {
                    loop {
                        {
                            // Holding the view stops the receiver before its next window.
                            let view = receiver.view.lock().unwrap();
                            if done(&view) >= windows * WINDOW {
                                receiver.meter.send_replace(true);
                                break;
                            }
                        }
                        tokio::task::yield_now().await;
                    }
                })
                .await?;
            }
            reached = timeout(Duration::from_secs(20), async {
                loop {
                    {
                        let view = receiver.view.lock().unwrap();
                        if view.transfer.as_ref().map(|transfer| &transfer.phase)
                            == Some(&Phase::Paused)
                        {
                            return done(&view);
                        }
                    }
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
            })
            .await?;
            receiver.stop();
        }
        let sent = timeout(Duration::from_secs(30), send).await??;
        Ok((sent.ok(), reached))
    }

    fn stores(state: &Path) -> Result<Vec<String>> {
        let mut names = std::fs::read_dir(state.join(SINGLE_CACHE))?
            .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
            .collect::<Result<Vec<_>>>()?;
        names.sort();
        Ok(names)
    }

    fn age_store(state: &Path, store: &str, days: u64) -> Result<()> {
        std::fs::File::options()
            .write(true)
            .open(state.join(SINGLE_CACHE).join(store).join("last-attempt"))?
            .set_modified(SystemTime::now() - Duration::from_secs(days * 24 * 60 * 60))?;
        Ok(())
    }

    // The old shared store is removed once, and no saved file is lost with it, wherever the
    // person saved it and whatever they named it.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn old_shared_store_is_removed_once_without_saved_files() -> Result<()> {
        let root = tempfile::tempdir()?;
        let state = root.path().join("receiver");
        let old = state.join("incoming");
        std::fs::create_dir_all(&old)?;
        let [large, small] = [("large", 100_000), ("small", 8)].map(|(name, size)| {
            let path = root.path().join(name);
            std::fs::write(&path, vec![7; size]).map(|()| path)
        });
        let store = FsStore::load(&old).await?;
        let large = store.add_path(large?).await?.hash;
        // Small content stays in the database, so these names are free to save under.
        let small = store.add_path(small?).await?.hash;
        store.shutdown().await?;
        let owned = old.join("data").join(format!("{}.data", large.to_hex()));
        assert!(owned.is_file());
        let received = old.join("data").join(format!("{}.data", small.to_hex()));
        let similar = old.join("data").join(format!("{}.data", "a".repeat(32)));
        for path in [&received, &similar] {
            std::fs::write(path, b"saved by the person")?;
        }
        let db = Database::open(state.join("aerofile.db"))?;
        db.execute_batch(
            "CREATE TABLE receipts (id INTEGER PRIMARY KEY, peer TEXT, name TEXT, hash TEXT, path TEXT);",
        )?;
        db.execute("INSERT INTO receipts(path) VALUES(?)", [received.to_str()])?;
        drop(db);

        let receiver = endpoint(state.clone()).await?;
        assert!(!owned.exists());
        assert!(!old.join("blobs.db").exists());
        for path in [&received, &similar] {
            assert_eq!(std::fs::read(path)?, b"saved by the person");
        }
        receiver.ep.close().await;
        drop(receiver);

        std::fs::write(old.join("blobs.db"), b"saved there later")?;
        let receiver = endpoint(state.clone()).await?;
        assert_eq!(std::fs::read(old.join("blobs.db"))?, b"saved there later");
        receiver.ep.close().await;
        Ok(())
    }

    // Cleanup leaves what it did not write: folders that are not a receive's store, saved files,
    // and anything reached through a link.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cleanup_stays_inside_its_own_stores() -> Result<()> {
        let root = tempfile::tempdir()?;
        let state = root.path().join("receiver");
        let outside = root.path().join("outside");
        let singles = state.join(SINGLE_CACHE);
        let source = root.path().join("source");
        std::fs::write(&source, vec![3; 100_000])?;
        let [linked_root, linked_data, holds_saved, sent] =
            [&b"root"[..], b"data", b"saved", &std::fs::read(&source)?]
                .map(|content| Hash::new(content).to_hex());

        // The shared store's data folder has been moved elsewhere and linked back.
        let old = state.join("incoming");
        let store = FsStore::load(&old).await?;
        let shared = store.add_path(&source).await?.hash.to_hex();
        store.shutdown().await?;
        std::fs::create_dir_all(&outside)?;
        std::fs::rename(old.join("data"), outside.join("shared"))?;
        std::os::unix::fs::symlink(outside.join("shared"), old.join("data"))?;

        let mine = singles.join("mine");
        let through_data = singles.join(&linked_data);
        let saved_in = singles.join(&holds_saved).join("data");
        for folder in [&mine, &through_data, &saved_in] {
            std::fs::create_dir_all(folder)?;
        }
        std::os::unix::fs::symlink(&outside, singles.join(&linked_root))?;
        std::os::unix::fs::symlink(&outside, through_data.join("data"))?;
        std::os::unix::fs::symlink(&outside, singles.join(&sent))?;
        let saved = saved_in.join(format!("{holds_saved}.sizes4"));
        let kept = [
            mine.join("blobs.db"),
            mine.join("last-attempt"),
            saved.clone(),
            outside.join("blobs.db"),
            outside.join("last-attempt"),
            outside.join(format!("{linked_data}.data")),
            outside.join("shared").join(format!("{shared}.data")),
        ];
        for path in &kept[..6] {
            std::fs::write(path, b"not ours")?;
        }
        let contents = kept
            .iter()
            .map(std::fs::read)
            .collect::<std::io::Result<Vec<_>>>()?;
        for folder in [&mine, &through_data, &singles.join(&holds_saved), &outside] {
            std::fs::write(folder.join("last-attempt"), b"not ours")?;
            std::fs::File::options()
                .write(true)
                .open(folder.join("last-attempt"))?
                .set_modified(SystemTime::UNIX_EPOCH)?;
        }
        let db = Database::open(state.join("aerofile.db"))?;
        db.execute_batch(
            "CREATE TABLE receipts (id INTEGER PRIMARY KEY, peer TEXT, name TEXT, hash TEXT, path TEXT);",
        )?;
        db.execute("INSERT INTO receipts(path) VALUES(?)", [saved.to_str()])?;
        drop(db);

        let sender = endpoint(root.path().join("sender")).await?;
        let receiver = endpoint(state).await?;
        receiver.receiving.store(true, Ordering::Release);
        let target = root.path().join("target");
        let refused = send_one(&sender, &receiver, &source, &target, None).await;
        assert_eq!(refused?.0, None);
        assert!(!target.exists());
        for (path, content) in kept.iter().zip(contents) {
            assert_eq!(std::fs::read(path)?, content, "{}", path.display());
        }

        // A store whose marker is a link: writing it would create the file it points at.
        let other_source = root.path().join("other-source");
        std::fs::write(&other_source, b"another file")?;
        let marked = singles.join(Hash::new(b"another file").to_hex());
        let absent = outside.join("absent");
        std::fs::create_dir_all(&marked)?;
        std::os::unix::fs::symlink(&absent, marked.join("last-attempt"))?;
        let refused = send_one(&sender, &receiver, &other_source, &target, None).await;
        assert_eq!(refused?.0, None);
        assert!(!absent.exists());
        assert!(!target.exists());
        tokio::join!(sender.ep.close(), receiver.ep.close());

        // The whole folder of single stores is a link.
        let elsewhere = root.path().join("elsewhere");
        let expired = elsewhere.join(&linked_root);
        let other = root.path().join("other");
        std::fs::create_dir_all(&expired)?;
        std::fs::create_dir_all(&other)?;
        std::os::unix::fs::symlink(&elsewhere, other.join(SINGLE_CACHE))?;
        std::fs::write(expired.join("blobs.db"), b"not ours")?;
        std::fs::write(expired.join("last-attempt"), b"not ours")?;
        std::fs::File::options()
            .write(true)
            .open(expired.join("last-attempt"))?
            .set_modified(SystemTime::UNIX_EPOCH)?;
        let receiver = endpoint(other).await?;
        assert_eq!(std::fs::read(expired.join("blobs.db"))?, b"not ours");
        receiver.ep.close().await;
        Ok(())
    }

    // A single receive leaves no private copy once saved, an
    // unfinished one resumes and expires after seven days, and the sender's file is kept.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn single_receive_keeps_a_private_copy_only_while_unfinished() -> Result<()> {
        let root = tempfile::tempdir()?;
        let state = root.path().join("receiver");
        let sender = endpoint(root.path().join("sender")).await?;
        let receiver = endpoint(state.clone()).await?;
        receiver.receiving.store(true, Ordering::Release);

        let [saved, recent, stale] = ["saved", "recent", "stale"].map(|name| {
            let path = root.path().join(name);
            let bytes: Vec<u8> = name.bytes().cycle().take(32 * WINDOW as usize).collect();
            std::fs::write(&path, bytes).map(|()| path)
        });
        let (saved, recent, stale) = (saved?, recent?, stale?);
        let target = root.path().join("target");

        let (sent, reached) = send_one(&sender, &receiver, &saved, &target, Some(2)).await?;
        assert_eq!(sent, None);
        assert!((2 * WINDOW..32 * WINDOW).contains(&reached));
        assert_eq!(stores(&state)?.len(), 1);
        let (sent, _) = send_one(&sender, &receiver, &saved, &target, None).await?;
        assert_eq!(sent, Some(32 * WINDOW - reached));
        assert_eq!(stores(&state)?, Vec::<String>::new());
        assert_eq!(std::fs::read(&target)?, std::fs::read(&saved)?);

        sender.add_files(vec![saved.clone()], 0);
        let listed = sender.view.lock().unwrap().files[0].path.clone();
        let listed_target = root.path().join("listed-target");
        let addr = resolve(&format!("127.0.0.1:{}", receiver.port)).await?;
        let send = tokio::spawn({
            let sender = sender.clone();
            let listed = listed.clone();
            async move { sender.send_selection(addr, vec![listed], false).await }
        });
        pending_request(&receiver)
            .await?
            .answer
            .send(Some(listed_target))
            .unwrap();
        timeout(Duration::from_secs(30), send).await???;
        // The row leaves the list after the verified save; the person's own file stays.
        assert!(sender.view.lock().unwrap().files.is_empty());
        assert!(saved.exists());

        let (again, unused) = (root.path().join("again"), root.path().join("unused"));
        let recent_store = Hash::new(std::fs::read(&recent)?).to_string();
        let stale_store = Hash::new(std::fs::read(&stale)?).to_string();
        for (source, windows) in [(&stale, 2), (&recent, 0)] {
            send_one(&sender, &receiver, source, &unused, Some(windows)).await?;
        }
        age_store(&state, &recent_store, 6)?;
        age_store(&state, &stale_store, 8)?;
        // No restart: the next receive sweeps first, so nothing of the expired store is reused.
        let (sent, _) = send_one(&sender, &receiver, &stale, &again, None).await?;
        assert_eq!(sent, Some(32 * WINDOW));
        assert_eq!(stores(&state)?, std::slice::from_ref(&recent_store));
        send_one(&sender, &receiver, &stale, &unused, Some(0)).await?;
        age_store(&state, &stale_store, 8)?;
        tokio::join!(sender.ep.close(), receiver.ep.close());
        drop(receiver);
        let receiver = endpoint(state.clone()).await?;
        assert_eq!(stores(&state)?, [recent_store]);
        assert_eq!(std::fs::read(&target)?, std::fs::read(&saved)?);
        receiver.ep.close().await;
        Ok(())
    }
}
