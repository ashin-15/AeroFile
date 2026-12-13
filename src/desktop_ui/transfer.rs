use super::*;

pub(super) struct Details {
    peer: String,
    sent_paths: Vec<PathBuf>,
    files: Vec<(String, u64)>,
}
impl Details {
    pub(super) fn outgoing(name: &str, files: &[SelectedFile]) -> Self {
        Self {
            peer: format!("To {name}"),
            sent_paths: files.iter().map(|f| f.path.clone()).collect(),
            files: files
                .iter()
                .map(|f| {
                    (
                        f.path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                        f.size,
                    )
                })
                .collect(),
        }
    }
    // Resumed receives can skip the request entirely. An incoming batch notice
    // identifies neither peer nor manifest, so it cannot reuse a prior snapshot.
    pub(super) fn belongs_to(&self, notice: &str, sending: bool) -> bool {
        if self.sent_paths.is_empty() {
            return matches!(
                notice,
                "Choosing a save location" | "You declined the request"
            ) || (self.files.len() == 1
                && matches!(notice, "Receiving" | "Received and verified"));
        }
        if verified(notice) {
            return if self.sent_paths.len() == 1 {
                notice == "Recipient saved and verified the file"
            } else {
                notice
                    == format!(
                        "Recipient saved and verified all {} files",
                        self.sent_paths.len()
                    )
            };
        }
        sending
            || matches!(
                notice,
                "Recipient declined" | "Recipient declined the batch"
            )
    }

    pub(super) fn incoming(request: &Incoming) -> Self {
        Self {
            sent_paths: Vec::new(),
            peer: format!("From {}", &request.peer.to_string()[..12]),
            files: if request.files.is_empty() {
                vec![(request.name.clone(), request.size)]
            } else {
                request
                    .files
                    .iter()
                    .map(|f| (f.name.clone(), f.size))
                    .collect()
            },
        }
    }
}

