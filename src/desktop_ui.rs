use crate::{
    AppCore,
    appearance::{paint_logo, size_label},
    engine::{Engine, SelectedFile, View, invite, resolve},
    platform,
};
use eframe::egui::{
    self, Button, Color32, FontData, FontFamily, FontId, Frame, Margin, RichText, Stroke, Vec2,
};
use iroh::{EndpointAddr, EndpointId};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};
use tokio::sync::oneshot;

const CANVAS: Color32 = Color32::from_rgb(24, 26, 38);
const RAIL: Color32 = Color32::from_rgb(21, 23, 34);
const PANEL: Color32 = Color32::from_rgb(32, 35, 50);
const CONTROL: Color32 = Color32::from_rgb(40, 44, 60);
const BORDER: Color32 = Color32::from_rgb(55, 61, 82);
const TEXT: Color32 = Color32::from_rgb(215, 223, 249);
const MUTED: Color32 = Color32::from_rgb(171, 179, 205);
const PRIMARY: Color32 = Color32::from_rgb(139, 173, 255);
const FOCUS: Color32 = Color32::from_rgb(125, 207, 255);
const SELECTED: Color32 = Color32::from_rgb(37, 51, 75);
const GREEN: Color32 = Color32::from_rgb(158, 206, 173);
const AMBER: Color32 = Color32::from_rgb(224, 175, 104);
const RED: Color32 = Color32::from_rgb(249, 151, 161);
const GAP: f32 = 16.;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Send,
    Receive,
    Transfers,
    Settings,
}

impl Page {
    const ALL: [Self; 4] = [Self::Send, Self::Receive, Self::Transfers, Self::Settings];

    fn title(self) -> &'static str {
        match self {
            Self::Send => "Send",
            Self::Receive => "Receive",
            Self::Transfers => "Transfers",
            Self::Settings => "Settings",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Send => "\u{f1d8}",
            Self::Receive => "\u{f019}",
            Self::Transfers => "\u{f0ec}",
            Self::Settings => "\u{f013}",
        }
    }
}

enum Recipient {
    Nearby(EndpointAddr),
    Remembered(String),
    Manual { addr: EndpointAddr, verify: bool },
}

impl Recipient {
    fn id(&self) -> Option<EndpointId> {
        match self {
            Self::Nearby(addr) | Self::Manual { addr, .. } => Some(addr.id),
            Self::Remembered(_) => None,
        }
    }
}

type ConnectionResult = (EndpointAddr, bool);

#[derive(Default)]
struct Connect {
    input: String,
    error: Option<String>,
    pending: Option<oneshot::Receiver<anyhow::Result<ConnectionResult>>>,
    return_focus: Option<egui::Id>,
    shown: bool,
}

pub(crate) struct App {
    core: Arc<AppCore>,
    page: Page,
    recipient: Option<Recipient>,
    selected_name: String,
    connect: Option<Connect>,
    remember_sender: bool,
    request_peer: Option<EndpointId>,
    qr: Option<(String, egui::TextureHandle)>,
    copied_until: Option<Instant>,
    hostname: String,
    drop_worker: Option<std::thread::JoinHandle<()>>,
    file_dialog: Option<std::thread::JoinHandle<()>>,
}

impl App {
    pub(crate) fn new(core: Arc<AppCore>, ctx: &egui::Context) -> Self {
        configure_style(ctx);
        Self {
            core,
            page: Page::Send,
            recipient: None,
            selected_name: String::new(),
            connect: None,
            remember_sender: false,
            request_peer: None,
            qr: None,
            copied_until: None,
            hostname: platform::device_name(),
            drop_worker: None,
            file_dialog: None,
        }
    }

    fn navigate(&mut self, ui: &mut egui::Ui, compact: bool) {
        for page in Page::ALL {
            let selected = self.page == page;
            let label = if compact {
                format!("{}\n{}", page.icon(), page.title())
            } else {
                format!("{}  {}", page.icon(), page.title())
            };
            let width = if compact {
                (ui.max_rect().width() - ui.spacing().item_spacing.x * 3.) / 4.
            } else {
                ui.available_width()
            };
            let label = RichText::new(label)
                .size(if compact { 11. } else { 13. })
                .color(if selected { FOCUS } else { MUTED });
            let button = if compact {
                Button::selectable(selected, label)
            } else {
                Button::selectable(selected, (label, egui::Atom::grow()))
            };
            if ui
                .add_sized([width, if compact { 46. } else { 42. }], button)
                .clicked()
            {
                self.page = page;
            }
        }
    }

