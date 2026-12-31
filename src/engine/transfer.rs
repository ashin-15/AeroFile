//! The one record of the current transfer that both renderers read.

use super::*;
use iroh::endpoint::{ConnectionError, VarInt};
use std::{collections::VecDeque, path::Path, time::Instant};

/// QUIC close code for a user or system stop, so the other side can say who ended it.
/// Older versions ignore the code and report a lost connection.
const STOPPED: u32 = 2;
/// Byte counts move in whole windows, so a shorter span reads as wild speed swings.
const MEASURE: Duration = Duration::from_secs(3);
const HISTORY: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Send,
    Receive,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// No connection was made, so nothing was sent.
    Unreachable,
    /// The connection or the other side gave up part way.
    Lost,
    PeerStopped,
    /// Android ended the transfer job.
    SystemStopped,
    Unverified,
    Other(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    Preparing,
    Connecting,
    /// The sender is comparing pairing codes before anything is offered for saving.
    Comparing,
    /// Waiting for the recipient to accept.
    Waiting,
    /// The recipient is deciding and choosing where to save.
    Choosing,
    Transferring,
    Paused,
    /// Every byte has moved, but no verified save is confirmed yet.
    Confirming,
    Saved,
    Declined,
    Stopped,
    Failed(Failure),
}

impl Phase {
    pub fn ended(&self) -> bool {
        matches!(
            self,
            Self::Saved | Self::Declined | Self::Stopped | Self::Failed(_)
        )
    }
}

#[derive(Clone, Debug)]
pub struct Item {
    pub name: String,
    pub size: u64,
    /// The selected source file. Absent for received files, batches resumed after a restart, and
    /// batch files already confirmed saved, which have left the selection.
    pub path: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub enum Target {
    Address(EndpointAddr),
    /// An invitation or `IP:port`, resolved when the job runs.
    Route(String),
}

/// Work that can be started, and started again after it fails.
#[derive(Clone, Debug)]
pub enum Job {
    Send {
        target: Target,
        device: String,
        /// The name to remember the recipient by, when one is known.
        name: Option<String>,
        paths: Vec<PathBuf>,
        verify: bool,
    },
    Resume(String),
}

/// Speed from bytes that crossed the network. Bytes already held by the recipient are left out.
#[derive(Clone, Debug, Default)]
pub struct Rate {
    moved: u64,
    samples: VecDeque<(Instant, u64)>,
}

impl Rate {
    pub fn add(&mut self, now: Instant, bytes: u64) {
        self.moved += bytes;
        self.samples.push_back((now, self.moved));
        while self.samples.len() > 2 && now.duration_since(self.samples[1].0) >= HISTORY {
            self.samples.pop_front();
        }
    }

    pub fn reset(&mut self) {
        self.samples.clear();
    }

    pub fn remaining(&self, now: Instant, bytes: u64) -> Option<Duration> {
        let (start, before) = *self.samples.front()?;
        let span = now.checked_duration_since(start)?;
        let moved = self.moved - before;
        (span >= MEASURE && moved > 0).then(|| span.mul_f64(bytes as f64 / moved as f64))
    }
}

#[derive(Clone, Debug)]
pub struct Transfer {
    pub direction: Direction,
    pub phase: Phase,
    /// The other device, as the person knows it.
    pub device: String,
    pub files: Vec<Item>,
    pub done: u64,
    pub total: u64,
    /// Files the recipient has confirmed as saved and verified.
    pub saved: usize,
    pub rate: Rate,
    pub retry: Option<Job>,
}

impl Transfer {
    pub(super) fn new(direction: Direction, device: String, files: Vec<Item>) -> Self {
        Self {
            direction,
            phase: match direction {
                Direction::Send => Phase::Preparing,
                Direction::Receive => Phase::Choosing,
            },
            device,
            total: files.iter().map(|file| file.size).sum(),
            files,
            done: 0,
            saved: 0,
            rate: Rate::default(),
            retry: None,
        }
    }

