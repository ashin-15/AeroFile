//! Comparing codes before the recipient learns what is being sent.
//!
//! A sender that is about to compare codes also offers a second protocol name. A recipient that
//! accepts it shows the code first and gets the file list only after the sender confirms. Older
//! recipients wait ten seconds for the file list, so they negotiate the original order.

use super::*;
use iroh::endpoint::{RecvStream, SendStream};

pub(super) const ALPN: &[u8] = b"aerofile/offer/1+hold";
pub(super) const BATCH_ALPN: &[u8] = b"aerofile/offer/2+hold";
/// The sender has three minutes to compare, so the recipient waits a little longer.
const COMPARE: Duration = Duration::from_secs(190);

/// The part of a first message that names the sender. Older senders leave it out.
#[derive(Serialize, Deserialize)]
pub(super) struct Hello {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
}

/// A device waiting for its user to compare codes. Nothing about its files has arrived.
pub struct Pairing {
    pub device: Device,
    pub code: String,
    pub decline: oneshot::Sender<()>,
}

pub(super) struct Offered {
    pub reply: SendStream,
    pub stream: RecvStream,
}

pub(super) fn is_held(alpn: &[u8]) -> bool {
    alpn == ALPN || alpn == BATCH_ALPN
}

pub(super) fn is_batch(alpn: &[u8]) -> bool {
    alpn == batch::ALPN || alpn == BATCH_ALPN
}

impl Engine {
    /// The sender's half: says who is asking, then waits for the codes to be confirmed.
    pub(super) async fn compare_first(&self, conn: &Connection) -> Result<()> {
        let mut hello = conn.open_uni().await?;
        hello
            .write_all(&serde_json::to_vec(&Hello {
                from: self.own_name(),
            })?)
            .await?;
        hello.finish()?;
        self.require_codes(conn).await
    }

    pub(super) async fn require_codes(&self, conn: &Connection) -> Result<()> {
        if !self.confirm_code(conn).await? {
            conn.close(1u32.into(), b"unverified");
            bail!("Pairing was cancelled");
        }
        Ok(())
    }

    /// The recipient's half: the streams that will carry the offer, or `None` if declined here.
    pub(super) async fn await_offer(&self, conn: &Connection) -> Result<Option<Offered>> {
        if !is_held(conn.alpn()) {
            let (reply, stream) = timeout(Duration::from_secs(10), conn.accept_bi()).await??;
            return Ok(Some(Offered { reply, stream }));
        }
        let mut hello = timeout(Duration::from_secs(10), conn.accept_uni()).await??;
        let hello: Hello = serde_json::from_slice(
            &timeout(Duration::from_secs(10), hello.read_to_end(1024)).await??,
        )?;
        let (decline, declined) = oneshot::channel();
        self.learn_name(conn.remote_id(), hello.from.as_deref())?;
        let device = self.identify(conn.remote_id(), hello.from.as_deref());
        let code = code(conn)?;
        self.view.lock().unwrap().pairing = Some(Pairing {
            device,
            code,
            decline,
        });
        let offered = tokio::select! {
            streams = timeout(COMPARE, conn.accept_bi()) => streams
                .map_err(anyhow::Error::from)
                .and_then(|streams| Ok(Some(streams?))),
            Ok(()) = declined => {
                conn.close(1u32.into(), b"declined");
                Ok(None)
            }
        };
        let pairing = self.view.lock().unwrap().pairing.take();
        if offered.is_err()
            && let Some(pairing) = pairing
            && transfer::stopped_by_peer(conn)
        {
            // A result to show that the sender stopped, though no files were ever named.
            self.incoming_transfer(&pairing.device, &[]);
        }
        Ok(offered?.map(|(reply, stream)| Offered { reply, stream }))
    }
}

#[cfg(all(test, not(target_os = "android")))]
mod tests {
    use super::super::transfer::tests::{Pair, reaches};
    use super::*;
    use iroh::endpoint::presets;

    fn call(node: &Engine, name: &str) {
        *node.name.lock().unwrap() = Some(name.into());
    }