    fn send_page(&mut self, ui: &mut egui::Ui, state: &DesktopView, node: &Arc<Engine>) {
        let hovered = ui.input(|input| !input.raw.hovered_files.is_empty());
        let width = ui.available_width();
        if width >= 490. {
            ui.horizontal_top(|ui| {
                let file_width = (width - GAP) * 0.56;
                ui.allocate_ui_with_layout(
                    Vec2::new(file_width, 0.),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| self.file_card(ui, file_width, state, node, hovered),
                );
                let recipient_width = width - file_width - GAP;
                ui.allocate_ui_with_layout(
                    Vec2::new(recipient_width, 0.),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| self.recipient_card(ui, recipient_width, state, node),
                );
            });
        } else {
            self.file_card(ui, width, state, node, hovered);
            self.recipient_card(ui, width, state, node);
        }

        card(ui, width, PANEL, BORDER, |ui| {
            heading(ui, "Nearby devices");
            if state.peers.is_empty() {
                muted(
                    ui,
                    "No nearby devices. Enable receiving on the other device.",
                );
            }
            for peer in &state.peers {
                let selected =
                    self.recipient.as_ref().and_then(Recipient::id) == Some(peer.addr.id);
                if device_row(ui, &peer.name, selected).clicked() {
                    self.recipient = Some(Recipient::Nearby(peer.addr.clone()));
                    self.selected_name.clone_from(&peer.name);
                }
            }

            match node.remembered_routes() {
                Ok(routes) if !routes.is_empty() => {
                    ui.collapsing("Remembered devices", |ui| {
                        for (id, route) in routes {
                            let label = format!("Device {}", id.chars().take(12).collect::<String>());
                            let selected = matches!(&self.recipient, Some(Recipient::Remembered(current)) if *current == route);
                            if device_row(ui, &label, selected).clicked() {
                                self.recipient = Some(Recipient::Remembered(route));
                                self.selected_name = label;
                            }
                        }
                    });
                }
                Ok(_) => {}
                Err(error) => {
                    ui.colored_label(RED, format!("Could not load remembered devices: {error}"));
                }
            }
        });
    }

