use crate::{
    AppCore,
    appearance::{checkbox, name, name_progress, name_selected, paint_logo, size_label},
    engine::{
        Device, Direction, Failure, Job, Offer, Peer, Phase, Remembered, SelectedFile, Target,
        Transfer, invitation, invite, resolve_named,
    },
    platform,
    wording::{self, Tone},
};
use eframe::egui::{self, Color32, RichText};
use std::{
    f32::consts::TAU,
    net::SocketAddr,
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};
const BLUE: Color32 = Color32::from_rgb(139, 173, 255);
const CHROME: Color32 = Color32::from_rgb(21, 23, 34);
const BACKGROUND: Color32 = Color32::from_rgb(24, 26, 38);
const BORDER: Color32 = Color32::from_rgb(55, 61, 82);
const AMBER: Color32 = Color32::from_rgb(224, 175, 104);
const GREEN: Color32 = Color32::from_rgb(158, 206, 106);
const PANEL: Color32 = Color32::from_rgb(32, 35, 50);
const CYAN: Color32 = Color32::from_rgb(125, 207, 255);
const MUTED: Color32 = Color32::from_rgb(171, 179, 205);
const TEXT: Color32 = Color32::from_rgb(215, 223, 249);
const CONTROL: Color32 = Color32::from_rgb(40, 44, 60);
const IDLE_POLL: Duration = Duration::from_millis(200);
const BOLD: &str = "JetBrains Mono Bold";
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Send,
    Connect,
    Receive,
    Transfers,
}

impl Tab {
    const ALL: [Self; 4] = [Self::Send, Self::Connect, Self::Receive, Self::Transfers];

    fn icon(self) -> &'static str {
        match self {
            Self::Send => "\u{f1d8}",
            Self::Connect => "\u{f0c1}",
            Self::Receive => "\u{f019}",
            Self::Transfers => "\u{f0ec}",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Send => "Send",
            Self::Connect => "Connect",
            Self::Receive => "Receive",
            Self::Transfers => "Transfers",
        }
    }
}

struct Connection {
    address: iroh::EndpointAddr,
    label: String,
    name: Option<String>,
    compare_code: bool,
}

struct Incoming {
    replacement: bool,
    name: String,
    files: Vec<Offer>,
    size: u64,
    from: Device,
    code: String,
}

struct Activity {
    current: Option<Transfer>,
    resumable: Vec<(String, String)>,
    code: String,
    completed: Option<PathBuf>,
    trust_target: Option<(iroh::EndpointAddr, Option<String>)>,
    verify_sender: bool,
}

pub struct App {
    core: Arc<AppCore>,
    target: String,
    /// The device `target` reaches when discovery supplied it; unset for a remembered one.
    target_nearby: Option<iroh::EndpointId>,
    invitation_qr: Option<(String, qrcode::QrCode)>,
    device_name: Option<String>,
    completed_file: Option<(PathBuf, Option<String>)>,
    message: Option<(String, Instant)>,
    tab: Tab,
    connect_from_send: bool,
    draft: String,
    resolved: Option<Connection>,
    resolving: Option<Receiver<anyhow::Result<Connection>>>,
    connect_error: Option<String>,
    incoming_seen: bool,
    radar_started: Option<f64>,
    remembered: Vec<Remembered>,
    remembered_refreshed: Option<Instant>,
    remember: bool,
    recipient: Option<String>,
}
impl App {
    pub(crate) fn new(core: Arc<AppCore>, ctx: &egui::Context) -> Self {
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            "JetBrains Mono".into(),
            Arc::new(egui::FontData::from_static(include_bytes!(
                "../assets/fonts/JetBrainsMonoNerdFont-Regular.ttf"
            ))),
        );
        fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .insert(0, "JetBrains Mono".into());
        fonts.font_data.insert(
            BOLD.into(),
            Arc::new(egui::FontData::from_static(include_bytes!(
                "../assets/fonts/JetBrainsMonoNerdFont-Bold.ttf"
            ))),
        );
        fonts.families.insert(
            egui::FontFamily::Name(BOLD.into()),
            [
                vec![BOLD.into()],
                fonts.families[&egui::FontFamily::Monospace].clone(),
            ]
            .concat(),
        );
        ctx.set_fonts(fonts);

