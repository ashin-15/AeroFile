use anyhow::{Context, Result, bail, ensure};
use bao_tree::{ChunkNum, ChunkRanges};
use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMode, SecretKey,
    endpoint::{Connection, presets},
};
use iroh_blobs::{Hash, store::fs::FsStore};
use iroh_blobs::{
    protocol::{GetRequest, Request as BlobRequest},
    provider::{self, events::EventSender},
};

use rusqlite::{Connection as Database, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    net::SocketAddr,
    path::PathBuf,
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
pub use batch::SelectedFile;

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
    pub peer: EndpointId,
    pub code: String,
    pub answer: oneshot::Sender<Option<PathBuf>>,
}
#[derive(Default)]
pub struct View {
    pub nearby: BTreeMap<String, Peer>,
    pub notice: String,
    pub advertisement: String,
    pub request: Option<Request>,
    pub progress: Option<(u64, u64)>,
    pub code: String,
    pub files: Vec<SelectedFile>,
    pub selection_notice: String,
    pub resumable: Vec<(String, String)>,
    #[cfg(target_os = "android")]
    pub pasted: Option<String>,
    #[cfg(target_os = "android")]
    pub android_error: Option<String>,
    pub completed: Option<PathBuf>,
    pub paused: bool,
    pub selecting_destination: bool,
    pub trust_target: Option<EndpointAddr>,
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
    root: PathBuf,
    incoming: FsStore,
    meter: watch::Sender<bool>,
    consent: tokio::sync::Notify,
    stop_job: tokio::sync::Notify,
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
pub async fn resolve(input: &str) -> Result<EndpointAddr> {
    if let Ok(ip) = input.trim().parse::<SocketAddr>() {
        let mut stream = timeout(Duration::from_secs(6), TcpStream::connect(ip)).await??;
        let mut id = [0; 64];
        timeout(Duration::from_secs(4), stream.read_exact(&mut id)).await??;
        return Ok(EndpointAddr::new(std::str::from_utf8(&id)?.parse()?).with_ip_addr(ip));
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
    for (k, v) in pairs {
        match k.as_ref() {
            "at" => addr = addr.with_ip_addr(v.parse()?),
            "via" => addr = addr.with_relay_url(v.parse()?),
            _ => {}
        }
    }
    ensure!(!addr.is_empty(), "Invitation has no route");
    Ok(addr)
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
        let builder = Endpoint::builder(presets::Minimal)
            .secret_key(SecretKey::from_bytes(&key))
            .relay_mode(mode)
            .alpns(vec![ALPN.into(), batch::ALPN.into()]);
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
        let lookup = if port != 0 {
            Some(TcpListener::bind(("0.0.0.0", port)).await?)
        } else {
            None
        };
        let incoming = FsStore::load(root.join("incoming")).await?;
        let node = Arc::new(Self {
            ep,
            port,
            view,
            db: Mutex::new(db),
            receiving: AtomicBool::new(false),
            slot: Semaphore::new(1),
            root,
            incoming,
            meter: watch::channel(false).0,
            consent: Default::default(),
            stop_job: Default::default(),
        });
        node.expire_batches()?;
        node.refresh_batches()?;
        if let Some(lookup) = lookup {
            let n = node.clone();
            tokio::spawn(async move {
                while let Ok((mut socket, _)) = lookup.accept().await {
                    if n.receiving.load(Ordering::Acquire) {
                        let _ = timeout(
                            Duration::from_secs(1),
                            socket.write_all(n.ep.id().to_string().as_bytes()),
                        )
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
                    if let Err(e) = async {
                        let conn = timeout(Duration::from_secs(10), incoming).await??;
                        if conn.alpn() == batch::ALPN {
                            n.receive_batch(conn).await
                        } else {
                            n.receive(conn).await
                        }
                    }
                    .await
                    {
                        n.note(format!("{e:#}"));
                    }
                });
            }
        });
        Ok(node)
    }
    fn try_slot(self: Arc<Self>) -> Result<Slot> {
        self.slot.try_acquire()?.forget();
        Ok(Slot(self))
    }
    pub fn note(&self, text: impl Into<String>) {
        self.view.lock().unwrap().notice = text.into();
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
    pub fn trusted(&self, id: EndpointId) -> bool {
        self.db
            .lock()
            .unwrap()
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM trusted WHERE id=?)",
                [id.to_string()],
                |r| r.get(0),
            )
            .unwrap_or(false)
    }
    pub fn remember(&self, id: EndpointId) -> Result<()> {
        self.db
            .lock()
            .unwrap()
            .execute("INSERT OR IGNORE INTO trusted VALUES(?)", [id.to_string()])?;
        Ok(())
    }
    pub fn remember_route(&self, addr: &EndpointAddr) -> Result<()> {
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        tx.execute(
            "INSERT OR IGNORE INTO trusted VALUES(?)",
            [addr.id.to_string()],
        )?;
        tx.execute(
            "INSERT OR REPLACE INTO routes VALUES(?,?)",
            params![addr.id.to_string(), invite(addr)],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn remembered_routes(&self) -> Result<Vec<(String, String)>> {
        let db = self.db.lock().unwrap();
        let mut statement = db.prepare("SELECT id, route FROM routes ORDER BY id")?;
        Ok(statement
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    }
    #[cfg(target_os = "android")]
    pub fn interrupt_job(&self) {
        self.stop_job.notify_waiters();
    }
    async fn network_gate(&self, allowed: &mut bool) -> Result<()> {
        if *allowed {
            return Ok(());
        }
        let mut meter = self.meter.subscribe();
        while *meter.borrow_and_update() {
            {
                let mut view = self.view.lock().unwrap();
                view.paused = true;
                view.notice = "Paused on metered data".into();
            }
            tokio::select! {_=self.consent.notified()=>{*allowed=true;break},result=meter.changed()=>{result?;}}
        }
        let mut view = self.view.lock().unwrap();
        if view.paused {
            view.paused = false;
            view.notice = "Transferring".into();
        }
        Ok(())
    }
    async fn receive(&self, conn: Connection) -> Result<()> {
        let (mut reply, mut stream) = timeout(Duration::from_secs(10), conn.accept_bi()).await??;
        let offer: Offer = serde_json::from_slice(
            &timeout(Duration::from_secs(10), stream.read_to_end(4096)).await??,
        )?;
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
        self.view.lock().unwrap().request = Some(Request {
            offer,
            files: Vec::new(),
            peer,
            code: code(&conn)?,
            answer,
        });
        let chosen = tokio::select! {r=decision=>r?,_=conn.closed()=>bail!("Sender disconnected")};
        let Some(path) = chosen else {
            reply.write_all(b"declined").await?;
            reply.finish()?;
            conn.closed().await;
            return Ok(());
        };
        let stop = self.stop_job.notified();
        #[cfg(target_os = "android")]
        crate::platform::job()?;
        tokio::select! {
            result = self.download(&conn, peer, hash, size, path, &mut reply) => result,
            _ = stop => bail!("Android stopped the transfer. Send the same file again to resume."),
        }
    }
    async fn download(
        &self,
        conn: &Connection,
        peer: EndpointId,
        hash: Hash,
        size: u64,
        path: PathBuf,
        reply: &mut iroh::endpoint::SendStream,
    ) -> Result<()> {
        let mut allowed = false;
        self.note("Receiving");
        // Request bounded windows so either end can withhold the next payload on a metered route.
        for offset in (0..size.max(1)).step_by(WINDOW as usize) {
            self.view.lock().unwrap().progress = Some((offset, size));
            tokio::select! {
                result = self.network_gate(&mut allowed) => result?,
                _ = conn.closed() => bail!("Sender disconnected. Ask them to send the same file to resume."),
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
            let local = self.incoming.remote().local_for_request(request).await?;
            if !local.is_complete() {
                self.incoming
                    .remote()
                    .execute_get(conn.clone(), local.missing())
                    .await?;
            }
        }
        self.view.lock().unwrap().progress = Some((size, size));
        let temp = crate::platform::staging_dir(&path, &self.root)?;
        let verified = temp.path().join("verified");
        self.incoming.export(hash, &verified).await?;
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
        self.note("Received and verified");
        reply.write_all(b"saved").await?;
        reply.finish()?;
        conn.closed().await;
        Ok(())
    }
    pub async fn send(
        self: &Arc<Self>,
        addr: EndpointAddr,
        path: PathBuf,
        manual_address: bool,
    ) -> Result<()> {
        let _slot = self
            .clone()
            .try_slot()
            .context("Another transfer is active")?;
        let stop = self.stop_job.notified();
        #[cfg(target_os = "android")]
        crate::platform::job()?;
        tokio::select! {
            result = self.send_file(addr, path, manual_address) => result,
            _ = stop => bail!("Android stopped the transfer. Send the same file again to resume."),
        }
    }
    async fn send_file(
        &self,
        addr: EndpointAddr,
        path: PathBuf,
        manual_address: bool,
    ) -> Result<()> {
        let mut allowed = false;
        self.note("Preparing file");
        let scratch = tempfile::tempdir_in(&self.root)?;
        let store = FsStore::load(scratch.path()).await?;
        let tag = store.add_path(&path).await?;
        let offer = Offer {
            name: path
                .file_name()
                .context("Choose a file")?
                .to_string_lossy()
                .into(),
            size: path.metadata()?.len(),
            hash: tag.hash,
        };
        self.note("Connecting to recipient");
        let conn = timeout(Duration::from_secs(20), self.ep.connect(addr.clone(), ALPN))
            .await
            .context("Could not reach the recipient. Check receiving mode or try their current invitation.")??;
        {
            let mut view = self.view.lock().unwrap();
            view.code = code(&conn)?;
            view.trust_target = Some(addr);
        }
        let (mut stream, mut reply) = conn.open_bi().await?;
        stream.write_all(&serde_json::to_vec(&offer)?).await?;
        stream.finish()?;
        if manual_address && !self.trusted(conn.remote_id()) {
            let (confirm, decision) = oneshot::channel();
            self.view.lock().unwrap().verify_sender = Some(confirm);
            let confirmed = tokio::select! {
                answer = timeout(Duration::from_secs(180), decision) => answer??,
                _ = conn.closed() => false,
            };
            if !confirmed {
                conn.close(1u32.into(), b"unverified");
                bail!("Pairing was cancelled");
            }
        }
        self.note("Waiting for recipient to accept and save");
        let mut receipt = Box::pin(reply.read_to_end(64));
        let result: Result<Vec<u8>> = async {
            let mut bytes_sent = 0;
            loop {
                let mut pair = tokio::select! {
                    response=&mut receipt=>break Ok(response?),
                    pair=provider::StreamPair::accept(&conn,EventSender::DEFAULT)=>pair?,
                };
                let BlobRequest::Get(req) = pair.read_request().await? else {
                    bail!("Unexpected file request")
                };
                let bytes = requested_bytes(&req, &offer)?;
                self.view.lock().unwrap().progress = Some((bytes_sent, offer.size));
                tokio::select! {
                    result = self.network_gate(&mut allowed) => result?,
                    _ = conn.closed() => bail!("Recipient disconnected"),
                }
                self.note("Sending");
                provider::handle_get(pair, (*store).clone(), req).await?;
                bytes_sent = (bytes_sent + bytes).min(offer.size);
            }
        }
        .await;
        conn.close(0u32.into(), b"finished");
        store.shutdown().await?;
        match result?.as_slice() {
            b"saved" => self.note("Recipient saved and verified the file"),
            b"declined" => self.note("Recipient declined"),
            _ => bail!("Recipient did not confirm saving"),
        }
        Ok(())
    }
}
fn requested_bytes(req: &GetRequest, offer: &Offer) -> Result<u64> {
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
        0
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
        chunks * 1024
    })
}
struct Slot(Arc<Engine>);
impl Drop for Slot {
    fn drop(&mut self) {
        let mut v = self.0.view.lock().unwrap();
        v.request = None;
        v.selecting_destination = false;
        v.trust_target = None;
        v.verify_sender = None;
        v.progress = None;
        v.paused = false;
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
        let req = timeout(Duration::from_secs(15), async {
            loop {
                if let Some(req) = receiver.view.lock().unwrap().request.take() {
                    break req;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await?;
        assert_eq!(req.code, sender.view.lock().unwrap().code);
        let confirmation = timeout(Duration::from_secs(5), async {
            loop {
                if let Some(confirm) = sender.view.lock().unwrap().verify_sender.take() {
                    break confirm;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await?;
        confirmation.send(true).unwrap();
        let target = b.path().join("received.bin");
        receiver.meter.send_replace(true);
        req.answer.send(Some(target.clone())).unwrap();
        timeout(Duration::from_secs(5), async {
            while !receiver.view.lock().unwrap().paused {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await?;
        assert!(!target.exists());
        receiver.allow_meter();
        timeout(Duration::from_secs(20), task).await???;
        assert_eq!(std::fs::read(target)?, bytes);
        assert!(sender.view.lock().unwrap().notice.contains("verified"));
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