    fn file_card(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        state: &DesktopView,
        node: &Arc<Engine>,
        hovered: bool,
    ) {
        let fill = if hovered {
            SELECTED
        } else {
            Color32::from_rgb(38, 49, 74)
        };
        card(
            ui,
            width,
            fill,
            if hovered { FOCUS } else { BORDER },
            |ui| {
                ui.set_min_height(if compact_window(ui.ctx()) { 96. } else { 154. });
                paint_contours(ui);
                heading(ui, "Choose files");
                if state.files.is_empty() {
                    muted(ui, "Drop files here or browse your device.");
                } else {
                    let total = state
                        .files
                        .iter()
                        .fold(0u64, |total, file| total.saturating_add(file.size));
                    muted(
                        ui,
                        format!("{} selected · {}", state.files.len(), size_label(total)),
                    );
                    for file in &state.files {
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .button("Remove")
                                .on_hover_text(file.path.display().to_string())
                                .clicked()
                            {
                                node.view.lock().unwrap().remove_file(&file.path);
                            }
                            file_name(ui, &file.path);
                        });
                    }
                }
                let label = if state.files.is_empty() {
                    "Browse files…"
                } else {
                    "Add files…"
                };
                if ui
                    .add_enabled(self.file_dialog.is_none(), primary(label))
                    .clicked()
                {
                    self.file_dialog = Some(platform::pick_file(node));
                }
                if !state.selection_notice.is_empty() {
                    ui.colored_label(AMBER, &state.selection_notice);
                }
            },
        );
    }

    fn recipient_card(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        state: &DesktopView,
        node: &Arc<Engine>,
    ) {
        card(ui, width, PANEL, BORDER, |ui| {
            ui.set_min_height(if compact_window(ui.ctx()) { 96. } else { 154. });
            heading(ui, "Send to");
            let nearby_available = match &self.recipient {
                Some(Recipient::Nearby(addr)) => {
                    state.peers.iter().any(|peer| peer.addr.id == addr.id)
                }
                _ => true,
            };
            if self.recipient.is_some() {
                ui.add(egui::Label::new(bold(&self.selected_name, 14.)).wrap());
                muted(
                    ui,
                    if nearby_available {
                        "Selected device"
                    } else {
                        "Device no longer nearby"
                    },
                );
            } else {
                muted(ui, "Select a nearby device.");
            }
            let connect = ui.button("Enter invitation…");
            if connect.clicked() {
                self.connect = Some(Connect {
                    return_focus: Some(connect.id),
                    ..Default::default()
                });
            }
            let ready = !state.files.is_empty()
                && self.recipient.is_some()
                && nearby_available
                && !state.busy
                && self.drop_worker.is_none()
                && self.file_dialog.is_none();
            let label = if state.files.len() == 1 {
                "Send file"
            } else {
                "Send files"
            };
            if ui.add_enabled(ready, primary(label)).clicked()
                && let Some(recipient) = &self.recipient
            {
                let (addr, route, verify) = match recipient {
                    Recipient::Nearby(addr) => (
                        state
                            .peers
                            .iter()
                            .find(|peer| peer.addr.id == addr.id)
                            .map(|peer| peer.addr.clone()),
                        None,
                        false,
                    ),
                    Recipient::Remembered(route) => (None, Some(route.clone()), false),
                    Recipient::Manual { addr, verify } => (Some(addr.clone()), None, *verify),
                };
                let paths = state.files.iter().map(|file| file.path.clone()).collect();
                let node = node.clone();
                node.note("Preparing to send");
                self.core.rt.spawn(async move {
                    let result = async {
                        let addr = match (addr, route) {
                            (Some(addr), _) => addr,
                            (_, Some(route)) => resolve(&route).await?,
                            _ => anyhow::bail!("Select a device to send this file"),
                        };
                        node.send_selection(addr, paths, verify).await
                    }
                    .await;
                    if let Err(error) = result {
                        node.note(format!("{error:#}"));
                    }
                });
                self.page = Page::Transfers;
            }
            if state.busy {
                muted(ui, "A transfer is already in progress.");
            }
        });
    }

    fn receive_page(&mut self, ui: &mut egui::Ui, state: &DesktopView, node: &Arc<Engine>) {
        let mut receiving = node.receiving.load(Ordering::Acquire);
        card(ui, ui.available_width(), PANEL, BORDER, |ui| {
            heading(
                ui,
                if receiving {
                    "Ready to receive"
                } else {
                    "Receiving is off"
                },
            );
            if receiving {
                let color = match state.ad.as_str() {
                    "Discoverable nearby" => GREEN,
                    "Starting nearby discovery…" | "" => MUTED,
                    _ => AMBER,
                };
                ui.colored_label(color, &state.ad);
                if color == AMBER {
                    muted(ui, "Share an invitation to connect directly.");
                }
            } else {
                muted(
                    ui,
                    "Enable receiving to let nearby devices send you a file.",
                );
            }
            let label = if receiving {
                "Disable receiving"
            } else {
                "Enable receiving"
            };
            if ui
                .add(if receiving {
                    Button::new(label)
                } else {
                    primary(label)
                })
                .clicked()
            {
                receiving = !receiving;
                node.receiving.store(receiving, Ordering::Release);
                node.view.lock().unwrap().advertisement = if receiving {
                    "Starting nearby discovery…"
                } else {
                    "Receiving off"
                }
                .into();
                let discovery = self.core.discovery.as_ref();
                if let Some(discovery) = discovery {
                    if let Err(error) = discovery.advertise(receiving) {
                        node.view.lock().unwrap().advertisement =
                            format!("Nearby discovery: {error}");
                    }
                } else if receiving {
                    node.view.lock().unwrap().advertisement = "Nearby discovery unavailable".into();
                }
            }
        });
        if receiving && state.request.is_none() {
            self.invitation_card(ui, node);
        }
        card(ui, ui.available_width(), PANEL, BORDER, |ui| {
            heading(ui, "Incoming requests");
            if let Some(request) = &state.request {
                self.incoming(ui, request, self.file_dialog.is_some(), node);
            } else {
                muted(ui, "No pending requests.");
            }
        });
        if receiving && state.request.is_some() {
            self.invitation_card(ui, node);
        }
    }

    fn invitation_card(&mut self, ui: &mut egui::Ui, node: &Engine) {
        let addr = platform::pairing_addr(node);
        card(ui, ui.available_width(), PANEL, BORDER, |ui| {
            heading(ui, "Invitation");
            if addr.is_empty() {
                muted(
                    ui,
                    "No address is available yet. Check your network connection.",
                );
                return;
            }
            let token = invite(&addr);
            if self
                .qr
                .as_ref()
                .is_none_or(|(previous, _)| *previous != token)
            {
                self.qr = make_qr(ui.ctx(), &token).map(|texture| (token.clone(), texture));
            }
            ui.horizontal_wrapped(|ui| {
                if let Some((_, texture)) = &self.qr {
                    let size = texture.size_vec2();
                    let scale = (180. / size.x).floor().max(1.);
                    ui.add(
                        egui::Image::new(texture)
                            .fit_to_exact_size(size * scale)
                            .alt_text("Invitation QR code"),
                    );
                }
                ui.vertical(|ui| {
                    muted(ui, "Scan with AeroFile on Android or copy the invitation.");
                    let copied = self
                        .copied_until
                        .is_some_and(|until| Instant::now() < until);
                    if ui
                        .button(if copied {
                            "Invitation copied"
                        } else {
                            "Copy invitation"
                        })
                        .clicked()
                    {
                        ui.ctx().copy_text(token);
                        self.copied_until = Some(Instant::now() + Duration::from_secs(2));
                    }
                    for ip in addr.ip_addrs() {
                        ui.add(egui::Label::new(RichText::new(ip.to_string()).color(MUTED)).wrap());
                    }
                });
            });
        });
    }

    fn incoming(
        &mut self,
        ui: &mut egui::Ui,
        request: &Incoming,
        choosing: bool,
        node: &Arc<Engine>,
    ) {
        ui.add(egui::Label::new(bold(&request.name, 16.)).wrap());
        for file in &request.files {
            muted(ui, format!("{} · {}", file.name, size_label(file.size)));
        }
        let sender = request.peer.to_string();
        muted(
            ui,
            format!("From {} · {}", &sender[..12], size_label(request.size)),
        );
        if node.trusted(request.peer) {
            ui.colored_label(GREEN, "Remembered device");
        } else {
            ui.label(format!("Compare on both devices   {}", request.code));
            ui.checkbox(
                &mut self.remember_sender,
                "Codes match · remember this device",
            );
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!choosing, primary("Accept and save…"))
                .clicked()
            {
                if self.remember_sender
                    && let Err(error) = node.remember(request.peer)
                {
                    node.note(error.to_string());
                    return;
                }
                self.remember_sender = false;
                self.file_dialog = platform::destination(&request.name, &request.code, node);
                if self.file_dialog.is_some() {
                    self.page = Page::Transfers;
                }
            }
            if ui.add_enabled(!choosing, Button::new("Decline")).clicked() {
                self.remember_sender = false;
                if let Some(request) = node.view.lock().unwrap().request.take() {
                    let _ = request.answer.send(None);
                }
            }
        });
    }

    fn transfers_page(&self, ui: &mut egui::Ui, state: &DesktopView, node: &Arc<Engine>) {
        crate::batch_actions(ui, &self.core.rt, node, &state.resumable);
        card(ui, ui.available_width(), PANEL, BORDER, |ui| {
            heading(ui, "Transfer activity");
            if state.notice.is_empty() {
                muted(ui, "No transfer activity in this session.");
            } else {
                let color = match state.notice.as_str() {
                    "Received and verified" | "Recipient saved and verified the file" => GREEN,
                    "Paused on metered data" | "Recipient declined" => AMBER,
                    "Preparing to send"
                    | "Preparing file"
                    | "Connecting to recipient"
                    | "Waiting for recipient to accept and save"
                    | "Receiving"
                    | "Sending"
                    | "Transferring" => TEXT,
                    _ => RED,
                };
                ui.colored_label(color, &state.notice);
            }
            if let Some((done, total)) = state.progress {
                let fraction = (done as f32 / total.max(1) as f32).clamp(0., 1.);
                ui.add(egui::ProgressBar::new(fraction).fill(PRIMARY));
                muted(
                    ui,
                    format!(
                        "{} / {} · {:.0}%",
                        size_label(done),
                        size_label(total),
                        fraction * 100.
                    ),
                );
            }
            if state.paused && ui.button("Continue on mobile data").clicked() {
                node.allow_meter();
            }
            if !state.code.is_empty() {
                ui.separator();
                ui.label(format!("Compare on both devices   {}", state.code));
                if state.verify_sender {
                    ui.horizontal_wrapped(|ui| {
                        for (label, confirmed) in [("Codes match", true), ("Cancel", false)] {
                            if ui.button(label).clicked()
                                && let Some(answer) = node.view.lock().unwrap().verify_sender.take()
                            {
                                let _ = answer.send(confirmed);
                            }
                        }
                    });
                } else if let Some(target) = &state.trust_target
                    && !node.trusted(target.id)
                    && ui.button("Codes match · remember this device").clicked()
                    && let Err(error) = node.remember_route(target)
                {
                    node.note(error.to_string());
                }
            }
        });
        card(ui, ui.available_width(), PANEL, BORDER, |ui| {
            heading(ui, "Last received file");
            if let Some(path) = &state.completed {
                file_name(ui, path);
                if ui.button("Open received file").clicked() {
                    if path.is_file() {
                        if let Err(error) = platform::open(path) {
                            node.note(format!("Could not open the received file: {error}"));
                        }
                    } else {
                        node.note("The received file is no longer at its saved location.");
                    }
                }
            } else {
                muted(ui, "Verified files you receive can be opened here.");
            }
        });
    }

    fn settings_page(&self, ui: &mut egui::Ui) {
        card(ui, ui.available_width(), PANEL, BORDER, |ui| {
            heading(ui, "Device identity");
            muted(ui, "Visible device name");
            ui.label(bold(&self.hostname, 15.));
        });
        card(ui, ui.available_width(), PANEL, BORDER, |ui| {
            heading(ui, "Appearance");
            ui.label("Tokyo Night");
            muted(ui, "JetBrains Mono Nerd Font");
        });
    }

    fn connect_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut connect) = self.connect.take() else {
            return;
        };
        if let Some(pending) = &mut connect.pending {
            match pending.try_recv() {
                Ok(Ok((addr, verify))) => {
                    self.selected_name = if verify {
                        connect.input.trim().to_owned()
                    } else {
                        format!("Device {}", &addr.id.to_string()[..12])
                    };
                    self.recipient = Some(Recipient::Manual { addr, verify });
                    restore_focus(ctx, connect.return_focus);
                    return;
                }
                Ok(Err(error)) => {
                    connect.error = Some(format!("Could not connect: {error:#}"));
                    connect.pending = None;
                    connect.shown = false;
                }
                Err(oneshot::error::TryRecvError::Closed) => {
                    connect.error = Some("Connection check stopped. Try again.".into());
                    connect.pending = None;
                    connect.shown = false;
                }
                Err(oneshot::error::TryRecvError::Empty) => {}
            }
        }
        let mut cancel = false;
        let frame = Frame::new()
            .fill(PANEL)
            .stroke(Stroke::new(1.0_f32, BORDER))
            .corner_radius(14)
            .inner_margin(Margin::same(18));
        let modal = egui::Modal::new(egui::Id::new("desktop_connect"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width((ctx.screen_rect().width() - 86.).min(430.));
                heading(ui, "Connect to a device");
                let label = ui.label("Address or invitation");
                let input_id = ui.id().with("address");
                let input = ui
                    .add_enabled(
                        connect.pending.is_none(),
                        egui::TextEdit::singleline(&mut connect.input)
                            .id(input_id)
                            .hint_text("IP:port or aerofile:// invitation")
                            .desired_width(f32::INFINITY),
                    )
                    .labelled_by(label.id);
                if !connect.shown {
                    input.request_focus();
                    connect.shown = true;
                }
                if input.changed() {
                    connect.error = None;
                }
                if let Some(error) = &connect.error {
                    ui.colored_label(RED, error);
                }
                let checking = connect.pending.is_some();
                let ready = !checking && !connect.input.trim().is_empty();
                let enter = (input.has_focus() || input.lost_focus())
                    && ui.input(|input| input.key_pressed(egui::Key::Enter));
                ui.horizontal_wrapped(|ui| {
                    let submit = ui.add_enabled(
                        ready,
                        primary(if checking {
                            "Checking…"
                        } else {
                            "Use device"
                        }),
                    );
                    if submit.clicked() || (ready && enter) {
                        let target = connect.input.trim().to_owned();
                        let (send, receive) = oneshot::channel();
                        connect.error = None;
                        connect.pending = Some(receive);
                        let ctx = ctx.clone();
                        self.core.rt.spawn(async move {
                            let verify = target.parse::<std::net::SocketAddr>().is_ok();
                            let result = resolve(&target).await.map(|addr| (addr, verify));
                            let _ = send.send(result);
                            ctx.request_repaint();
                        });
                    }
                    cancel = ui.button("Cancel").clicked();
                });
            });
        if cancel || modal.should_close() {
            restore_focus(ctx, connect.return_focus);
        } else {
            self.connect = Some(connect);
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let node = self.core.node.clone();
        ctx.request_repaint_after(Duration::from_millis(200));
        if self
            .file_dialog
            .as_ref()
            .is_some_and(std::thread::JoinHandle::is_finished)
        {
            self.file_dialog = None;
        }

        if self
            .drop_worker
            .as_ref()
            .is_some_and(std::thread::JoinHandle::is_finished)
        {
            self.drop_worker = None;
        }
        let dropped = ctx.input(|input| input.raw.dropped_files.clone());
        if !dropped.is_empty() {
            let count = dropped.len();
            let paths: Vec<_> = dropped.into_iter().filter_map(|file| file.path).collect();
            let missing = count - paths.len();
            let node = node.clone();
            let previous = self.drop_worker.take();
            self.drop_worker = Some(std::thread::spawn(move || {
                if let Some(previous) = previous {
                    let _ = previous.join();
                }
                node.add_files(paths, missing);
            }));
            self.page = Page::Send;
        }

        let mut state = DesktopView::from(&*node.view.lock().unwrap());
        state.busy = node.slot.available_permits() == 0;
        if self.request_peer != state.request.as_ref().map(|request| request.peer) {
            self.request_peer = state.request.as_ref().map(|request| request.peer);
            self.remember_sender = false;
        }

        let compact = compact_window(ctx);
        if compact {
            egui::TopBottomPanel::bottom("desktop_navigation")
                .frame(
                    Frame::new()
                        .fill(RAIL)
                        .inner_margin(Margin::symmetric(8, 7)),
                )
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing.x = 4.;
                    ui.horizontal(|ui| self.navigate(ui, true));
                });
        } else {
            let rail_width = if ctx.screen_rect().width() >= 950. {
                220.
            } else {
                164.
            };
            egui::SidePanel::left("desktop_navigation")
                .exact_width(rail_width)
                .resizable(false)
                .frame(Frame::new().fill(RAIL).inner_margin(Margin::same(16)))
                .show(ctx, |ui| {
                    ui.add_space(10.);
                    brand(ui);
                    ui.add_space(26.);
                    ui.spacing_mut().item_spacing.y = 6.;
                    self.navigate(ui, false);
                });
        }

        let margin = if compact { 16 } else { 24 };
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(CANVAS)
                    .inner_margin(Margin::symmetric(margin, if compact { 8 } else { 12 })),
            )
            .show(ctx, |ui| {
                ui.set_max_width(ui.available_width().min(1080.));
                if compact {
                    ui.spacing_mut().item_spacing.y = 8.;
                }
                ui.horizontal_wrapped(|ui| {
                    if compact {
                        brand(ui);
                    } else {
                        muted(ui, format!("{} · Local sharing", self.hostname));
                    }
                    if state.request.is_some()
                        && self.page != Page::Receive
                        && ui
                            .button(RichText::new("Incoming file").color(FOCUS))
                            .clicked()
                    {
                        self.page = Page::Receive;
                    }
                    if (state.verify_sender || state.paused)
                        && self.page != Page::Transfers
                        && ui
                            .button(RichText::new("Review transfer").color(AMBER))
                            .clicked()
                    {
                        self.page = Page::Transfers;
                    }
                });
                ui.separator();
                let page = self.page;
                egui::ScrollArea::vertical()
                    .id_salt(page.title())
                    .auto_shrink([false; 2])
                    .show(ui, |ui| {
                        ui.set_max_width(ui.available_width().min(1080.));
                        ui.add_space(if compact { 2. } else { 8. });
                        ui.heading(bold(page.title(), if compact { 28. } else { 34. }));
                        if !compact {
                            ui.add_space(4.);
                        }
                        match page {
                            Page::Send => self.send_page(ui, &state, &node),
                            Page::Receive => self.receive_page(ui, &state, &node),
                            Page::Transfers => self.transfers_page(ui, &state, &node),
                            Page::Settings => self.settings_page(ui),
                        }
                    });
            });
        self.connect_dialog(ctx);
    }
}