        let mut v = egui::Visuals::dark();
        v.panel_fill = BACKGROUND;
        v.window_fill = PANEL;
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = BLUE.gamma_multiply(0.45);
        v.widgets.active.bg_stroke = egui::Stroke::new(2.0_f32, BLUE);
        v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, BLUE);
        v.widgets.inactive.weak_bg_fill = CONTROL;
        v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, BORDER);
        for style in [
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
        ] {
            style.corner_radius = egui::CornerRadius::same(8);
        }
        v.window_corner_radius = egui::CornerRadius::same(14);
        ctx.set_visuals(v);
        ctx.style_mut(|s| {
            s.spacing.item_spacing = egui::vec2(10., 10.);
            s.spacing.interact_size.y = 48.;
            s.spacing.button_padding = egui::vec2(12., 7.);
        });
        Self {
            core,
            target: String::new(),
            target_nearby: None,
            invitation_qr: None,
            device_name: platform::device_name(),
            completed_file: None,
            message: None,
            tab: Tab::Send,
            connect_from_send: false,
            draft: String::new(),
            resolved: None,
            resolving: None,
            connect_error: None,
            incoming_seen: false,
            radar_started: None,
            remembered: Vec::new(),
            remembered_refreshed: None,
            remember: false,
            recipient: None,
        }
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let node = self.core.node.clone();
        ctx.request_repaint_after(IDLE_POLL);
        follow_font_size(ctx);
        let (peers, files, ad, request, pairing, selecting_destination, transfer) = {
            let mut v = node.view.lock().unwrap();
            if let Some(link) = v.pasted.take() {
                self.draft = link;
                self.connect_error = None;
                self.resolving = None;
                self.tab = Tab::Connect;
            }
            if let Some(error) = v.android_error.take() {
                self.message = Some((error, Instant::now()));
            }
            (
                v.nearby.values().cloned().collect::<Vec<_>>(),
                v.files.clone(),
                v.advertisement.clone(),
                v.request.as_ref().map(|r| Incoming {
                    replacement: r.replacement,
                    name: r.offer.name.clone(),
                    files: r.files.clone(),
                    size: r.offer.size,
                    from: r.from.clone(),
                    code: r.code.clone(),
                }),
                v.pairing
                    .as_ref()
                    .map(|p| (p.device.clone(), p.code.clone())),
                v.selecting_destination,
                Activity {
                    current: v.transfer.clone(),
                    resumable: v.resumable.clone(),
                    code: v.code.clone(),
                    completed: v.completed.clone(),
                    trust_target: v.trust_target.clone(),
                    verify_sender: v.verify_sender.is_some(),
                },
            )
        };
        if self.completed_file.as_ref().map(|(path, _)| path) != transfer.completed.as_ref() {
            self.completed_file = transfer
                .completed
                .as_ref()
                .map(|path| (path.clone(), node.received_name(path)));
        }
        self.poll_connection();
        let incoming = request.is_some() || pairing.is_some();
        if incoming && !self.incoming_seen {
            self.tab = Tab::Receive;
        }
        self.incoming_seen = incoming;
        if request.is_none() {
            self.remember = false;
        }

        let [left, top, right, bottom] =
            platform::safe_insets().map(|pixels| pixels as f32 / ctx.pixels_per_point());
        let margins = |horizontal: f32, vertical: f32| egui::Margin {
            left: (horizontal + left).ceil() as i8,
            right: (horizontal + right).ceil() as i8,
            top: vertical as i8,
            bottom: vertical as i8,
        };
        egui::TopBottomPanel::top("android_header")
            .frame(
                egui::Frame::new()
                    .fill(CHROME)
                    .inner_margin(margins(16., 8.)),
            )
            .show(ctx, |ui| {
                ui.add_space(top);
                ui.horizontal(|ui| {
                    paint_logo(ui, BLUE, CYAN);
                    ui.label(bold("AeroFile", 21.));
                });
            });
        egui::TopBottomPanel::bottom("android_navigation")
            .frame(
                egui::Frame::new()
                    .fill(CHROME)
                    .inner_margin(margins(8., 6.)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                for row in Tab::ALL.chunks(nav_columns(ui)) {
                    ui.columns(row.len(), |columns| {
                        for (&tab, ui) in row.iter().zip(columns) {
                            let selected = self.tab == tab;
                            let pending = tab == Tab::Receive && incoming;
                            if nav_button(ui, tab, selected, pending).clicked() {
                                self.tab = tab;
                                self.connect_from_send = false;
                            }
                        }
                    });
                }
                ui.add_space(bottom);
            });
        if self.tab == Tab::Send && !files.is_empty() {
            egui::TopBottomPanel::bottom("android_send")
                .frame(
                    egui::Frame::new()
                        .fill(BACKGROUND)
                        .inner_margin(margins(14., 14.)),
                )
                .show(ctx, |ui| {
                    let label = self.recipient.as_ref().map_or_else(
                        || {
                            if files.len() == 1 {
                                "Send file"
                            } else {
                                "Send files"
                            }
                            .to_owned()
                        },
                        |recipient| format!("Send to {recipient}"),
                    );
                    let enabled = node.slot.available_permits() > 0
                        && (self.resolved.is_some() || !self.target.is_empty());
                    let send = primary_button(ui, label, enabled);
                    if send.clicked() {
                        let (target, verify, name) = match &self.resolved {
                            Some(connection) => (
                                Target::Address(connection.address.clone()),
                                connection.compare_code,
                                connection.name.clone(),
                            ),
                            // A remembered device skips the codes only while it stays remembered.
                            None => (
                                Target::Route(self.target.clone()),
                                self.target_nearby.is_none(),
                                None,
                            ),
                        };
                        let job = Job::Send {
                            target,
                            device: self
                                .recipient
                                .clone()
                                .unwrap_or_else(|| "the recipient".into()),
                            name,
                            paths: files.iter().map(|file| file.path.clone()).collect(),
                            verify,
                        };
                        node.spawn(self.core.rt.handle(), job);
                        self.tab = Tab::Transfers;
                    }
                });
        }
        if self.tab != Tab::Send || !peers.is_empty() {
            self.radar_started = None;
        }
        if self.tab == Tab::Send
            && self
                .remembered_refreshed
                .is_none_or(|last| last.elapsed() >= IDLE_POLL)
        {
            self.remembered = node.remembered().unwrap_or_default();
            self.remembered_refreshed = Some(Instant::now());
        }

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(BACKGROUND)
                    .inner_margin(margins(14., 14.)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(self.tab.label())
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if self.tab == Tab::Connect && self.connect_from_send {
                                let back = egui::Button::new(
                                    RichText::new("\u{f060}").size(platform::sp(18.)),
                                )
                                .min_size(egui::vec2(48., 48.))
                                .frame(false);
                                let back = ui.add(back);
                                name(&back, egui::WidgetType::Button, "Back to Send");
                                if back.on_hover_text("Back to Send").clicked() {
                                    self.tab = Tab::Send;
                                    self.connect_from_send = false;
                                }
                            }
                            ui.label(bold(self.tab.label(), 28.));
                        });
                        match self.tab {
                            Tab::Send => {
                                self.send_page(ui, &files, peers);
                            }
                            Tab::Connect => self.connect_page(ui),
                            Tab::Receive => {
                                if let Some((from, code)) = pairing {
                                    self.pairing_card(ui, &from, &code);
                                }
                                if let Some(request) = request {
                                    self.incoming_card(ui, request, selecting_destination);
                                }
                                self.receive_card(ui, &ad);
                            }
                            Tab::Transfers => self.transfer_card(ui, &transfer),
                        }
                        if let Some((message, since)) = &self.message
                            && since.elapsed() < Duration::from_secs(6)
                        {
                            ui.colored_label(AMBER, message);
                        }
                    });
            });
    }
}