    async fn taken<T>(mut take: impl FnMut() -> Option<T>) -> T {
        timeout(Duration::from_secs(10), async {
            loop {
                if let Some(value) = take() {
                    return value;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("nothing arrived")
    }

    async fn confirmation(node: &Engine) -> oneshot::Sender<bool> {
        taken(|| node.view.lock().unwrap().verify_sender.take()).await
    }

    /// An endpoint that speaks only the protocols of the version before this one.
    async fn older() -> Result<Endpoint> {
        recipient(crate::engine::ALPN).await
    }

    /// An endpoint that accepts one protocol and sees everything sent to it.
    async fn recipient(alpn: &[u8]) -> Result<Endpoint> {
        Ok(Endpoint::builder(presets::Minimal)
            .alpns(vec![alpn.into()])
            .relay_mode(RelayMode::Disabled)
            .bind_addr("127.0.0.1:0")?
            .bind()
            .await?)
    }

    fn local(ep: &Endpoint) -> EndpointAddr {
        ep.bound_sockets()
            .into_iter()
            .fold(EndpointAddr::new(ep.id()), EndpointAddr::with_ip_addr)
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn files_stay_unnamed_until_the_sender_confirms_the_codes() -> Result<()> {
        let pair = Pair::new().await?;
        call(&pair.sender, "Studio laptop");
        for paths in [
            vec![pair.select("one")],
            vec![pair.select("one"), pair.select("two")],
        ] {
            pair.send(&paths, true)?;
            let confirm = confirmation(&pair.sender).await;
            let (device, code) = taken(|| {
                let view = pair.receiver.view.lock().unwrap();
                view.pairing
                    .as_ref()
                    .map(|p| (p.device.clone(), p.code.clone()))
            })
            .await;
            assert_eq!(device.label(), "Studio laptop (new)");
            assert_eq!(code, pair.sender.view.lock().unwrap().code);
            // Long enough for a file list on its way to have arrived.
            tokio::time::sleep(Duration::from_millis(500)).await;
            {
                let view = pair.receiver.view.lock().unwrap();
                assert!(view.request.is_none());
                assert!(view.transfer.as_ref().is_none_or(|t| t.phase.ended()));
            }
            confirm.send(true).unwrap();
            let request = pair.request().await;
            assert_eq!(request.from, device);
            assert_eq!(request.code, code);
            assert_eq!(request.files.len().max(1), paths.len());
            assert!(pair.receiver.view.lock().unwrap().pairing.is_none());
            request.answer.send(None).unwrap();
            pair.idle().await;
        }
        Ok(())
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn only_the_senders_name_is_on_the_wire_before_the_codes_match() -> Result<()> {
        let pair = Pair::new().await?;
        call(&pair.sender, "Studio laptop");
        let one = pair.select("one");
        let two = pair.select("two");
        for (alpn, paths) in [(ALPN, vec![one.clone()]), (BATCH_ALPN, vec![one, two])] {
            for matching in [false, true] {
                let ep = recipient(alpn).await?;
                let job = Job::Send {
                    target: Target::Address(local(&ep)),
                    device: "Studio".into(),
                    name: None,
                    paths: paths.clone(),
                    verify: true,
                };
                pair.sender.spawn(&tokio::runtime::Handle::current(), job);
                let conn = timeout(Duration::from_secs(10), ep.accept())
                    .await?
                    .context("no connection")?
                    .await?;
                let mut hello = timeout(Duration::from_secs(10), conn.accept_uni()).await??;
                assert_eq!(
                    hello.read_to_end(1024).await?,
                    br#"{"from":"Studio laptop"}"#
                );
                let confirm = confirmation(&pair.sender).await;
                // Long enough for anything else already on its way to have arrived.
                let early = Duration::from_millis(500);
                assert!(timeout(early, conn.accept_bi()).await.is_err());
                assert!(timeout(early, conn.accept_uni()).await.is_err());
                confirm.send(matching).unwrap();
                let offered = timeout(Duration::from_secs(10), conn.accept_bi()).await?;
                if matching {
                    let (_reply, mut stream) = offered?;
                    let mut start = vec![0; 16];
                    stream.read_exact(&mut start).await?;
                } else {
                    assert!(offered.is_err());
                }
                conn.close(0u32.into(), b"done");
                timeout(Duration::from_secs(10), async {
                    while pair.sender.slot.available_permits() == 0 {
                        tokio::time::sleep(Duration::from_millis(10)).await;
                    }
                })
                .await?;
            }
        }
        Ok(())
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn declining_before_the_codes_match_sends_nothing() -> Result<()> {
        let pair = Pair::new().await?;
        pair.send(&[pair.select("one")], true)?;
        let _confirm = confirmation(&pair.sender).await;
        let waiting = taken(|| pair.receiver.view.lock().unwrap().pairing.take()).await;
        waiting.decline.send(()).unwrap();
        reaches(&pair.sender, Phase::Failed(Failure::Unverified)).await;
        pair.idle().await;
        assert!(pair.receiver.view.lock().unwrap().request.is_none());
        Ok(())
    }

    // Older recipients wait only ten seconds for the offer, so it cannot be held from them.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_older_recipient_gets_the_offer_while_codes_are_compared() -> Result<()> {
        let pair = Pair::new().await?;
        let old = older().await?;
        call(&pair.sender, "Studio laptop");
        let file = pair.select("one");
        let job = Job::Send {
            target: Target::Address(local(&old)),
            device: "Old".into(),
            name: None,
            paths: vec![file],
            verify: true,
        };
        pair.sender.spawn(&tokio::runtime::Handle::current(), job);
        let conn = timeout(Duration::from_secs(10), old.accept())
            .await?
            .context("no connection")?
            .await?;
        let (_reply, mut stream) = timeout(Duration::from_secs(10), conn.accept_bi()).await??;
        let wire = stream.read_to_end(4096).await?;
        // What the older version parses the message into.
        let offer: Offer = serde_json::from_slice(&wire)?;
        assert_eq!(offer.name, "one");
        assert_eq!(
            serde_json::from_slice::<Hello>(&wire)?.from.as_deref(),
            Some("Studio laptop")
        );
        let confirm = confirmation(&pair.sender).await;
        confirm.send(false).unwrap();
        reaches(&pair.sender, Phase::Failed(Failure::Unverified)).await;
        Ok(())
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_older_sender_is_shown_without_a_name() -> Result<()> {
        let pair = Pair::new().await?;
        let old = older().await?;
        let conn = old.connect(pair.address()?, crate::engine::ALPN).await?;
        let (mut stream, _reply) = conn.open_bi().await?;
        // The offer as the older version writes it.
        let offer = Offer {
            name: "notes.txt".into(),
            size: 12,
            hash: iroh_blobs::Hash::new(b"notes"),
        };
        stream.write_all(&serde_json::to_vec(&offer)?).await?;
        stream.finish()?;
        let request = pair.request().await;
        assert_eq!(request.from.name, None);
        assert!(request.from.new);
        assert_eq!(request.from.label(), short_id(old.id()));
        assert!(pair.receiver.view.lock().unwrap().pairing.is_none());
        Ok(())
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn only_a_remembered_device_keeps_its_name_unmarked_until_forgotten() -> Result<()> {
        let pair = Pair::new().await?;
        let lookalike = Pair::new().await?;
        call(&pair.sender, "Studio laptop");
        call(&pair.receiver, "Pixel 9");
        let file = pair.select("one");

        pair.send(std::slice::from_ref(&file), true)?;
        confirmation(&pair.sender).await.send(true).unwrap();
        let request = pair.request().await;
        pair.receiver.remember(&request.from)?;
        let (target, name) = pair
            .sender
            .view
            .lock()
            .unwrap()
            .trust_target
            .clone()
            .unwrap();
        pair.sender.remember_route(&target, Some("Pixel 9"))?;
        assert_eq!(name, None);
        request.answer.send(None).unwrap();
        pair.idle().await;
        let sender = pair.sender.ep.id();
        let known = pair.receiver.remembered()?;
        assert_eq!(known.len(), 1);
        // A sender is remembered without a way to send back to it.
        assert_eq!(
            (known[0].label.as_str(), &known[0].route),
            ("Studio laptop", &None)
        );
        assert_eq!(pair.sender.remembered()?[0].label, "Pixel 9");

        // A remembered device cannot rename itself.
        call(&pair.sender, "Someone else");
        assert_eq!(
            pair.receiver.identify(sender, Some("Someone else")).label(),
            "Studio laptop"
        );
        // The same name from another device is still new.
        let other = lookalike.sender.ep.id();
        assert_eq!(
            pair.receiver.identify(other, Some("Studio laptop")).label(),
            "Studio laptop (new)"
        );

        call(&pair.sender, "Studio laptop");
        pair.receiver.forget(&known[0].id)?;
        pair.sender.forget(&pair.receiver.ep.id().to_string())?;
        assert!(pair.receiver.remembered()?.is_empty());
        assert!(pair.sender.remembered()?.is_empty());
        pair.send(std::slice::from_ref(&file), true)?;
        confirmation(&pair.sender).await.send(true).unwrap();
        let request = pair.request().await;
        assert_eq!(request.from.label(), "Studio laptop (new)");
        request.answer.send(None).unwrap();
        pair.idle().await;
        Ok(())
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn discovery_names_are_marked_and_namesakes_are_told_apart() -> Result<()> {
        let pair = Pair::new().await?;
        let node = &pair.sender;
        let [first, second] = [1, 2].map(|seed| SecretKey::from_bytes(&[seed; 32]).public());
        let nearby = |id| Peer {
            name: "Pixel 9".into(),
            addr: EndpointAddr::new(id),
        };
        assert_eq!(node.nearby_label(&nearby(first)), "Pixel 9 (new)");

        // Remembered before names were stored, so only discovery names it.
        node.db
            .lock()
            .unwrap()
            .execute("INSERT INTO trusted VALUES(?)", [first.to_string()])?;
        assert_eq!(node.nearby_label(&nearby(first)), "Pixel 9 (new)");

        node.remember_route(&EndpointAddr::new(first), Some("Pixel 9"))?;
        assert_eq!(node.nearby_label(&nearby(first)), "Pixel 9");
        node.remember_route(&EndpointAddr::new(second), Some("Pixel 9"))?;
        let ids = [first, second].map(|id| id.to_string()[..12].to_owned());
        assert_eq!(
            node.nearby_label(&nearby(first)),
            format!("Pixel 9 ({})", ids[0])
        );
        let mut labels: Vec<_> = node.remembered()?.into_iter().map(|d| d.label).collect();
        labels.sort();
        let mut wanted = ids.map(|id| format!("Pixel 9 ({id})"));
        wanted.sort();
        assert_eq!(labels, wanted);

        // Forget while the selected device is no longer advertising: its name goes with it.
        node.forget(&first.to_string())?;
        assert_eq!(
            node.label_after_forget(first, &first.to_string()),
            Some(format!("Device {}", &first.to_string()[..12]))
        );
        // Another selection keeps its stored name, now without a namesake.
        assert_eq!(
            node.label_after_forget(second, &first.to_string())
                .as_deref(),
            Some("Pixel 9")
        );
        // Back on the network under a new route, the forgotten one is marked again.
        node.view
            .lock()
            .unwrap()
            .nearby
            .insert("pixel".into(), nearby(first));
        assert_eq!(
            node.label_after_forget(first, &first.to_string())
                .as_deref(),
            Some("Pixel 9 (new)")
        );
        Ok(())
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_unverified_send_names_its_files_without_waiting() -> Result<()> {
        let pair = Pair::new().await?;
        call(&pair.sender, "Studio laptop");
        pair.send(&[pair.select("one")], false)?;
        let request = pair.request().await;
        assert_eq!(request.from.label(), "Studio laptop (new)");
        assert!(pair.sender.view.lock().unwrap().verify_sender.is_none());
        request.answer.send(None).unwrap();
        pair.idle().await;
        Ok(())
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_address_and_an_invitation_both_carry_the_name() -> Result<()> {
        let pair = Pair::new().await?;
        call(&pair.receiver, "Pixel 9");
        // The address lookup answers only while receiving, which the pair already is.
        let typed = format!("127.0.0.1:{}", pair.receiver.port);
        let (addr, name) = crate::engine::resolve_named(&typed).await?;
        assert_eq!(name.as_deref(), Some("Pixel 9"));
        assert_eq!(addr.id, pair.receiver.ep.id());
        let link = crate::engine::invitation(&addr, Some("Pixel 9"));
        assert_eq!(
            crate::engine::resolve_named(&link).await?,
            (addr, Some("Pixel 9".into()))
        );
        Ok(())
    }
}