struct Incoming {
    name: String,
    files: Vec<crate::engine::Offer>,
    size: u64,
    peer: EndpointId,
    code: String,
}

struct DesktopView {
    peers: Vec<crate::engine::Peer>,
    files: Vec<SelectedFile>,
    selection_notice: String,
    resumable: Vec<(String, String)>,
    notice: String,
    ad: String,
    request: Option<Incoming>,
    progress: Option<(u64, u64)>,
    code: String,
    completed: Option<PathBuf>,
    paused: bool,
    busy: bool,
    trust_target: Option<EndpointAddr>,
    verify_sender: bool,
}

impl From<&View> for DesktopView {
    fn from(view: &View) -> Self {
        Self {
            peers: view.nearby.values().cloned().collect(),
            files: view.files.clone(),
            selection_notice: view.selection_notice.clone(),
            resumable: view.resumable.clone(),
            notice: view.notice.clone(),
            ad: view.advertisement.clone(),
            request: view.request.as_ref().map(|request| Incoming {
                name: request.offer.name.clone(),
                files: request.files.clone(),
                size: request.offer.size,
                peer: request.peer,
                code: request.code.clone(),
            }),
            progress: view.progress,
            code: view.code.clone(),
            completed: view.completed.clone(),
            paused: view.paused,
            busy: false,
            trust_target: view.trust_target.clone(),
            verify_sender: view.verify_sender.is_some(),
        }
    }
}