impl App {
    fn send_page(&mut self, ui: &mut egui::Ui, files: &[SelectedFile], peers: Vec<Peer>) {
        let node = self.core.node.clone();
        if !files.is_empty() {
            card(ui, |ui| {
                let total = files
                    .iter()
                    .fold(0u64, |total, file| total.saturating_add(file.size));
                secondary(
                    ui,
                    format!("{} selected · {}", files.len(), size_label(total)),
                );
                for file in files {
                    ui.horizontal_wrapped(|ui| {
                        let file_name = file.path.file_name().unwrap_or_default().to_string_lossy();
                        let remove = ui.button("Remove");
                        name(
                            &remove,
                            egui::WidgetType::Button,
                            &format!("Remove {file_name}"),
                        );
                        if remove.clicked() {
                            node.view.lock().unwrap().remove_file(&file.path);
                        }
                        ui.add(egui::Label::new(bold(file_name.as_ref(), 16.)).truncate())
                            .on_hover_text(file_name);
                    });
                }
            });
        }
        if full_button(
            ui,
            if files.is_empty() {
                "Choose files…"
            } else {
                "Add files…"
            },
        )
        .clicked()
        {
            platform::pick_file(&node);
        }
        let notice = node.view.lock().unwrap().selection_notice.clone();
        if !notice.is_empty() {
            ui.colored_label(AMBER, notice);
        }
        card(ui, |ui| {
            if peers.is_empty() && self.core.discovery.is_some() {
                ui.horizontal(|ui| {
                    let now = ui.input(|input| input.time);
                    let elapsed = now - *self.radar_started.get_or_insert(now);
                    discovery_radar(ui, elapsed);
                    secondary(ui, "No nearby devices");
                });
            } else if peers.is_empty() {
                secondary(ui, "No nearby devices");
            } else {
                ui.label(bold("Nearby devices", 15.));
            }
            for peer in peers {
                let token = invite(&peer.addr);
                let label = node.nearby_label(&peer);
                if peer_button(ui, self.resolved.is_none() && self.target == token, &label)
                    .clicked()
                {
                    self.resolved = None;
                    self.target = token;
                    self.target_nearby = Some(peer.addr.id);
                    self.recipient = Some(label);
                    self.resolving = None;
                }
            }
            if !self.remembered.is_empty() {
                let mut forgotten = None;
                ui.collapsing("Remembered devices", |ui| {
                    for device in &self.remembered {
                        ui.push_id(&device.id, |ui| {
                            // A bare right-to-left layout would claim the whole remaining height.
                            ui.horizontal(|ui| {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.button("Forget").clicked() {
                                            forgotten = Some(device.clone());
                                        }
                                        // A device that only ever sent here cannot be sent to.
                                        let Some(route) = &device.route else {
                                            ui.with_layout(
                                                egui::Layout::left_to_right(egui::Align::Center),
                                                |ui| {
                                                    ui.add(egui::Label::new(&device.label).wrap());
                                                },
                                            );
                                            return;
                                        };
                                        let selected =
                                            self.resolved.is_none() && self.target == *route;
                                        if peer_button(ui, selected, &device.label).clicked() {
                                            self.resolved = None;
                                            self.target = route.clone();
                                            self.target_nearby = None;
                                            self.recipient = Some(device.label.clone());
                                            self.resolving = None;
                                        }
                                    },
                                );
                            });
                        });
                    }
                });
                if let Some(device) = forgotten {
                    self.forget(&device);
                }
            }

            if full_button(ui, "Connect manually").clicked() {
                self.tab = Tab::Connect;
                self.connect_from_send = true;
            }
        });
    }

    fn forget(&mut self, device: &Remembered) {
        let node = self.core.node.clone();
        if let Err(error) = node.forget(&device.id) {
            platform::report_error(&node, error.to_string());
            return;
        }
        self.remembered.retain(|other| other.id != device.id);
        let chosen = match &self.resolved {
            Some(connection) => connection.address.id.to_string() == device.id,
            None => {
                self.target_nearby.is_none()
                    && device.route.as_deref() == Some(self.target.as_str())
            }
        };
        if chosen {
            self.forget_recipient();
        } else if self.resolved.is_none()
            && let Some(id) = self.target_nearby
            && let Some(label) = node.label_after_forget(id, &device.id)
        {
            // A nearby selection stays, but its name is no longer a confirmed one.
            self.recipient = Some(label);
        }
    }

    fn pairing_card(&mut self, ui: &mut egui::Ui, from: &Device, code: &str) {
        let node = self.core.node.clone();
        card(ui, |ui| {
            ui.label(bold(wording::pairing_title(from), 17.));
            ui.separator();
            comparison(ui, wording::compare_prompt(from.new), code);
            secondary(ui, wording::PAIRING_WAIT);
            if full_button(ui, "Decline").clicked()
                && let Some(current) = {
                    let mut view = node.view.lock().unwrap();
                    view.pairing.take_if(|pairing| pairing.code == code)
                }
            {
                let _ = current.decline.send(());
            }
        });
    }

    fn incoming_card(&mut self, ui: &mut egui::Ui, request: Incoming, selecting_destination: bool) {
        let node = self.core.node.clone();
        let Incoming {
            replacement,
            name,
            files,
            size,
            from,
            code,
        } = request;
        card(ui, |ui| {
            ui.label(bold(wording::request_title(&from, files.len().max(1)), 17.));
            if files.is_empty() {
                file_size_row(ui, &name, size);
            } else {
                if replacement {
                    ui.colored_label(AMBER, &name);
                }
                for file in &files {
                    file_size_row(ui, &file.name, file.size);
                }
            }
            secondary(ui, format!("{} in total", size_label(size)));
            ui.separator();
            if node.trusted(from.id) {
                ui.colored_label(GREEN, "Remembered device");
            } else {
                comparison(ui, wording::compare_prompt(true), &code);
                checkbox(ui, &mut self.remember, "Codes match, remember it");
            }
            ui.columns(2, |columns| {
                let decline = columns[0]
                    .add_enabled_ui(!selecting_destination, |ui| full_button(ui, "Decline"))
                    .inner;
                let accept = primary_button(&mut columns[1], "Accept", !selecting_destination);
                if decline.clicked() {
                    self.remember = false;
                    if let Some(request) = node.view.lock().unwrap().request.take() {
                        let _ = request.answer.send(None);
                    }
                }
                if accept.clicked() {
                    if self.remember
                        && let Err(error) = node.remember(&from)
                    {
                        platform::report_error(&node, error.to_string());
                        return;
                    }
                    self.remember = false;
                    node.view.lock().unwrap().selecting_destination = true;
                    platform::destination(&name, &code, !files.is_empty(), &node);
                }
            });
        });
    }

    fn receive_card(&mut self, ui: &mut egui::Ui, ad: &str) {
        let node = self.core.node.clone();
        let mut on = node.receiving.load(Ordering::Acquire);
        card(ui, |ui| {
            if receive_switch(ui, on).clicked() {
                on = !on;
                node.receiving.store(on, Ordering::Release);
                node.view.lock().unwrap().advertisement =
                    if on { "Advertising…" } else { "" }.into();
                if let Some(discovery) = &self.core.discovery
                    && let Err(error) = discovery.advertise(on)
                {
                    platform::report_error(&node, error.to_string());
                }
            }
        });
        if ad.starts_with("Advertisement failed") || ad.starts_with("Could not stop") {
            ui.colored_label(AMBER, ad);
        }
        if !on {
            return;
        }
        let address = platform::pairing_addr(&node);
        let invitation = invitation(&address, node.own_name().as_deref());
        if self
            .invitation_qr
            .as_ref()
            .is_none_or(|(link, _)| *link != invitation)
        {
            self.invitation_qr = qrcode::QrCode::new(&invitation)
                .ok()
                .map(|qr| (invitation.clone(), qr));
        }
        let local_address = address.ip_addrs().min_by_key(|address| match address.ip() {
            std::net::IpAddr::V4(ip) if ip.is_private() => 0,
            std::net::IpAddr::V4(_) => 1,
            std::net::IpAddr::V6(_) => 2,
        });
        card(ui, |ui| {
            ui.vertical_centered(|ui| {
                if let Some((_, qr)) = &self.invitation_qr {
                    show_qr(ui, qr);
                } else {
                    secondary(ui, "Invitation QR unavailable");
                }
                if let Some(name) = &self.device_name {
                    ui.label(bold(name, 16.));
                }
                if let Some(address) = local_address {
                    secondary(ui, address.to_string());
                }
            });
            ui.columns(2, |columns| {
                let (label, text) = local_address.map_or_else(
                    || ("Copy invite", invitation.clone()),
                    |address| ("Copy address", address.to_string()),
                );
                if full_button(&mut columns[0], label).clicked() {
                    platform::copy_invitation(&node, &text);
                }
                if full_button(&mut columns[1], "Share invite").clicked() {
                    platform::share_invitation(&node, &invitation);
                }
            });
        });
    }

    fn forget_recipient(&mut self) {
        self.recipient = None;
        self.resolved = None;
        self.target.clear();
        self.tab = Tab::Send;
    }

    fn transfer_card(&mut self, ui: &mut egui::Ui, activity: &Activity) {
        let node = self.core.node.clone();
        // The result card already offers to start its own batch again.
        let offered = activity
            .current
            .as_ref()
            .filter(|transfer| wording::retry(transfer).is_some())
            .and_then(|transfer| match &transfer.retry {
                Some(Job::Resume(id)) => Some(id),
                _ => None,
            });
        let resumable: Vec<_> = activity
            .resumable
            .iter()
            .filter(|(id, _)| Some(id) != offered)
            .cloned()
            .collect();
        if activity.current.is_none() && resumable.is_empty() && activity.completed.is_none() {
            secondary(ui, "No transfers yet");
            return;
        }
        if let Some(transfer) = &activity.current {
            card(ui, |ui| self.current_transfer(ui, activity, transfer));
        }
        crate::batch_actions(ui, &self.core.rt, &node, &resumable);
        if let Some(path) = &activity.completed {
            card(ui, |ui| {
                ui.label(bold("Last received file", 15.));
                if let Some((_, Some(name))) = &self.completed_file {
                    ui.label(bold(name, 16.));
                }
                if full_button(ui, "Open file").clicked()
                    && let Err(error) = platform::open(path)
                {
                    platform::report_error(&node, error.to_string());
                }
            });
        }
    }

    fn current_transfer(&mut self, ui: &mut egui::Ui, activity: &Activity, transfer: &Transfer) {
        let node = self.core.node.clone();
        let (color, icon) = match wording::tone(transfer) {
            Tone::Good => (GREEN, "\u{f00c}  "),
            Tone::Attention => (AMBER, "\u{f071}  "),
            Tone::Active => (CYAN, ""),
        };
        let title = ui.add(
            egui::Label::new(bold(format!("{icon}{}", wording::title(transfer)), 18.).color(color))
                .wrap(),
        );
        name(&title, egui::WidgetType::Label, &wording::title(transfer));
        ui.add(egui::Label::new(bold(wording::subject(transfer), 16.)).wrap());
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
                    .fill(BLUE)
                    .desired_height(8.),
            );
            name_progress(&bar, fraction);
            secondary(ui, wording::bytes(transfer));
            if let Some(left) = transfer.time_left() {
                secondary(ui, wording::time_left(left));
            }
        }
        if let Some(detail) = wording::detail(transfer) {
            secondary(ui, detail);
        }
        for (number, hint) in wording::hints(transfer).iter().enumerate() {
            ui.label(format!("{}  {hint}", number + 1));
        }
        if !transfer.phase.ended() {
            if !activity.code.is_empty() {
                comparison(ui, "Compare on both devices", &activity.code);
                if activity.verify_sender {
                    ui.horizontal_wrapped(|ui| {
                        for (label, confirmed) in [("Codes match", true), ("Cancel", false)] {
                            if ui.button(label).clicked()
                                && let Some(answer) = node.view.lock().unwrap().verify_sender.take()
                            {
                                let _ = answer.send(confirmed);
                            }
                        }
                    });
                } else if let Some((target, name)) = &activity.trust_target
                    && !node.trusted(target.id)
                    && ui.button("Codes match · remember this device").clicked()
                    && let Err(error) = node.remember_route(target, name.as_deref())
                {
                    platform::report_error(&node, error.to_string());
                }
            }
            if transfer.phase == Phase::Paused
                && full_button(ui, "Continue on mobile data").clicked()
            {
                node.allow_meter();
            }
            let label = match transfer.direction {
                Direction::Send => "Stop sending",
                Direction::Receive => "Stop receiving",
            };
            if full_button(ui, label).clicked() {
                node.stop();
            }
            return;
        }
        if transfer.direction == Direction::Receive || node.slot.available_permits() == 0 {
            return;
        }
        if let (Some(label), Some(job)) = (wording::retry(transfer), &transfer.retry)
            && primary_button(ui, label, true).clicked()
        {
            node.spawn(self.core.rt.handle(), job.clone());
        }
        match &transfer.phase {
            Phase::Saved => {
                if primary_button(ui, "Send more files", true).clicked() {
                    self.forget_recipient();
                }
            }
            Phase::Failed(Failure::Unreachable) => {
                if full_button(ui, "Choose another device").clicked() {
                    self.forget_recipient();
                }
            }
            _ => {
                if full_button(ui, "Back to Send").clicked() {
                    self.tab = Tab::Send;
                }
            }
        }
    }

    fn connect_page(&mut self, ui: &mut egui::Ui) {
        let node = self.core.node.clone();
        card(ui, |ui| {
            let address = if self.draft.is_empty() {
                RichText::new("Address or invitation").color(MUTED)
            } else {
                RichText::new(&self.draft).color(TEXT)
            };
            let button = egui::Button::new(address).fill(CHROME);
            // A pasted invitation is too long to show whole, but the placeholder must stay readable
            // at large font sizes.
            let button = if self.draft.is_empty() {
                button.wrap()
            } else {
                button.truncate()
            };
            if ui.add_sized([ui.available_width(), 48.], button).clicked() {
                platform::edit_target(&node, &self.draft);
            }
            let resolving = self.resolving.is_some();
            if primary_button(
                ui,
                if resolving {
                    "Connecting…"
                } else {
                    "Connect"
                },
                !resolving && !self.draft.trim().is_empty(),
            )
            .clicked()
            {
                let (sender, receiver) = mpsc::channel();
                let input = self.draft.trim().to_owned();
                self.connect_error = None;
                self.resolving = Some(receiver);
                let node = node.clone();
                self.core.rt.spawn(async move {
                    let result = resolve_named(&input).await.map(|(address, claimed)| {
                        let compare_code = input.parse::<SocketAddr>().is_ok();
                        let typed = compare_code.then_some(input.as_str());
                        let (label, name) = node.connection(address.id, claimed.as_deref(), typed);
                        Connection {
                            address,
                            label,
                            name,
                            compare_code,
                        }
                    });
                    let _ = sender.send(result);
                });
            }
            if let Some(error) = &self.connect_error {
                ui.colored_label(AMBER, error);
            }
        });
        if full_button(ui, "Scan QR").clicked() {
            platform::scan(&node);
        }
    }

    fn poll_connection(&mut self) {
        let Some(receiver) = &self.resolving else {
            return;
        };
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!("Connection attempt stopped")),
        };
        self.resolving = None;
        match result {
            Ok(connection) => {
                self.recipient = Some(connection.label.clone());
                self.resolved = Some(connection);
                if self.tab == Tab::Connect {
                    self.tab = Tab::Send;
                    self.connect_from_send = false;
                }
            }
            Err(_) => {
                let message = if self.draft.trim().parse::<SocketAddr>().is_ok() {
                    "Could not reach device. Check its address and receiving setting."
                } else {
                    "Enter an IP:port or a valid invitation."
                };
                self.connect_error = Some(message.into());
            }
        }
    }
}