    #[cfg(test)]
    pub fn sample(direction: Direction, device: &str, files: Vec<Item>) -> Self {
        Self::new(direction, device.into(), files)
    }

    pub fn time_left(&self) -> Option<Duration> {
        if self.phase != Phase::Transferring {
            return None;
        }
        self.rate
            .remaining(Instant::now(), self.total.saturating_sub(self.done))
    }
}

/// What the engine remembers about a resumable batch while the app stays open.
#[derive(Clone)]
pub(super) struct Sources {
    pub device: String,
    pub files: Vec<Item>,
}

impl View {
    /// Deletes the private copies among `paths` that nothing can read any more: not selected, not
    /// being sent, and not kept for the "Try again" a stopped or failed send offers.
    pub(super) fn release_unused(&self, paths: &[PathBuf]) {
        let retry = match &self.transfer {
            Some(Transfer {
                phase: Phase::Stopped | Phase::Failed(_),
                retry: Some(Job::Send { paths, .. }),
                ..
            }) => paths.as_slice(),
            _ => &[],
        };
        for path in paths {
            if !self.files.iter().any(|file| file.path == *path)
                && !self.sending.contains(path)
                && !retry.contains(path)
            {
                crate::platform::release_source(path);
            }
        }
    }

    /// Replaces the transfer on screen.
    pub(super) fn show(&mut self, transfer: Transfer) {
        let previous = self.transfer.replace(transfer);
        if let Some(Transfer {
            retry: Some(Job::Send { paths, .. }),
            ..
        }) = previous
        {
            self.release_unused(&paths);
        }
    }
}

/// Files added while sending stay selected, as does one whose size has since changed.
fn deselect(files: &mut Vec<SelectedFile>, sent: &[Item]) {
    files.retain(|selected| {
        !sent
            .iter()
            .any(|item| item.path.as_ref() == Some(&selected.path) && item.size == selected.size)
    });
}

pub(super) fn short_id(id: EndpointId) -> String {
    format!("Device {}", &id.to_string()[..12])
}

fn is_stop(reason: &ConnectionError) -> bool {
    matches!(reason, ConnectionError::ApplicationClosed(close)
        if close.error_code == VarInt::from_u32(STOPPED))
}

pub(super) fn stopped_by_peer(conn: &Connection) -> bool {
    conn.close_reason().is_some_and(|reason| is_stop(&reason))
}

impl Engine {
    pub(super) fn update(&self, change: impl FnOnce(&mut Transfer)) {
        if let Some(transfer) = &mut self.view.lock().unwrap().transfer
            && !transfer.phase.ended()
        {
            change(transfer);
        }
    }

    pub(super) fn phase(&self, phase: Phase) {
        self.update(|transfer| {
            if phase != Phase::Transferring {
                transfer.rate.reset();
            }
            transfer.phase = phase;
        });
    }

    /// Records progress up to `done`, of which `moved` bytes just crossed the network.
    pub(super) fn progress(&self, done: u64, moved: u64) {
        self.update(|transfer| {
            transfer.done = done.min(transfer.total);
            transfer.rate.add(Instant::now(), moved);
            transfer.phase = if transfer.done == transfer.total {
                Phase::Confirming
            } else {
                Phase::Transferring
            };
        });
    }

    /// The only way a transfer succeeds. Call it after a verified save is recorded or confirmed.
    pub(super) fn saved(&self) {
        let mut view = self.view.lock().unwrap();
        let View {
            transfer,
            files,
            selection_notice,
            ..
        } = &mut *view;
        let Some(transfer) = transfer else { return };
        transfer.phase = Phase::Saved;
        transfer.done = transfer.total;
        transfer.saved = transfer.files.len();
        transfer.retry = None;
        if transfer.direction == Direction::Send {
            deselect(files, &transfer.files);
            selection_notice.clear();
        }
    }