fn configure_style(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    for (name, bytes) in [
        (
            "JetBrains Mono",
            include_bytes!("../assets/fonts/JetBrainsMonoNerdFont-Regular.ttf").as_slice(),
        ),
        (
            "JetBrains Mono Bold",
            include_bytes!("../assets/fonts/JetBrainsMonoNerdFont-Bold.ttf").as_slice(),
        ),
    ] {
        fonts
            .font_data
            .insert(name.into(), Arc::new(FontData::from_static(bytes)));
    }
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    fonts.families.insert(
        bold_family(),
        std::iter::once("JetBrains Mono Bold".into())
            .chain(fallback)
            .collect(),
    );
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(0, "JetBrains Mono".into());
    }
    ctx.set_fonts(fonts);
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = CANVAS;
    visuals.window_fill = PANEL;
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.override_text_color = Some(TEXT);
    visuals.selection.bg_fill = SELECTED;
    visuals.selection.stroke = Stroke::new(1.0_f32, FOCUS);
    visuals.widgets.inactive.weak_bg_fill = CONTROL;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    for state in [
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        state.weak_bg_fill = SELECTED;
        state.bg_stroke = Stroke::new(1.0_f32, FOCUS);
        state.expansion = 0.;
    }
    for state in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        state.corner_radius = egui::CornerRadius::same(8);
    }
    visuals.window_corner_radius = egui::CornerRadius::same(14);
    ctx.set_visuals(visuals);
    ctx.style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(GAP, 12.);
        style.spacing.interact_size.y = 36.;
        style.spacing.button_padding = egui::vec2(11., 6.);
        for (text_style, size) in [(egui::TextStyle::Body, 13.), (egui::TextStyle::Button, 13.)] {
            style
                .text_styles
                .insert(text_style, FontId::proportional(size));
        }
    });
}