fn follow_font_size(ctx: &egui::Context) {
    let body = egui::FontId::monospace(platform::sp(15.));
    if ctx.style().text_styles.get(&egui::TextStyle::Body) != Some(&body) {
        ctx.style_mut(|style| {
            for text_style in [egui::TextStyle::Body, egui::TextStyle::Button] {
                style.text_styles.insert(text_style, body.clone());
            }
        });
    }
}

fn bold(label: impl Into<String>, size: f32) -> RichText {
    RichText::new(label).font(egui::FontId::new(
        platform::sp(size),
        egui::FontFamily::Name(BOLD.into()),
    ))
}

fn secondary(ui: &mut egui::Ui, label: impl Into<String>) {
    ui.label(RichText::new(label).color(MUTED).size(platform::sp(13.)));
}

fn nav_columns(ui: &egui::Ui) -> usize {
    let font = egui::FontId::monospace(platform::sp(12.));
    let widest = ui.fonts(|fonts| {
        Tab::ALL
            .into_iter()
            .map(|tab| {
                fonts
                    .layout_no_wrap(tab.label().into(), font.clone(), TEXT)
                    .size()
                    .x
            })
            .fold(0., f32::max)
    });
    let spacing = ui.spacing().item_spacing.x;
    if (widest + spacing) * Tab::ALL.len() as f32 <= ui.available_width() {
        Tab::ALL.len()
    } else {
        2
    }
}