    /// A batch file the recipient confirmed saved. It leaves the selection now, because the batch
    /// may still end early.
    pub(super) fn confirmed(&self, batch: &str, index: usize) {
        {
            let mut view = self.view.lock().unwrap();
            let View {
                transfer, files, ..
            } = &mut *view;
            if let Some(item) = transfer.as_mut().and_then(|t| t.files.get_mut(index)) {
                deselect(files, std::slice::from_ref(item));
                item.path = None;
            }
        }
        // A resume must not remove this file again if it has been selected anew by then.
        if let Some(item) = self
            .batches
            .lock()
            .unwrap()
            .get_mut(batch)
            .and_then(|sources| sources.files.get_mut(index))
        {
            item.path = None;
        }
    }

    pub(super) fn finish(&self, result: &Result<()>) {
        let live = self.live.lock().unwrap().take();
        let stopped = *self.stop.borrow();
        let close = live.as_ref().and_then(Connection::close_reason);
        self.update(|transfer| {
            transfer.phase = match (stopped, result) {
                (Some(Stop::User), _) => Phase::Stopped,
                (Some(Stop::System), _) => Phase::Failed(Failure::SystemStopped),
                _ => match close {
                    Some(reason) if is_stop(&reason) => Phase::Failed(Failure::PeerStopped),
                    _ => match (&transfer.phase, result) {
                        (Phase::Connecting, Err(_)) => Phase::Failed(Failure::Unreachable),
                        (Phase::Comparing, Err(_)) => Phase::Failed(Failure::Unverified),
                        (Phase::Preparing, Err(error)) => {
                            Phase::Failed(Failure::Other(format!("{error:#}")))
                        }
                        (_, Err(error)) if close.is_none() => {
                            Phase::Failed(Failure::Other(format!("{error:#}")))
                        }
                        _ => Phase::Failed(Failure::Lost),
                    },
                },
            };
        });
    }

    /// Stops the current transfer in whatever phase it is in. A prepared batch stays resumable.
    pub fn stop(&self) {
        self.halt(Stop::User);
    }

    #[cfg(target_os = "android")]
    pub fn interrupt_job(&self) {
        self.halt(Stop::System);
    }

    fn halt(&self, why: Stop) {
        let active = self
            .view
            .lock()
            .unwrap()
            .transfer
            .as_ref()
            .is_some_and(|transfer| !transfer.phase.ended());
        if !active || self.slot.available_permits() > 0 {
            return;
        }
        // Close before waking the transfer: once woken it drops streams and connection handles,
        // which would reach the other side first and read as a lost connection. The lock is held
        // until the reason is set, so `finish` cannot report this close as a failure.
        let live = self.live.lock().unwrap();
        if let Some(connection) = live.as_ref() {
            connection.close(STOPPED.into(), b"stopped");
        }
        self.stop.send_replace(Some(why));
    }

    /// Makes `connection` the one a stop closes, closing it at once if the stop already happened.
    pub(super) fn track(&self, connection: &Connection) {
        let mut live = self.live.lock().unwrap();
        if self.stop.borrow().is_some() {
            connection.close(STOPPED.into(), b"stopped");
        }
        *live = Some(connection.clone());
    }

    pub(super) async fn stopped(&self) {
        let _ = self.stop.subscribe().wait_for(Option::is_some).await;
    }