// The engine reports confirmations as notices. Never interpret a byte sample or
// a filename embedded in an activity message as a receipt.
fn verified(notice: &str) -> bool {
    matches!(
        notice,
        "Received and verified" | "Recipient saved and verified the file"
    ) || [
        "Received and verified all ",
        "Recipient saved and verified all ",
    ]
    .iter()
    .any(|prefix| {
        notice
            .strip_prefix(prefix)
            .and_then(|s| s.strip_suffix(" files"))
            .and_then(|s| s.parse::<usize>().ok())
            .is_some_and(|n| n >= 2)
    })
}
fn status(
    notice: &str,
    progress: Option<(u64, u64)>,
    busy: bool,
) -> (&'static str, Color32, &'static str) {
    if verified(notice) {
        ("Saved and verified", GREEN, "\u{f00c}")
    } else if matches!(
        notice,
        "Recipient declined" | "Recipient declined the batch" | "You declined the request"
    ) {
        ("Transfer declined", AMBER, "\u{f00d}")
    } else if busy && progress.is_some_and(|(done, total)| done == total) {
        ("Waiting for confirmation", FOCUS, "\u{f132}")
    } else if busy && notice.starts_with("Waiting for recipient") {
        ("Waiting for approval", FOCUS, "\u{f017}")
    } else if busy {
        ("Transfer in progress", FOCUS, Page::Transfers.icon())
    } else {
        ("Transfer interrupted", AMBER, "\u{f04c}")
    }
}
impl App {
    pub(super) fn transfers_page(
        &mut self,
        ui: &mut egui::Ui,
        state: &DesktopView,
        node: &Arc<Engine>,
    ) {
        if state.request.is_some() {
            if empty(
                ui,
                Page::Receive,
                "Incoming request",
                "Review the files before accepting.",
                "Review request",
            ) {
                self.page = Page::Receive;
            }
            return;
        }
        if state.notice.is_empty() && !state.busy && state.resumable.is_empty() {
            if empty(ui, Page::Transfers, "No active transfer", "", "Send files") {
                self.page = Page::Send;
            }
        } else {
            if !state.notice.is_empty() || state.busy {
                let (title, color, icon) = if state.verify_sender {
                    ("Compare codes", FOCUS, "\u{f132}")
                } else {
                    status(&state.notice, state.progress, state.busy)
                };
                ui.horizontal(|ui| {
                    badge(ui, icon, color);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 4.;
                        ui.label(bold(title, 18.).color(color));
                        if let Some(details) = &self.activity {
                            muted(
                                ui,
                                format!("{} · {}", count(details.files.len()), details.peer),
                            );
                        }
                    });
                });
                if let Some((done, total)) = state.progress {
                    let pct = (u128::from(done) * 100 / u128::from(total.max(1))).min(100);
                    muted(
                        ui,
                        format!("{} / {} · {pct}%", size_label(done), size_label(total)),
                    );
                    ui.add(
                        egui::ProgressBar::new(pct as f32 / 100.)
                            .desired_height(7.)
                            .fill(if color == GREEN { GREEN } else { PRIMARY }),
                    );
                }
                if !state.verify_sender {
                    muted(ui, &state.notice);
                }
                self.pairing(ui, state, node);
                if !state.busy && !self.choosing() {
                    if verified(&state.notice) {
                        if ui.add(primary("Send more files")).activated(ui) {
                            if let Some(details) = &self.activity
                                && !details.sent_paths.is_empty()
                                && details.belongs_to(&state.notice, false)
                            {
                                let mut view = node.view.lock().unwrap();
                                if view.notice == state.notice
                                    && view.files.iter().map(|f| &f.path).eq(&details.sent_paths)
                                {
                                    view.files.clear();
                                    view.selection_notice.clear();
                                    self.recipient = None;
                                }
                                self.activity = None;
                            }
                            self.step = Step::Files;
                            self.page = Page::Send;
                        }
                    } else if ui.add(link("Back to Send")).activated(ui) {
                        self.page = Page::Send;
                    }
                }
            }
            if !state.resumable.is_empty() && !state.busy && !self.choosing() {
                ui.separator();
                heading(ui, "Interrupted batches");
                muted(ui, "Enable receiving on the other device before resuming.");
                for (id, label) in &state.resumable {
                    ui.add(egui::Label::new(label).wrap());
                    ui.horizontal(|ui| {
                        let resume = ui.add(primary("Resume")).activated(ui);
                        if ui.button("Discard").activated(ui) || resume {
                            self.activity = None;
                            let id = id.clone();
                            let node = node.clone();
                            node.note(if resume { "Preparing to send" } else { "" });
                            self.sending = Some(self.core.rt.spawn(async move {
                                let result = if resume {
                                    node.resume_batch(id).await
                                } else {
                                    node.discard_batch(&id)
                                };
                                if let Err(error) = result {
                                    node.note(format!("{error:#}"));
                                }
                            }));
                        }
                    });
                }
            }
        }
        if let Some(path) = &state.completed {
            ui.separator();
            muted(ui, "Last received file");
            ui.add(
                egui::Label::new(bold(
                    path.file_name().unwrap_or_default().to_string_lossy(),
                    14.,
                ))
                .wrap(),
            );
            if ui.button("Open received file").activated(ui) {
                self.open_error = if path.is_file() {
                    platform::open(path)
                        .err()
                        .map(|e| format!("Could not open the received file: {e}"))
                } else {
                    Some("The received file is no longer at its saved location.".into())
                };
            }
            if let Some(error) = &self.open_error {
                ui.colored_label(RED, error);
            }
        }
        if let Some(details) = &self.activity {
            for (name, size) in &details.files {
                file_row(ui, name, *size, false);
            }
        }
    }
    fn pairing(&self, ui: &mut egui::Ui, state: &DesktopView, node: &Arc<Engine>) {
        if state.paused && ui.button("Continue on mobile data").activated(ui) {
            node.allow_meter();
        }
        if state.code.is_empty() {
            return;
        }
        comparison(ui, &state.code);
        if state.verify_sender {
            ui.horizontal_wrapped(|ui| {
                for (label, confirmed) in [("Codes match", true), ("Cancel", false)] {
                    if ui
                        .add(if confirmed {
                            primary(label)
                        } else {
                            Button::new(label)
                        })
                        .activated(ui)
                    {
                        let mut view = node.view.lock().unwrap();
                        if view.code == state.code
                            && let Some(answer) = view.verify_sender.take()
                        {
                            let _ = answer.send(confirmed);
                        }
                    }
                }
            });
        } else if let Some(target) = &state.trust_target
            && !node.trusted(target.id)
            && ui.button("Codes match · remember device").activated(ui)
            && let Err(error) = node.remember_route(target)
        {
            node.note(error.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A resumed incoming batch has no new request to replace the last draft.
    #[test]
    fn incoming_receipt_cannot_claim_declined_outgoing_files() {
        let files = ["Cargo.toml", "README.md"].map(|name| SelectedFile {
            path: PathBuf::from(name),
            size: std::fs::metadata(name).unwrap().len(),
        });
        let details = Details::outgoing("Studio", &files);
        assert!(details.belongs_to("Recipient declined the batch", false));
        assert!(!details.belongs_to("Received and verified all 2 files", false));
        assert!(details.belongs_to("Recipient saved and verified all 2 files", false));
    }

    // Desktop receipt requirement: byte completion is not a verified save.
    #[test]
    fn full_progress_waits_for_confirmation() {
        let (title, color, _) = status("Sending", Some((13, 13)), true);
        assert_eq!(title, "Waiting for confirmation");
        assert_ne!(color, GREEN);
    }

    #[test]
    fn both_directions_recognize_single_and_batch_receipts() {
        for notice in [
            "Recipient saved and verified all 2 files",
            "Received and verified all 2 files",
            "Recipient saved and verified the file",
            "Received and verified",
        ] {
            let (title, color, _) = status(notice, None, false);
            assert_eq!(title, "Saved and verified", "{notice}");
            assert_eq!(color, GREEN);
        }
        for notice in ["Recipient declined the batch", "2/2 files saved"] {
            assert_ne!(status(notice, None, false).1, GREEN);
        }
    }
}