fn comparison(ui: &mut egui::Ui, prompt: &str, code: &str) {
    secondary(ui, prompt);
    ui.label(bold(wording::code(code), 24.).color(CYAN));
}

fn file_size_row(ui: &mut egui::Ui, name: &str, size: u64) {
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            secondary(ui, size_label(size));
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(name).wrap());
            });
        });
    });
}

fn nav_button(ui: &mut egui::Ui, tab: Tab, selected: bool, pending: bool) -> egui::Response {
    let width = ui.available_width();
    let color = if selected { CHROME } else { TEXT };
    let mut button = egui::Button::selectable(selected, "").corner_radius(11);
    if selected {
        button = button.fill(BLUE).stroke(egui::Stroke::NONE);
    }
    let (icon_size, label_size) = (platform::sp(18.), platform::sp(12.));
    let height = (icon_size + label_size + 22.).max(52.);
    let response = ui.add_sized([width, height], button);
    name_selected(&response, selected, tab.label());
    let center = response.rect.center();
    ui.painter().text(
        center - egui::vec2(0., label_size * 0.75),
        egui::Align2::CENTER_CENTER,
        tab.icon(),
        egui::FontId::monospace(icon_size),
        color,
    );
    ui.painter().text(
        center + egui::vec2(0., icon_size * 0.6),
        egui::Align2::CENTER_CENTER,
        tab.label(),
        egui::FontId::monospace(label_size),
        color,
    );
    if pending {
        ui.painter().circle_filled(
            response.rect.center_top() + egui::vec2(15., 11.),
            3.,
            if selected { CHROME } else { CYAN },
        );
    }
    response
}