    /// Takes the transfer slot and shows the job at once, before any of it runs.
    pub(super) fn claim(self: &Arc<Self>, job: &Job) -> Result<Slot> {
        let slot = self
            .clone()
            .try_slot()
            .context("Another transfer is active")?;
        let transfer = match job {
            Job::Send { device, paths, .. } => {
                let selected = self.view.lock().unwrap().files.clone();
                let files = paths
                    .iter()
                    .map(|path| Item {
                        name: file_name(path),
                        size: selected
                            .iter()
                            .find(|file| file.path == *path)
                            .map(|file| file.size)
                            .or_else(|| path.metadata().ok().map(|data| data.len()))
                            .unwrap_or(0),
                        path: Some(path.clone()),
                    })
                    .collect();
                let mut transfer = Transfer::new(Direction::Send, device.clone(), files);
                transfer.retry = Some(job.clone());
                transfer
            }
            Job::Resume(id) => {
                let sources = self.batch_sources(id);
                let mut transfer = Transfer::new(Direction::Send, sources.device, sources.files);
                transfer.phase = Phase::Connecting;
                transfer.retry = Some(job.clone());
                transfer
            }
        };
        let sources = self.job_sources(job);
        let mut view = self.view.lock().unwrap();
        // Set first: a retried file may no longer be listed, and must survive this replacement.
        view.sending = sources;
        view.show(transfer);
        drop(view);
        Ok(slot)
    }

    /// The selected files a job reads.
    fn job_sources(&self, job: &Job) -> Vec<PathBuf> {
        match job {
            Job::Send { paths, .. } => paths.clone(),
            Job::Resume(id) => self
                .batch_sources(id)
                .files
                .into_iter()
                .filter_map(|file| file.path)
                .collect(),
        }
    }

    pub(super) async fn run(&self, slot: Slot, job: Job) -> Result<()> {
        // Taken before the job runs: each confirmed batch file forgets its path.
        let sources = self.view.lock().unwrap().sending.clone();
        let result = tokio::select! {
            biased;
            _ = self.stopped() => Err(anyhow::anyhow!("Transfer stopped")),
            result = self.execute(job) => result,
        };
        self.finish(&result);
        {
            // The job's stores are closed by now, so a saved file's copy has no reader left.
            let mut view = self.view.lock().unwrap();
            view.sending.clear();
            view.release_unused(&sources);
        }
        drop(slot);
        result
    }

    /// Starts a job in the background. Its outcome is reported through `View::transfer`.
    pub fn spawn(self: &Arc<Self>, rt: &tokio::runtime::Handle, job: Job) {
        let Ok(slot) = self.claim(&job) else { return };
        let node = self.clone();
        rt.spawn(async move {
            let _ = node.run(slot, job).await;
        });
    }

    #[cfg(test)]
    pub(super) async fn perform(self: &Arc<Self>, job: Job) -> Result<()> {
        let slot = self.claim(&job)?;
        self.run(slot, job).await
    }
}

pub(super) fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

#[cfg(all(test, not(target_os = "android")))]
pub(super) mod tests {
    use super::*;

    pub(in crate::engine) struct Pair {
        pub dir: tempfile::TempDir,
        pub sender: Arc<Engine>,
        pub receiver: Arc<Engine>,
    }

    impl Pair {
        pub async fn new() -> Result<Self> {
            let dir = tempfile::tempdir()?;
            let start = |name: &str| {
                Engine::start_configured(
                    dir.path().join(name),
                    Default::default(),
                    RelayMode::Disabled,
                    Some(0),
                )
            };
            let sender = start("sender").await?;
            let receiver = start("receiver").await?;
            receiver.receiving.store(true, Ordering::Release);
            Ok(Self {
                dir,
                sender,
                receiver,
            })
        }

        pub fn address(&self) -> Result<EndpointAddr> {
            Ok(EndpointAddr::new(self.receiver.ep.id())
                .with_ip_addr(format!("127.0.0.1:{}", self.receiver.port).parse()?))
        }

        /// Writes a file spanning several transfer windows and selects it on the sender.
        pub fn select(&self, name: &str) -> PathBuf {
            let path = self.dir.path().join(name);
            std::fs::write(&path, name.repeat(600_000)).unwrap();
            let path = path.canonicalize().unwrap();
            self.sender.add_files(vec![path.clone()], 0);
            path
        }

        fn selected(&self) -> Vec<PathBuf> {
            let view = self.sender.view.lock().unwrap();
            view.files.iter().map(|file| file.path.clone()).collect()
        }