fn bold_family() -> FontFamily {
    FontFamily::Name("aerofile-bold".into())
}

fn bold(label: impl Into<String>, size: f32) -> RichText {
    RichText::new(label).font(FontId::new(size, bold_family()))
}

fn heading(ui: &mut egui::Ui, label: &str) {
    ui.heading(bold(label, 18.));
}

fn muted(ui: &mut egui::Ui, label: impl Into<String>) {
    ui.add(egui::Label::new(RichText::new(label).color(MUTED)).wrap());
}

fn primary(label: &str) -> Button<'_> {
    Button::new(bold(label, 13.).color(RAIL)).fill(PRIMARY)
}

fn brand(ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.;
        paint_logo(ui, PRIMARY, FOCUS);
        ui.label(bold("AeroFile", 20.));
    });
}

fn compact_window(ctx: &egui::Context) -> bool {
    ctx.screen_rect().width() < 590.
}

fn card(
    ui: &mut egui::Ui,
    width: f32,
    fill: Color32,
    border: Color32,
    content: impl FnOnce(&mut egui::Ui),
) {
    let padding = if compact_window(ui.ctx()) { 12 } else { 16 };
    let width = width.floor();
    Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(14)
        .inner_margin(Margin::same(padding))
        .show(ui, |ui| {
            ui.set_width((width - f32::from(padding) * 2. - 2.).max(0.));
            ui.spacing_mut().item_spacing.y = if padding == 12 { 7. } else { 10. };
            content(ui);
        });
}