fn discovery_radar(ui: &mut egui::Ui, elapsed: f64) {
    const PERIOD: f64 = 2.8;
    const REST_ANGLE: f32 = -TAU / 4.;
    const TRAIL: f32 = TAU / 5.;
    const SEGMENTS: usize = 16;
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(60.), egui::Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let painter = ui.painter();
    let center = rect.center();
    let radius = 27.;
    for ratio in [0.35, 0.67, 1.] {
        let color = CYAN.gamma_multiply(if ratio == 1. { 0.30 } else { 0.18 });
        painter.circle_stroke(center, radius * ratio, egui::Stroke::new(1.0_f32, color));
    }
    let crosshair = egui::Stroke::new(1.0_f32, CYAN.gamma_multiply(0.12));
    painter.hline(center.x - radius..=center.x + radius, center.y, crosshair);
    painter.vline(center.x, center.y - radius..=center.y + radius, crosshair);

    let angle = if platform::animations_enabled() {
        ui.ctx().request_repaint_after(Duration::from_millis(34));
        REST_ANGLE + TAU * (elapsed / PERIOD).fract() as f32
    } else {
        REST_ANGLE
    };
    let tip = |angle| center + egui::Vec2::angled(angle) * radius;
    let mut sweep = egui::Mesh::default();
    sweep.colored_vertex(center, CYAN.gamma_multiply(0.05));
    for segment in 0..=SEGMENTS {
        let fraction = segment as f32 / SEGMENTS as f32;
        sweep.colored_vertex(
            tip(angle - TRAIL * (1. - fraction)),
            CYAN.gamma_multiply(0.19 * fraction * fraction),
        );
        if segment > 0 {
            sweep.add_triangle(0, segment as u32, segment as u32 + 1);
        }
    }
    painter.add(egui::Shape::mesh(sweep));
    painter.line_segment(
        [center, tip(angle)],
        egui::Stroke::new(1.0_f32, CYAN.gamma_multiply(0.72)),
    );
    painter.circle_filled(center, 2., CYAN);
}

