use super::*;
use crate::{
    engine::{Direction, Failure, Phase},
    wording::Tone,
};

impl App {
    pub(super) fn transfers_page(
        &mut self,
        ui: &mut egui::Ui,
        state: &DesktopView,
        node: &Arc<Engine>,
    ) {
        if state.request.is_some() || state.pairing.is_some() {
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
        if state.transfer.is_none() && state.resumable.is_empty() {
            if empty(ui, Page::Transfers, "No active transfer", "", "Send files") {
                self.page = Page::Send;
            }
        } else {
            if let Some(transfer) = &state.transfer {
                self.current(ui, state, node, transfer);
            }
            self.interrupted(ui, state, node);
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
        if let Some(transfer) = &state.transfer
            && transfer.files.len() > 1
        {
            for file in &transfer.files {
                file_row(ui, &file.name, file.size, false);
            }
        }
    }

    fn current(
        &mut self,
        ui: &mut egui::Ui,
        state: &DesktopView,
        node: &Arc<Engine>,
        transfer: &Transfer,
    ) {
        let (color, icon) = match (wording::tone(transfer), &transfer.phase) {
            (Tone::Good, _) => (GREEN, "\u{f00c}"),
            (_, Phase::Declined) => (AMBER, "\u{f00d}"),
            (Tone::Attention, _) => (AMBER, "\u{f071}"),
            (_, Phase::Comparing | Phase::Confirming) => (FOCUS, "\u{f132}"),
            (_, Phase::Waiting | Phase::Choosing) => (FOCUS, "\u{f017}"),
            _ => (FOCUS, Page::Transfers.icon()),
        };
        ui.horizontal(|ui| {
            badge(ui, icon, color);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.;
                let title = ui
                    .add(egui::Label::new(bold(wording::title(transfer), 18.).color(color)).wrap());
                announce(&title);
                ui.add(
                    egui::Label::new(RichText::new(wording::subject(transfer)).color(MUTED)).wrap(),
                );
            });
        });
        if matches!(
            transfer.phase,
            Phase::Transferring | Phase::Paused | Phase::Confirming
        ) {
            let fraction = if transfer.total == 0 {
                1.
            } else {
                transfer.done as f32 / transfer.total as f32
            };
            let bar = ui.add(
                egui::ProgressBar::new(fraction)
                    .desired_height(7.)
                    .fill(PRIMARY),
            );
            crate::appearance::name_progress(&bar, fraction);
            ui.horizontal_wrapped(|ui| {
                muted(ui, wording::bytes(transfer));
                if let Some(left) = transfer.time_left() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(bold(wording::time_left(left), 13.));
                    });
                }
            });
        }
        if let Some(detail) = wording::detail(transfer) {
            muted(ui, detail);
        }
        for (number, hint) in wording::hints(transfer).iter().enumerate() {
            ui.add(egui::Label::new(format!("{}  {hint}", number + 1)).wrap());
        }
        if !transfer.phase.ended() {
            self.pairing(ui, state, node);
            let label = match transfer.direction {
                Direction::Send => "Stop sending",
                Direction::Receive => "Stop receiving",
            };
            if state.busy && ui.button(label).activated(ui) {
                node.stop();
            }
            return;
        }
        if state.busy || self.choosing() {
            return;
        }
        if transfer.direction == Direction::Receive {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if let (Some(label), Some(job)) = (wording::retry(transfer), &transfer.retry)
                && ui.add(primary(label)).activated(ui)
            {
                node.spawn(self.core.rt.handle(), job.clone());
            }
            match &transfer.phase {
                Phase::Saved => {
                    if ui.add(primary("Send more files")).activated(ui) {
                        self.recipient = None;
                        self.step = Step::Files;
                        self.page = Page::Send;
                    }
                }
                Phase::Failed(Failure::Unreachable) => {
                    if ui.button("Choose another device").activated(ui) {
                        self.recipient = None;
                        self.step = Step::Device;
                        self.page = Page::Send;
                    }
                }
                _ => {
                    if ui.add(link("Back to Send")).activated(ui) {
                        self.page = Page::Send;
                    }
                }
            }
        });
    }

    fn interrupted(&mut self, ui: &mut egui::Ui, state: &DesktopView, node: &Arc<Engine>) {
        if state.busy || self.choosing() {
            return;
        }
        // The result above already offers to start its own batch again.
        let offered = state
            .transfer
            .as_ref()
            .filter(|transfer| wording::retry(transfer).is_some())
            .and_then(|transfer| match &transfer.retry {
                Some(Job::Resume(id)) => Some(id),
                _ => None,
            });
        let mut batches = state
            .resumable
            .iter()
            .filter(|(id, _)| Some(id) != offered)
            .peekable();
        if batches.peek().is_none() {
            return;
        }
        ui.separator();
        heading(ui, "Interrupted batches");
        muted(ui, "Enable receiving on the other device before resuming.");
        for (id, label) in batches {
            ui.add(egui::Label::new(label).wrap());
            ui.horizontal(|ui| {
                if ui.add(primary("Resume")).activated(ui) {
                    node.spawn(self.core.rt.handle(), Job::Resume(id.clone()));
                }
                if ui.button("Discard").activated(ui)
                    && let Err(error) = node.discard_batch(id)
                {
                    self.open_error = Some(format!("Could not discard the batch: {error:#}"));
                }
            });
        }
        if let Some(error) = &self.open_error
            && state.completed.is_none()
        {
            ui.colored_label(RED, error);
        }
    }

    fn pairing(&mut self, ui: &mut egui::Ui, state: &DesktopView, node: &Arc<Engine>) {
        if state
            .transfer
            .as_ref()
            .is_some_and(|t| t.phase == Phase::Paused)
            && ui.button("Continue on mobile data").activated(ui)
        {
            node.allow_meter();
        }
        if state.code.is_empty() {
            return;
        }
        comparison(ui, "Compare on both devices", &state.code);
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
        } else if let Some((target, name)) = &state.trust_target
            && !node.trusted(target.id)
            && ui.button("Codes match · remember device").activated(ui)
            && let Err(error) = node.remember_route(target, name.as_deref())
        {
            self.trust_error = Some(format!("Could not remember device: {error}"));
        }
        if let Some(error) = &self.trust_error {
            ui.colored_label(RED, error);
        }
    }
}