fn paint_contours(ui: &egui::Ui) {
    let bounds = egui::Rect::from_min_size(
        ui.cursor().min,
        egui::vec2(ui.available_width(), ui.min_size().y),
    );
    let center = bounds.right_bottom() + egui::vec2(48., 26.);
    let clip = egui::Rect::from_min_max(
        egui::pos2(bounds.center().x - 30., bounds.top()),
        bounds.right_bottom(),
    );
    let painter = ui.painter().with_clip_rect(clip);
    for radius in [66., 90., 114., 138., 162.] {
        painter.circle_stroke(
            center,
            radius,
            Stroke::new(1.0_f32, Color32::from_rgb(53, 69, 101)),
        );
    }
}

fn device_row(ui: &mut egui::Ui, name: &str, selected: bool) -> egui::Response {
    let label = RichText::new(format!("󰌢  {name}")).color(if selected { FOCUS } else { TEXT });
    ui.add_sized(
        [ui.available_width() - 1., 40.],
        Button::selectable(selected, label).truncate(),
    )
    .on_hover_text(name)
}

fn file_name(ui: &mut egui::Ui, path: &Path) {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    ui.add(egui::Label::new(bold(name.as_ref(), 14.)).truncate())
        .on_hover_text(name);
}

fn make_qr(ctx: &egui::Context, token: &str) -> Option<egui::TextureHandle> {
    let qr = qrcode::QrCode::new(token).ok()?;
    let quiet = 4;
    let side = qr.width() + quiet * 2;
    let mut image = egui::ColorImage::filled([side, side], Color32::WHITE);
    for y in 0..qr.width() {
        for x in 0..qr.width() {
            if qr[(x, y)] == qrcode::Color::Dark {
                image[(x + quiet, y + quiet)] = Color32::BLACK;
            }
        }
    }
    Some(ctx.load_texture("desktop_invitation", image, egui::TextureOptions::NEAREST))
}

fn restore_focus(ctx: &egui::Context, id: Option<egui::Id>) {
    if let Some(id) = id {
        ctx.memory_mut(|memory| memory.request_focus(id));
    }
}