        fn folder(&self, name: &str) -> PathBuf {
            let path = self.dir.path().join(name);
            std::fs::create_dir(&path).unwrap();
            path
        }

        pub fn send(&self, paths: &[PathBuf], verify: bool) -> Result<()> {
            let job = Job::Send {
                target: Target::Address(self.address()?),
                device: "Studio".into(),
                name: None,
                paths: paths.to_vec(),
                verify,
            };
            self.sender.spawn(&tokio::runtime::Handle::current(), job);
            Ok(())
        }

        /// Both engines have released the last transfer.
        pub async fn idle(&self) {
            timeout(Duration::from_secs(10), async {
                while self.sender.slot.available_permits() == 0
                    || self.receiver.slot.available_permits() == 0
                {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("transfer did not end");
        }

        pub async fn request(&self) -> Request {
            timeout(Duration::from_secs(10), async {
                loop {
                    if let Some(request) = self.receiver.view.lock().unwrap().request.take() {
                        return request;
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("no request arrived")
        }
    }

    fn phase(node: &Engine) -> Option<Phase> {
        node.view
            .lock()
            .unwrap()
            .transfer
            .as_ref()
            .map(|transfer| transfer.phase.clone())
    }

    fn retry_job(node: &Engine) -> Job {
        let view = node.view.lock().unwrap();
        view.transfer.as_ref().unwrap().retry.clone().unwrap()
    }

    pub(in crate::engine) async fn reaches(node: &Engine, wanted: Phase) {
        let reached = timeout(Duration::from_secs(15), async {
            while phase(node) != Some(wanted.clone()) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await;
        assert!(reached.is_ok(), "wanted {wanted:?}, got {:?}", phase(node));
    }

    async fn pairing(node: &Engine) {
        timeout(Duration::from_secs(10), async {
            while node.view.lock().unwrap().pairing.is_none() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("no pairing arrived");
    }

    // AeroFile plan, piece 1: stop while preparing and connecting.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn stop_before_a_connection_exists_sends_nothing() -> Result<()> {
        let pair = Pair::new().await?;
        let file = pair.select("one");
        let second = pair.select("two");

        for paths in [vec![file.clone()], vec![file.clone(), second.clone()]] {
            let job = Job::Send {
                target: Target::Address(pair.address()?),
                device: "Studio".into(),
                name: None,
                paths,
                verify: false,
            };
            let slot = pair.sender.claim(&job)?;
            assert_eq!(phase(&pair.sender), Some(Phase::Preparing));
            pair.sender.stop();
            let ended = timeout(Duration::from_secs(10), pair.sender.run(slot, job)).await;
            assert!(ended.expect("stop did not end the job").is_err());
            assert_eq!(phase(&pair.sender), Some(Phase::Stopped));
        }

        // Nothing answers on this address, so the connection stays pending until stopped.
        let silent = std::net::UdpSocket::bind("127.0.0.1:0")?;
        pair.sender.spawn(
            &tokio::runtime::Handle::current(),
            Job::Send {
                target: Target::Address(
                    EndpointAddr::new(SecretKey::from_bytes(&[7; 32]).public())
                        .with_ip_addr(silent.local_addr()?),
                ),
                device: "Studio".into(),
                name: None,
                paths: vec![file.clone()],
                verify: false,
            },
        );
        reaches(&pair.sender, Phase::Connecting).await;
        pair.sender.stop();
        reaches(&pair.sender, Phase::Stopped).await;
        pair.idle().await;
        assert_eq!(pair.selected(), [file, second]);
        assert_eq!(phase(&pair.receiver), None);
        Ok(())
    }

    // AeroFile plan, piece 1: stop while comparing codes or waiting, from either side.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn stop_before_acceptance_from_either_side() -> Result<()> {
        let pair = Pair::new().await?;
        let file = pair.select("one");
        for (verify, held, stopper_is_sender) in [
            (true, Phase::Comparing, true),
            (false, Phase::Waiting, true),
            (false, Phase::Waiting, false),
        ] {
            pair.send(std::slice::from_ref(&file), verify)?;
            // While codes are compared the recipient has been told of no file to hold.
            let request = if verify {
                pairing(&pair.receiver).await;
                None
            } else {
                Some(pair.request().await)
            };
            reaches(&pair.sender, held).await;
            let (stopper, other) = if stopper_is_sender {
                (&pair.sender, &pair.receiver)
            } else {
                (&pair.receiver, &pair.sender)
            };
            stopper.stop();
            reaches(stopper, Phase::Stopped).await;
            reaches(other, Phase::Failed(Failure::PeerStopped)).await;
            pair.idle().await;
            drop(request);
            assert_eq!(pair.selected(), std::slice::from_ref(&file));
        }
        Ok(())
    }

    // AeroFile plan, piece 1: clear only the files that were sent, only after a verified save,
    // including those a batch confirmed before it ended early.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_batch_that_ends_early_keeps_only_unsaved_files_selected() -> Result<()> {
        let pair = Pair::new().await?;
        let paths = vec![pair.select("one"), pair.select("two")];
        let destination = pair.folder("received");
        pair.send(&paths, false)?;
        let request = pair.request().await;
        let id: String = pair.sender.db.lock().unwrap().query_row(
            "SELECT id FROM batch_outgoing",
            [],
            |row| row.get(0),
        )?;
        // A file where the second item's staging folder belongs stops the batch after the first.
        let peer = pair.sender.ep.id().to_string();
        let blocked = destination.join(format!(".aerofile-{}-{id}-1.part", &peer[..12]));
        std::fs::write(blocked, b"in the way")?;
        request.answer.send(Some(destination)).unwrap();
        pair.idle().await;
        let transfer = pair.sender.view.lock().unwrap().transfer.clone().unwrap();
        assert!(
            matches!(transfer.phase, Phase::Failed(_)),
            "{:?}",
            transfer.phase
        );
        assert_eq!(transfer.saved, 1);
        assert_eq!(pair.selected(), [paths[1].clone()]);
        assert_eq!(
            crate::wording::detail(&transfer).unwrap(),
            "Recipient saved 1/2 files. Check the recipient and resume from Transfers. The other file is still selected."
        );
        Ok(())
    }

    // AeroFile plan, piece 1: stop mid-transfer on both sides, a stopped batch stays resumable,
    // and a later share holds only new files.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_stopped_transfer_resumes_and_then_leaves_only_new_files() -> Result<()> {
        for batch in [false, true] {
            for receiver_stops in [false, true] {
                let pair = Pair::new().await?;
                let mut paths = vec![pair.select("one")];
                if batch {
                    paths.push(pair.select("two"));
                }
                let destination = pair.folder("received");
                let target = if batch {
                    destination.clone()
                } else {
                    destination.join("one")
                };
                let (stopper, other) = if receiver_stops {
                    (&pair.receiver, &pair.sender)
                } else {
                    (&pair.sender, &pair.receiver)
                };
                // A metered connection holds the chosen side in the middle of the transfer.
                stopper.meter.send_replace(true);
                pair.send(&paths, false)?;
                pair.request()
                    .await
                    .answer
                    .send(Some(target.clone()))
                    .unwrap();
                reaches(stopper, Phase::Paused).await;
                stopper.stop();
                reaches(stopper, Phase::Stopped).await;
                reaches(other, Phase::Failed(Failure::PeerStopped)).await;
                pair.idle().await;
                assert_eq!(pair.selected(), paths);
                let retry = retry_job(&pair.sender);
                assert_eq!(matches!(retry, Job::Resume(_)), batch);
                assert_eq!(
                    pair.sender.view.lock().unwrap().resumable.len(),
                    usize::from(batch)
                );

                stopper.meter.send_replace(false);
                let later = pair.select("later");
                pair.sender.spawn(&tokio::runtime::Handle::current(), retry);
                if !batch {
                    pair.request().await.answer.send(Some(target)).unwrap();
                }
                reaches(&pair.sender, Phase::Saved).await;
                reaches(&pair.receiver, Phase::Saved).await;
                pair.idle().await;
                assert_eq!(pair.selected(), [later]);
                for path in &paths {
                    let saved = destination.join(path.file_name().unwrap());
                    assert_eq!(std::fs::read(saved)?, std::fs::read(path)?);
                }
                assert!(pair.sender.view.lock().unwrap().resumable.is_empty());
            }
        }
        Ok(())
    }

    // AeroFile plan, piece 1: retry an unreachable device.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_unreachable_device_can_be_tried_again() -> Result<()> {
        for count in [1, 2] {
            let pair = Pair::new().await?;
            let paths: Vec<_> = ["one", "two"][..count]
                .iter()
                .map(|name| pair.select(name))
                .collect();
            pair.receiver.receiving.store(false, Ordering::Release);
            pair.send(&paths, false)?;
            reaches(&pair.sender, Phase::Failed(Failure::Unreachable)).await;
            pair.idle().await;
            assert_eq!(pair.selected(), paths);
            let retry = retry_job(&pair.sender);

            pair.receiver.receiving.store(true, Ordering::Release);
            pair.sender.spawn(&tokio::runtime::Handle::current(), retry);
            let destination = pair.folder("received");
            let target = if count == 1 {
                destination.join("one")
            } else {
                destination
            };
            pair.request().await.answer.send(Some(target)).unwrap();
            reaches(&pair.sender, Phase::Saved).await;
            assert!(pair.selected().is_empty());
        }
        Ok(())
    }

    // AeroFile plan, piece 1: a declined send keeps its files, and a later incoming receipt
    // does not claim them.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_declined_send_keeps_its_files() -> Result<()> {
        for count in [1, 2] {
            let pair = Pair::new().await?;
            let paths: Vec<_> = ["one", "two"][..count]
                .iter()
                .map(|name| pair.select(name))
                .collect();
            pair.send(&paths, false)?;
            pair.request().await.answer.send(None).unwrap();
            reaches(&pair.sender, Phase::Declined).await;
            reaches(&pair.receiver, Phase::Declined).await;
            pair.idle().await;
            assert_eq!(pair.selected(), paths);
            assert!(pair.sender.view.lock().unwrap().resumable.is_empty());

            pair.sender.receiving.store(true, Ordering::Release);
            let address = EndpointAddr::new(pair.sender.ep.id())
                .with_ip_addr(format!("127.0.0.1:{}", pair.sender.port).parse()?);
            let back = pair.dir.path().join("reply");
            std::fs::write(&back, b"reply")?;
            let reply = tokio::spawn({
                let node = pair.receiver.clone();
                async move { node.send(address, back, false).await }
            });
            let request = timeout(Duration::from_secs(10), async {
                loop {
                    if let Some(request) = pair.sender.view.lock().unwrap().request.take() {
                        return request;
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await?;
            let saved = pair.dir.path().join("reply-received");
            request.answer.send(Some(saved)).unwrap();
            timeout(Duration::from_secs(10), reply).await???;
            reaches(&pair.sender, Phase::Saved).await;
            assert_eq!(pair.selected(), paths);
        }
        Ok(())
    }

    // AeroFile plan, piece 1: show time left only from measured speed.
    #[test]
    fn time_left_needs_a_few_seconds_of_moving_bytes() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut rate = Rate::default();
        assert_eq!(rate.remaining(start, 100), None);
        rate.add(start, 0);
        rate.add(at(1), 10);
        assert_eq!(rate.remaining(at(2), 100), None);
        rate.add(at(4), 30);
        assert_eq!(rate.remaining(at(4), 100), Some(Duration::from_secs(10)));
        rate.reset();
        rate.add(at(20), 0);
        // Resumed data moved nothing, so there is no speed to report.
        assert_eq!(rate.remaining(at(30), 100), None);
    }
}