fn receive_switch(ui: &mut egui::Ui, on: bool) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 48.), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Checkbox,
            ui.is_enabled(),
            on,
            "Discoverable",
        )
    });
    let visuals = ui.style().interact(&response);
    let track = egui::Rect::from_center_size(
        rect.right_center() - egui::vec2(21., 0.),
        egui::vec2(42., 24.),
    );
    ui.painter().text(
        rect.left_center(),
        egui::Align2::LEFT_CENTER,
        "Discoverable",
        egui::FontId::monospace(platform::sp(15.)),
        TEXT,
    );
    let target = on ^ response.clicked();
    ui.painter().rect(
        track,
        12,
        if target { BLUE } else { CONTROL },
        visuals.bg_stroke,
        egui::StrokeKind::Inside,
    );
    let position = if platform::animations_enabled() {
        ui.ctx().animate_bool_with_time(response.id, target, 0.16)
    } else if target {
        1.
    } else {
        0.
    };
    let offset = egui::lerp(-9. ..=9., position);
    ui.painter()
        .circle_filled(track.center() + egui::vec2(offset, 0.), 8., TEXT);
    response
}

fn show_qr(ui: &mut egui::Ui, qr: &qrcode::QrCode) {
    let side = qr.width() + 8;
    let pixels_per_point = ui.ctx().pixels_per_point();
    let module_pixels = (ui.available_width().min(184.) * pixels_per_point / side as f32).floor();
    if module_pixels < 1. {
        secondary(ui, "Invitation QR unavailable");
        return;
    }
    let scale = module_pixels / pixels_per_point;
    let (rect, image) =
        ui.allocate_exact_size(egui::Vec2::splat(side as f32 * scale), egui::Sense::hover());
    name(&image, egui::WidgetType::Image, "Invitation QR code");
    let origin = (rect.min.to_vec2() * pixels_per_point).round() / pixels_per_point;
    let rect = egui::Rect::from_min_size(origin.to_pos2(), rect.size());
    let p = ui.painter();
    p.rect_filled(rect, 0, Color32::WHITE);
    for y in 0..qr.width() {
        for x in 0..qr.width() {
            if qr[(x, y)] == qrcode::Color::Dark {
                let pos = rect.min + egui::vec2((x + 4) as f32 * scale, (y + 4) as f32 * scale);
                p.rect_filled(
                    egui::Rect::from_min_size(pos, egui::Vec2::splat(scale)),
                    0,
                    Color32::BLACK,
                );
            }
        }
    }
}

fn card(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(PANEL)
        .stroke(egui::Stroke::new(1.0_f32, BORDER))
        .corner_radius(12)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            content(ui);
        });
}

fn peer_button(ui: &mut egui::Ui, selected: bool, label: &str) -> egui::Response {
    let mut button = egui::Button::selectable(selected, label).wrap();
    if selected {
        button = button
            .fill(CONTROL)
            .stroke(egui::Stroke::new(1.0_f32, CYAN));
    }
    ui.add_sized([ui.available_width(), 48.], button)
}

fn full_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.add_sized([ui.available_width(), 48.], egui::Button::new(label))
}

fn primary_button(ui: &mut egui::Ui, label: impl Into<String>, enabled: bool) -> egui::Response {
    let width = ui.available_width();
    ui.add_enabled_ui(enabled, |ui| {
        let text_color = if enabled { BACKGROUND } else { MUTED };
        let button = egui::Button::new(bold(label, 15.).color(text_color))
            .fill(if enabled { BLUE } else { PANEL })
            .stroke(egui::Stroke::NONE);
        ui.add_sized([width, 48.], button)
    })
    .inner
}
