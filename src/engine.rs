use anyhow::{Context, Result, bail, ensure};
use bao_tree::{ChunkNum, ChunkRanges};
use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMode, SecretKey,
    endpoint::{ConnectOptions, Connection, presets},
};
use iroh_blobs::{Hash, store::fs::FsStore};
use iroh_blobs::{
    protocol::{GetRequest, Request as BlobRequest},
    provider::{self, events::EventSender},
};

use rusqlite::{Connection as Database, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::{Semaphore, oneshot, watch},
    time::timeout,
};

mod batch;
mod device;
mod pairing;
mod transfer;
pub use batch::SelectedFile;
pub use device::{Device, Remembered};
pub use pairing::Pairing;
use pairing::{Hello, Offered};
pub use transfer::{Direction, Failure, Item, Job, Phase, Target, Transfer};
use transfer::{Sources, short_id};

const ALPN: &[u8] = b"aerofile/offer/1";
const WINDOW: u64 = 1024 * 1024;
#[derive(Clone, Debug)]
pub struct Peer {
    pub name: String,
    pub addr: EndpointAddr,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub name: String,
    pub size: u64,
    pub hash: Hash,
}
pub struct Request {
    pub offer: Offer,
    pub files: Vec<Offer>,
    pub from: Device,
    pub code: String,
    pub answer: oneshot::Sender<Option<PathBuf>>,
    /// The first folder for this batch became unusable and another is needed.
    #[cfg_attr(target_os = "android", allow(dead_code))]
    pub replacement: bool,
}
#[derive(Default)]
pub struct View {
    pub nearby: BTreeMap<String, Peer>,
    pub transfer: Option<Transfer>,
    pub discovery_error: Option<String>,
    pub advertisement: String,
    pub request: Option<Request>,
    pub pairing: Option<Pairing>,
    pub code: String,
    pub files: Vec<SelectedFile>,
    /// Sources of the send in flight. Their private copies must outlive a Remove until it ends.
    sending: Vec<PathBuf>,
    pub selection_notice: String,
    pub resumable: Vec<(String, String)>,
    #[cfg(target_os = "android")]
    pub pasted: Option<String>,
    #[cfg(target_os = "android")]
    pub android_error: Option<String>,
    pub completed: Option<PathBuf>,
    pub selecting_destination: bool,
    /// The recipient of the current send, and the name to remember it by.
    pub trust_target: Option<(EndpointAddr, Option<String>)>,
    pub verify_sender: Option<oneshot::Sender<bool>>,
}
pub type Shared = Arc<Mutex<View>>;
pub struct Engine {
    pub ep: Endpoint,
    pub view: Shared,
    pub db: Mutex<Database>,
    pub receiving: AtomicBool,
    pub slot: Semaphore,
    pub port: u16,
    /// What this device calls itself.
    pub name: Mutex<Option<String>>,
    root: PathBuf,
    meter: watch::Sender<bool>,
    consent: tokio::sync::Notify,
    stop: watch::Sender<Option<Stop>>,
    /// The connection of the current transfer, closed on stop.
    live: Mutex<Option<Connection>>,
    batches: Mutex<HashMap<String, Sources>>,
}
#[derive(Clone, Copy)]
enum Stop {
    User,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    System,
}
pub fn invite(addr: &EndpointAddr) -> String {
    let mut url = url::Url::parse("aerofile://pair").unwrap();
    url.query_pairs_mut()
        .append_pair("id", &addr.id.to_string());
    for ip in addr.ip_addrs() {
        url.query_pairs_mut().append_pair("at", &ip.to_string());
    }
    for relay in addr.relay_urls() {
        url.query_pairs_mut().append_pair("via", relay.as_str());
    }
    url.into()
}
/// An invitation to hand to another person. It also says what this device is called.
pub fn invitation(addr: &EndpointAddr, name: Option<&str>) -> String {
    let mut url = url::Url::parse(&invite(addr)).unwrap();
    if let Some(name) = name {
        url.query_pairs_mut().append_pair("name", name);
    }
    url.into()
}
pub async fn resolve(input: &str) -> Result<EndpointAddr> {
    Ok(resolve_named(input).await?.0)
}
/// Also returns the name the other device claims, when it gives one.
pub async fn resolve_named(input: &str) -> Result<(EndpointAddr, Option<String>)> {
    if let Ok(ip) = input.trim().parse::<SocketAddr>() {
        let mut stream = timeout(Duration::from_secs(6), TcpStream::connect(ip)).await??;
        let mut id = [0; 64];
        timeout(Duration::from_secs(4), stream.read_exact(&mut id)).await??;
        let addr = EndpointAddr::new(std::str::from_utf8(&id)?.parse()?).with_ip_addr(ip);
        // Older versions close after the ID, which leaves this empty.
        let mut name = Vec::new();
        let named = timeout(
            Duration::from_secs(1),
            stream
                .take(device::NAME_BYTES as u64)
                .read_to_end(&mut name),
        )
        .await;
        let name = matches!(named, Ok(Ok(_)))
            .then(|| device::clean(&String::from_utf8_lossy(&name)))
            .flatten();
        return Ok((addr, name));
    }
    let url = url::Url::parse(input.trim())?;
    ensure!(
        url.scheme() == "aerofile" && url.host_str() == Some("pair"),
        "Enter an AeroFile invitation or IP:port"
    );
    let pairs: Vec<_> = url.query_pairs().collect();
    let mut addr = EndpointAddr::new(
        pairs
            .iter()
            .find(|(k, _)| k == "id")
            .context("Missing device identity")?
            .1
            .parse()?,
    );
    let mut name = None;
    for (k, v) in pairs {
        match k.as_ref() {
            "name" => name = device::clean(&v),
            "at" => addr = addr.with_ip_addr(v.parse()?),
            "via" => addr = addr.with_relay_url(v.parse()?),
            _ => {}
        }
    }
    ensure!(!addr.is_empty(), "Invitation has no route");
    Ok((addr, name))
}
pub fn configured_port() -> Result<u16> {
    Ok(std::env::var("AEROFILE_PORT")
        .ok()
        .map(|value| value.parse().context("Invalid AEROFILE_PORT"))
        .transpose()?
        .unwrap_or(if cfg!(target_os = "android") {
            0
        } else {
            41735
        }))
}
fn code(connection: &Connection) -> Result<String> {
    let mut bytes = [0; 5];
    connection
        .export_keying_material(&mut bytes, b"EXPORTER-AeroFile-Pairing-v1", b"")
        .map_err(|_| anyhow::anyhow!("Could not generate pairing code"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02X}")).collect())
}
fn own_name() -> Option<String> {
    #[cfg(target_os = "android")]
    return crate::platform::device_name();
    #[cfg(not(target_os = "android"))]
    Some(crate::platform::device_name())
}
impl Engine {
    pub async fn start(root: PathBuf, view: Shared) -> Result<Arc<Self>> {
        let relay = std::env::var("AEROFILE_RELAY")
            .ok()
            .or(option_env!("AEROFILE_RELAY").map(str::to_owned));
        let mode = match relay {
            Some(s) => RelayMode::custom([s.parse()?]),
            None => RelayMode::Disabled,
        };
        Self::start_configured(root, view, mode, Some(configured_port()?)).await
    }
    async fn start_configured(
        root: PathBuf,
        view: Shared,
        mode: RelayMode,
        local_port: Option<u16>,
    ) -> Result<Arc<Self>> {
        std::fs::create_dir_all(&root)?;
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700))?;
        let db = Database::open(root.join("aerofile.db"))?;
        db.execute_batch("CREATE TABLE IF NOT EXISTS identity (id INTEGER PRIMARY KEY CHECK(id=1), key BLOB NOT NULL);
        CREATE TABLE IF NOT EXISTS trusted (id TEXT PRIMARY KEY);
        CREATE TABLE IF NOT EXISTS routes (id TEXT PRIMARY KEY, route TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS receipts (id INTEGER PRIMARY KEY, peer TEXT, name TEXT, hash TEXT, path TEXT);")?;
        db.execute(
            "INSERT OR IGNORE INTO identity VALUES(1,?1)",
            [rand::random::<[u8; 32]>().as_slice()],
        )?;
        batch::initialize(&db)?;
        device::initialize(&db)?;
        let completed = db.query_row(
            "SELECT path FROM receipts ORDER BY id DESC LIMIT 1",
            [],
            |row| row.get::<_, String>(0),
        );
        if let Ok(path) = completed {
            view.lock().unwrap().completed = Some(PathBuf::from(path));
        }
        let key: [u8; 32] =
            db.query_row("SELECT key FROM identity WHERE id=1", [], |row| row.get(0))?;
        let (ep, port, lookup) = loop {
            let builder = Endpoint::builder(presets::Minimal)
                .secret_key(SecretKey::from_bytes(&key))
                .relay_mode(mode.clone())
                // The first of these that the sender also offers is chosen.
                .alpns(vec![
                    pairing::ALPN.into(),
                    pairing::BATCH_ALPN.into(),
                    ALPN.into(),
                    batch::ALPN.into(),
                ]);
            let ep = match local_port {
                Some(port) => builder.bind_addr(SocketAddr::from(([0, 0, 0, 0], port)))?,
                None => builder.clear_ip_transports(),
            }
            .bind()
            .await?;
            let port = ep
                .bound_sockets()
                .iter()
                .find(|addr| addr.is_ipv4())
                .map_or(0, SocketAddr::port);
            if port == 0 {
                break (ep, port, None);
            }
            match TcpListener::bind(("0.0.0.0", port)).await {
                Ok(lookup) => break (ep, port, Some(lookup)),
                // Address lookup shares the UDP port's number. When the system chose that
                // number it can already be taken on TCP, so ask for another one.
                Err(error)
                    if local_port == Some(0) && error.kind() == std::io::ErrorKind::AddrInUse =>
                {
                    ep.close().await
                }
                Err(error) => return Err(error.into()),
            }
        };
        // Earlier versions kept every single receive here and never removed any. Recorded so it
        // runs until it succeeds once: the folder is the person's to save into afterwards.
        let layout: u32 = db.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if layout == 0
            && batch::remove_shared_store(&root.join("incoming"), &batch::recorded(&db)?)
                .await
                .is_ok()
        {
            db.pragma_update(None, "user_version", 1)?;
        }
        let node = Arc::new(Self {
            ep,
            port,
            name: Mutex::new(own_name()),
            view,
            db: Mutex::new(db),
            receiving: AtomicBool::new(false),
            slot: Semaphore::new(1),
            root,
            meter: watch::channel(false).0,
            consent: Default::default(),
            stop: watch::channel(None).0,
            live: Default::default(),
            batches: Default::default(),
        });
        node.expire_batches()?;
        node.refresh_batches()?;
        if let Some(lookup) = lookup {
            let n = node.clone();
            tokio::spawn(async move {
                while let Ok((mut socket, _)) = lookup.accept().await {
                    if n.receiving.load(Ordering::Acquire) {
                        // Older versions read the 64-byte ID and ignore what follows.
                        let answer = format!("{}{}", n.ep.id(), n.own_name().unwrap_or_default());
                        let _ =
                            timeout(Duration::from_secs(1), socket.write_all(answer.as_bytes()))
                                .await;
                    }
                }
            });
        }
        let n = node.clone();
        tokio::spawn(async move {
            while let Some(incoming) = n.ep.accept().await {
                if !n.receiving.load(Ordering::Acquire) {
                    incoming.refuse();
                    continue;
                }
                let Ok(permit) = n.clone().try_slot() else {
                    incoming.refuse();
                    continue;
                };
                let n = n.clone();
                tokio::spawn(async move {
                    let _permit = permit;
                    let result = async {
                        let conn = timeout(Duration::from_secs(10), incoming).await??;
                        n.track(&conn);
                        let Some(offered) = n.await_offer(&conn).await? else {
                            return Ok(());
                        };
                        if pairing::is_batch(conn.alpn()) {
                            n.receive_batch(conn, offered).await
                        } else {
                            n.receive(conn, offered).await
                        }
                    }
                    .await;
                    // A connection that never offered anything leaves the last result on screen.
                    n.finish(&result);
                });
            }
        });
        Ok(node)
    }
    fn try_slot(self: Arc<Self>) -> Result<Slot> {
        self.slot.try_acquire()?.forget();
        self.stop.send_replace(None);
        Ok(Slot(self))
    }
    fn incoming_transfer(&self, from: &Device, files: &[Offer]) {
        let files = files
            .iter()
            .map(|file| Item {
                name: file.name.clone(),
                size: file.size,
                path: None,
            })
            .collect();
        self.view
            .lock()
            .unwrap()
            .show(Transfer::new(Direction::Receive, from.label(), files));
    }
    #[cfg(target_os = "android")]
    pub fn metering(&self, value: bool) {
        self.meter.send_if_modified(|old| {
            let changed = *old != value;
            *old = value;
            changed
        });
    }
    #[cfg(target_os = "android")]
    pub fn received_name(&self, path: &std::path::Path) -> Option<String> {
        self.db
            .lock()
            .unwrap()
            .query_row(
                "SELECT name FROM receipts WHERE path = ? ORDER BY id DESC LIMIT 1",
                [path.to_str()?],
                |row| row.get(0),
            )
            .ok()
    }
    pub fn allow_meter(&self) {
        self.consent.notify_one();
    }
    async fn network_gate(&self, allowed: &mut bool) -> Result<()> {
        if *allowed {
            return Ok(());
        }
        let mut meter = self.meter.subscribe();
        let mut paused = false;
        while *meter.borrow_and_update() {
            paused = true;
            self.phase(Phase::Paused);
            tokio::select! {_=self.consent.notified()=>{*allowed=true;break},result=meter.changed()=>{result?;}}
        }
        if paused {
            self.phase(Phase::Transferring);
        }
        Ok(())
    }
    async fn receive(&self, conn: Connection, offered: Offered) -> Result<()> {
        let Offered {
            mut reply,
            mut stream,
        } = offered;
        let wire = timeout(Duration::from_secs(10), stream.read_to_end(4096)).await??;
        let offer: Offer = serde_json::from_slice(&wire)?;
        let claimed = serde_json::from_slice::<Hello>(&wire)?.from;
        ensure!(
            offer.name.len() <= 255
                && !offer.name.is_empty()
                && !offer.name.contains(['/', '\\'])
                && !offer.name.chars().any(char::is_control)
                && offer.name != "."
                && offer.name != "..",
            "Invalid filename"
        );
        let peer = conn.remote_id();
        let size = offer.size;
        let hash = offer.hash;
        let (answer, decision) = oneshot::channel();
        self.learn_name(peer, claimed.as_deref())?;
        let from = self.identify(peer, claimed.as_deref());
        self.incoming_transfer(&from, std::slice::from_ref(&offer));
        self.view.lock().unwrap().request = Some(Request {
            offer,
            files: Vec::new(),
            from,
            code: code(&conn)?,
            answer,
            replacement: false,
        });
        let chosen = tokio::select! {r=decision=>r?,_=conn.closed()=>bail!("Sender disconnected")};
        let Some(path) = chosen else {
            self.phase(Phase::Declined);
            reply.write_all(b"declined").await?;
            reply.finish()?;
            conn.closed().await;
            return Ok(());
        };
        #[cfg(target_os = "android")]
        crate::platform::job()?;
        // Before the marker below is refreshed, or an expired store would be revived.
        self.expire_batches()?;
        // Named by content, so sending the same file again finds the verified ranges.
        let cache = self.root.join(batch::SINGLE_CACHE).join(hash.to_string());
        ensure!(
            !batch::linked_store(&cache) && !batch::linked(&self.root.join(batch::SINGLE_CACHE)),
            "AeroFile's private storage is linked elsewhere"
        );
        let incoming = FsStore::load(&cache).await?;
        // Appending writes nothing over a file that is already there.
        std::fs::File::options()
            .append(true)
            .create(true)
            .open(cache.join("last-attempt"))?
            .set_modified(std::time::SystemTime::now())?;
        let result = self
            .download(&conn, &incoming, peer, hash, size, path)
            .await;
        let shutdown = incoming.shutdown().await;
        result?;
        // The receipt is recorded, so nothing reads this copy again. It must not fail a saved
        // transfer: whatever cannot be removed now is left to expiry.
        let _ = shutdown;
        let saved = batch::recorded(&self.db.lock().unwrap());
        if let Ok(saved) = saved {
            let _ = batch::remove_single(&cache, &saved);
        }
        reply.write_all(b"saved").await?;
        reply.finish()?;
        conn.closed().await;
        Ok(())
    }
    async fn download(
        &self,
        conn: &Connection,
        incoming: &FsStore,
        peer: EndpointId,
        hash: Hash,
        size: u64,
        path: PathBuf,
    ) -> Result<()> {
        let mut allowed = false;
        self.phase(Phase::Transferring);
        self.progress(0, 0);
        // Request bounded windows so either end can withhold the next payload on a metered route.
        for offset in (0..size.max(1)).step_by(WINDOW as usize) {
            tokio::select! {
                result = self.network_gate(&mut allowed) => result?,
                _ = conn.closed() => bail!("Sender disconnected"),
                _ = self.stopped() => bail!("Transfer stopped"),
            }
            let end = offset.saturating_add(WINDOW).min(size);
            let request = if size == 0 {
                GetRequest::blob(hash)
            } else {
                GetRequest::blob_ranges(
                    hash,
                    ChunkRanges::from(ChunkNum(offset / 1024)..ChunkNum(end.div_ceil(1024))),
                )
            };
            let local = incoming.remote().local_for_request(request).await?;
            let mut moved = 0;
            if !local.is_complete() {
                tokio::select! {
                    result = incoming.remote().execute_get(conn.clone(), local.missing()) => { result?; }
                    _ = self.stopped() => bail!("Transfer stopped"),
                }
                moved = end - offset;
            }
            self.progress(end, moved);
        }
        let temp = crate::platform::staging_dir(&path, &self.root)?;
        let verified = temp.path().join("verified");
        tokio::select! {
            result = incoming.export(hash, &verified) => { result?; }
            _ = self.stopped() => bail!("Transfer stopped"),
        }
        ensure!(
            verified.metadata()?.len() == size,
            "Offered file size differs from verified size"
        );
        crate::platform::publish(&verified, &path)?;
        self.db.lock().unwrap().execute(
            "INSERT INTO receipts(peer,name,hash,path) VALUES(?,?,?,?)",
            params![
                peer.to_string(),
                path.file_name().unwrap_or_default().to_string_lossy(),
                hash.to_string(),
                path.to_string_lossy()
            ],
        )?;
        self.view.lock().unwrap().completed = Some(path);
        self.saved();
        Ok(())
    }
    #[cfg(test)]
    pub async fn send(
        self: &Arc<Self>,
        addr: EndpointAddr,
        path: PathBuf,
        manual_address: bool,
    ) -> Result<()> {
        self.perform(Job::Send {
            device: short_id(addr.id),
            name: None,
            target: Target::Address(addr),
            paths: vec![path],
            verify: manual_address,
        })
        .await
    }
    async fn execute(&self, job: Job) -> Result<()> {
        match job {
            Job::Send {
                target,
                device,
                name,
                paths,
                verify,
            } => {
                #[cfg(target_os = "android")]
                crate::platform::job()?;
                match paths.as_slice() {
                    [path] => self.send_file(target, name, path, verify).await.map(drop),
                    _ => {
                        self.prepare_batch(target, device, name, paths, verify)
                            .await
                    }
                }
            }
            Job::Resume(id) => self.resume(id).await,
        }
    }
    /// Turns a target into an address, adding any fresh routes discovery has for it.
    async fn locate(&self, target: Target) -> Result<EndpointAddr> {
        let mut addr = match target {
            Target::Address(addr) => addr,
            Target::Route(route) => resolve(&route).await?,
        };
        if let Some(peer) = self
            .view
            .lock()
            .unwrap()
            .nearby
            .values()
            .find(|peer| peer.addr.id == addr.id)
        {
            addr.addrs.extend(peer.addr.addrs.iter().cloned());
        }
        Ok(addr)
    }
    /// `hold` is the protocol to prefer when the recipient can wait for a code comparison.
    async fn connect(
        &self,
        addr: EndpointAddr,
        alpn: &[u8],
        hold: Option<&[u8]>,
    ) -> Result<Connection> {
        let connect = async {
            let (first, rest) = match hold {
                Some(hold) => (hold, vec![alpn.to_vec()]),
                None => (alpn, Vec::new()),
            };
            let options = ConnectOptions::new().with_additional_alpns(rest);
            let connecting = self.ep.connect_with_opts(addr, first, options).await?;
            anyhow::Ok(connecting.await?)
        };
        let conn = timeout(Duration::from_secs(20), connect)
            .await
            .context("Could not reach the recipient")??;
        self.track(&conn);
        Ok(conn)
    }
    async fn confirm_code(&self, conn: &Connection) -> Result<bool> {
        let (confirm, decision) = oneshot::channel();
        self.phase(Phase::Comparing);
        self.view.lock().unwrap().verify_sender = Some(confirm);
        Ok(tokio::select! {
            answer = timeout(Duration::from_secs(180), decision) => answer??,
            _ = conn.closed() => false,
        })
    }
    /// Shows the code and who it is for while the send is running.
    fn show_code(&self, conn: &Connection, addr: EndpointAddr, name: Option<String>) -> Result<()> {
        let code = code(conn)?;
        let name = name.or_else(|| self.nearby_name(addr.id));
        let mut view = self.view.lock().unwrap();
        view.code = code;
        view.trust_target = Some((addr, name));
        Ok(())
    }
    async fn send_file(
        &self,
        target: Target,
        name: Option<String>,
        path: &Path,
        manual_address: bool,
    ) -> Result<u64> {
        let mut allowed = false;
        let mut asked = 0;
        let scratch = tempfile::tempdir_in(&self.root)?;
        let store = FsStore::load(scratch.path()).await?;
        let tag = store.add_path(path).await?;
        let offer = Offer {
            name: path
                .file_name()
                .context("Choose a file")?
                .to_string_lossy()
                .into(),
            size: path.metadata()?.len(),
            hash: tag.hash,
        };
        self.update(|transfer| {
            transfer.total = offer.size;
            transfer.files[0].size = offer.size;
        });
        self.phase(Phase::Connecting);
        let addr = self.locate(target).await?;
        let compare = manual_address && !self.trusted(addr.id);
        let conn = self
            .connect(addr.clone(), ALPN, compare.then_some(pairing::ALPN))
            .await?;
        self.show_code(&conn, addr, name)?;
        let held = pairing::is_held(conn.alpn());
        if held {
            self.compare_first(&conn).await?;
        }
        let (mut stream, mut reply) = conn.open_bi().await?;
        let mut message = serde_json::to_value(&offer)?;
        if let Some(from) = self.own_name() {
            message["from"] = from.into();
        }
        stream.write_all(&serde_json::to_vec(&message)?).await?;
        stream.finish()?;
        if compare && !held {
            self.require_codes(&conn).await?;
        }
        self.phase(Phase::Waiting);
        let mut receipt = Box::pin(reply.read_to_end(64));
        let result: Result<Vec<u8>> = async {
            loop {
                let mut pair = tokio::select! {
                    response=&mut receipt=>break Ok(response?),
                    pair=provider::StreamPair::accept(&conn,EventSender::DEFAULT)=>pair?,
                };
                let BlobRequest::Get(req) = pair.read_request().await? else {
                    bail!("Unexpected file request")
                };
                let (bytes, end) = requested_bytes(&req, &offer)?;
                asked += bytes.min(end);
                tokio::select! {
                    result = self.network_gate(&mut allowed) => result?,
                    _ = conn.closed() => bail!("Recipient disconnected"),
                }
                // The recipient asks only for what it lacks, so earlier bytes are already there.
                self.progress(end.saturating_sub(bytes), 0);
                provider::handle_get(pair, (*store).clone(), req).await?;
                self.progress(end, bytes.min(end));
            }
        }
        .await;
        match result?.as_slice() {
            b"saved" => self.saved(),
            b"declined" => self.phase(Phase::Declined),
            _ => bail!("Recipient did not confirm saving"),
        }
        conn.close(0u32.into(), b"finished");
        store.shutdown().await?;
        // Content bytes the recipient asked for: less than the file when it resumed.
        Ok(asked)
    }
}
/// Returns the size of a requested window and the file offset where it ends.
fn requested_bytes(req: &GetRequest, offer: &Offer) -> Result<(u64, u64)> {
    ensure!(
        req.hash == offer.hash && req.ranges.is_blob(),
        "Unexpected content request"
    );
    let requested = req
        .ranges
        .iter_non_empty_infinite()
        .next()
        .context("Missing content range")?
        .1;
    let limit = ChunkNum(offer.size.div_ceil(1024));
    Ok(if offer.size == 0 {
        (0, 0)
    } else {
        let within_file: ChunkRanges = requested.intersection(&ChunkRanges::from(..limit));
        ensure!(
            requested == &within_file,
            "Requested range exceeds file size"
        );
        let chunks = within_file
            .iter()
            .map(|range| match range {
                range_collections::range_set::RangeSetRange::Range(range) => {
                    range.end.0 - range.start.0
                }
                range_collections::range_set::RangeSetRange::RangeFrom(_) => {
                    unreachable!("Bounded by file size")
                }
            })
            .sum::<u64>();
        ensure!(
            chunks <= WINDOW / 1024,
            "Requested range exceeds transfer window"
        );
        let end = within_file
            .iter()
            .map(|range| match range {
                range_collections::range_set::RangeSetRange::Range(range) => range.end.0,
                range_collections::range_set::RangeSetRange::RangeFrom(_) => {
                    unreachable!("Bounded by file size")
                }
            })
            .max()
            .unwrap_or(0);
        (chunks * 1024, (end * 1024).min(offer.size))
    })
}
struct Slot(Arc<Engine>);
impl Drop for Slot {
    fn drop(&mut self) {
        let mut v = self.0.view.lock().unwrap();
        v.request = None;
        v.pairing = None;
        v.selecting_destination = false;
        v.trust_target = None;
        v.verify_sender = None;
        v.code.clear();
        self.0.slot.add_permits(1);
    }
}

#[cfg(all(test, not(target_os = "android")))]
mod tests {
    use super::*;
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn sends_over_manual_route_and_resumes_metered_receive() -> Result<()> {
        let a = tempfile::tempdir()?;
        let b = tempfile::tempdir()?;
        let sender = Engine::start_configured(
            a.path().join("state"),
            Default::default(),
            RelayMode::Disabled,
            Some(0),
        )
        .await?;
        let receiver = Engine::start_configured(
            b.path().join("state"),
            Default::default(),
            RelayMode::Disabled,
            Some(0),
        )
        .await?;
        receiver.receiving.store(true, Ordering::Release);
        let addr = resolve(&format!("127.0.0.1:{}", receiver.port)).await?;
        assert_eq!(resolve(&invite(&addr)).await?, addr);
        let file = a.path().join("example.bin");
        let bytes = vec![0xa7; 2_200_030];
        std::fs::write(&file, &bytes)?;
        let task = tokio::spawn({
            let s = sender.clone();
            async move { s.send(addr, file, true).await }
        });
        // Codes are compared before the recipient is told what is being sent.
        let confirmation = timeout(Duration::from_secs(5), async {
            loop {
                if let Some(confirm) = sender.view.lock().unwrap().verify_sender.take() {
                    break confirm;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await?;
        let code = sender.view.lock().unwrap().code.clone();
        confirmation.send(true).unwrap();
        let req = timeout(Duration::from_secs(15), async {
            loop {
                if let Some(req) = receiver.view.lock().unwrap().request.take() {
                    break req;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await?;
        assert_eq!(req.code, code);
        let target = b.path().join("received.bin");
        receiver.meter.send_replace(true);
        req.answer.send(Some(target.clone())).unwrap();
        timeout(Duration::from_secs(5), async {
            while receiver
                .view
                .lock()
                .unwrap()
                .transfer
                .as_ref()
                .unwrap()
                .phase
                != Phase::Paused
            {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await?;
        assert!(!target.exists());
        receiver.allow_meter();
        timeout(Duration::from_secs(20), task).await???;
        assert_eq!(std::fs::read(target)?, bytes);
        assert_eq!(
            sender.view.lock().unwrap().transfer.as_ref().unwrap().phase,
            Phase::Saved
        );
        sender.ep.close().await;
        receiver.ep.close().await;
        Ok(())
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "requires the iroh-relay server binary in AEROFILE_TEST_RELAY"]
    async fn forwards_transfer_through_allowlisted_relay() -> Result<()> {
        let binary =
            std::env::var_os("AEROFILE_TEST_RELAY").context("Missing relay server binary")?;
        let dir = tempfile::tempdir()?;
        let sender_dir = dir.path().join("sender");
        let receiver_dir = dir.path().join("receiver");
        let sender_id = seed_identity(&sender_dir)?;
        let receiver_id = seed_identity(&receiver_dir)?;
        let socket = std::net::TcpListener::bind(("127.0.0.1", 0))?;
        let listener = socket.local_addr()?;
        drop(socket);
        let config = dir.path().join("relay.toml");
        std::fs::write(
            &config,
            format!(
                "http_bind_addr = \"{listener}\"\nenable_quic_addr_discovery = false\nenable_metrics = false\naccess.allowlist = [\"{sender_id}\", \"{receiver_id}\"]\n"
            ),
        )?;
        let mut child = tokio::process::Command::new(binary)
            .args(["--dev", "--config-path"])
            .arg(config)
            .kill_on_drop(true)
            .spawn()?;
        let relay = format!("http://{listener}").parse::<iroh::RelayUrl>()?;
        let mode = RelayMode::custom([relay.clone()]);
        let sender =
            Engine::start_configured(sender_dir, Default::default(), mode.clone(), None).await?;
        let receiver =
            Engine::start_configured(receiver_dir, Default::default(), mode.clone(), None).await?;
        let outsider = Endpoint::builder(presets::Minimal)
            .relay_mode(mode)
            .clear_ip_transports()
            .bind()
            .await?;
        timeout(Duration::from_secs(12), async {
            tokio::join!(sender.ep.online(), receiver.ep.online());
        })
        .await?;
        assert!(
            timeout(Duration::from_secs(2), outsider.online())
                .await
                .is_err()
        );
        receiver.receiving.store(true, Ordering::Release);
        let source = dir.path().join("source.txt");
        let target = dir.path().join("target.txt");
        let bytes = b"Verified relay-only transfer";
        std::fs::write(&source, bytes)?;
        let task = tokio::spawn({
            let sender = sender.clone();
            async move {
                sender
                    .send(
                        EndpointAddr::new(receiver_id).with_relay_url(relay),
                        source,
                        false,
                    )
                    .await
            }
        });
        let offer = timeout(Duration::from_secs(15), async {
            loop {
                if let Some(request) = receiver.view.lock().unwrap().request.take() {
                    break request;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await?;
        offer.answer.send(Some(target.clone())).unwrap();
        timeout(Duration::from_secs(20), task).await???;
        assert_eq!(std::fs::read(target)?, bytes);
        tokio::join!(sender.ep.close(), receiver.ep.close(), outsider.close());
        child.kill().await?;
        Ok(())
    }

    fn seed_identity(path: &std::path::Path) -> Result<EndpointId> {
        std::fs::create_dir_all(path)?;
        let database = Database::open(path.join("aerofile.db"))?;
        let key = rand::random::<[u8; 32]>();
        database.execute_batch(
            "CREATE TABLE identity (id INTEGER PRIMARY KEY CHECK(id=1), key BLOB NOT NULL);",
        )?;
        database.execute("INSERT INTO identity VALUES(1, ?)", [key.as_slice()])?;
        Ok(SecretKey::from_bytes(&key).public())
    }
}
