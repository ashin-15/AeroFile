use crate::{
    AppCore,
    appearance::{checkbox, name, name_selected, paint_logo, size_label},
    engine::{
        Device, Engine, Job, Remembered, SelectedFile, Target, Transfer, View, invitation,
        resolve_named,
    },
    platform, wording,
};
use anyhow::Context as _;
use eframe::egui::{
    self, Button, Color32, FontData, FontFamily, FontId, Frame, Margin, RichText, Stroke, Vec2,
};
use iroh::EndpointAddr;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering, mpsc::Receiver},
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
const DEFAULT_INTERFACE_SCALE: u16 = 80;
const MIN_INTERFACE_SCALE: u16 = 60;
const MAX_INTERFACE_SCALE: u16 = 120;
const INTERFACE_SCALE_STEP: u16 = 10;
mod widgets;
use widgets::*;
mod transfer;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Step {
    Files,
    Device,
    Review,
}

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
    Manual {
        addr: EndpointAddr,
        verify: bool,
        name: Option<String>,
    },
}

/// Where a send goes, whether it compares codes first, and the name to remember.
fn destination(
    recipient: &Recipient,
    peers: &[crate::engine::Peer],
) -> Option<(Target, bool, Option<String>)> {
    Some(match recipient {
        Recipient::Nearby(addr) => {
            let peer = peers.iter().find(|peer| peer.addr.id == addr.id)?;
            (Target::Address(peer.addr.clone()), false, None)
        }
        // Skipped while the device stays remembered; a retry after Forget compares.
        Recipient::Remembered(route) => (Target::Route(route.clone()), true, None),
        Recipient::Manual { addr, verify, name } => {
            (Target::Address(addr.clone()), *verify, name.clone())
        }
    })
}

struct ConnectionResult {
    addr: EndpointAddr,
    verify: bool,
    label: String,
    name: Option<String>,
}
/// What a later launch added: nothing, or files, `true` when the selection was empty before.
pub(crate) type LaterLaunch = Option<bool>;

#[derive(Default)]
struct Connect {
    input: String,
    error: Option<String>,
    pending: Option<oneshot::Receiver<anyhow::Result<ConnectionResult>>>,
    shown: bool,
}

pub(crate) struct App {
    core: Arc<AppCore>,
    page: Page,
    step: Step,
    review_id: u64,
    advance_after_pick: bool,
    open_error: Option<String>,
    recipient: Option<Recipient>,
    selected_name: String,
    connect: Option<Connect>,
    focus_invitation: bool,
    remember_sender: bool,
    request_code: Option<String>,
    trust_error: Option<String>,
    forget_error: Option<String>,
    qr: Option<(String, egui::TextureHandle)>,
    copied_until: Option<Instant>,
    hostname: String,
    interface_scale: u16,
    scale_save_failed: bool,
    drop_worker: Option<std::thread::JoinHandle<()>>,
    file_dialog: Option<std::thread::JoinHandle<()>>,
    later_launches: Receiver<LaterLaunch>,
    raise_until: Option<Instant>,
    opened_files_waiting: bool,
}

impl App {
    pub(crate) fn new(
        core: Arc<AppCore>,
        ctx: &egui::Context,
        later_launches: Receiver<LaterLaunch>,
    ) -> Self {
        configure_style(ctx);
        let interface_scale = load_interface_scale();
        ctx.set_zoom_factor(f32::from(interface_scale) / 100.);
        ctx.options_mut(|options| options.zoom_with_keyboard = false);
        Self {
            step: if core.node.view.lock().unwrap().files.is_empty() {
                Step::Files
            } else {
                Step::Device
            },
            review_id: 0,
            advance_after_pick: false,
            open_error: None,
            core,
            page: Page::Send,
            recipient: None,
            selected_name: String::new(),
            connect: None,
            focus_invitation: false,
            remember_sender: false,
            request_code: None,
            trust_error: None,
            forget_error: None,
            qr: None,
            copied_until: None,
            hostname: platform::device_name(),
            interface_scale,
            scale_save_failed: false,
            drop_worker: None,
            file_dialog: None,
            later_launches,
            raise_until: None,
            opened_files_waiting: false,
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
                Button::new(label).frame(false)
            } else {
                Button::selectable(selected, (label, egui::Atom::grow()))
            };
            let response = ui.add_sized([width, if compact { 52. } else { 42. }], button);
            name_selected(&response, selected, page.title());
            if compact && selected {
                ui.painter().hline(
                    response.rect.x_range(),
                    response.rect.top(),
                    Stroke::new(2.0_f32, FOCUS),
                );
            }
            if response.activated(ui) {
                self.page = page;
            }
        }
    }

    fn follow_later_launches(&mut self, ctx: &egui::Context, occupied: bool) {
        while let Ok(added) = self.later_launches.try_recv() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            // Wayland does not let a window take focus, so also ask the desktop to point at it.
            if ctx.input(|i| i.viewport().focused) != Some(true) {
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                    egui::UserAttentionType::Informational,
                ));
            }
            self.raise_until = Some(Instant::now() + Duration::from_secs(1));
            let Some(first) = added else {
                continue;
            };
            // A changed selection goes back to be checked, never straight to Send.
            self.step = if first { Step::Device } else { Step::Files };
            if occupied {
                self.opened_files_waiting = true;
            } else {
                self.page = Page::Send;
            }
        }
        // X11 ignores a focus request until the window is restored, so repeat it briefly.
        self.raise_until
            .take_if(|until| *until < Instant::now() || ctx.input(|i| i.focused));
        if self.raise_until.is_some() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    fn choosing(&self) -> bool {
        self.file_dialog.is_some() || self.drop_worker.is_some()
    }

    fn send_page(&mut self, ui: &mut egui::Ui, state: &DesktopView, node: &Arc<Engine>) {
        if state.busy || state.incoming() {
            let (page, title, message, action) = if state.incoming() {
                (
                    Page::Receive,
                    "Incoming request",
                    "Review the files before sending.",
                    "Review request",
                )
            } else {
                (
                    Page::Transfers,
                    "Transfer in progress",
                    "Only one transfer can run at a time.",
                    "View transfer",
                )
            };
            if empty(ui, page, title, message, action) {
                self.page = page;
            }
            return;
        }
        steps(ui, self.step);
        if !state.selection_notice.is_empty() {
            ui.colored_label(AMBER, &state.selection_notice);
        }
        let summary = summary(&state.files);
        match self.step {
            Step::Files => {
                headline(ui, "What are you sending?");
                let mut pick = false;
                if state.files.is_empty() {
                    pick = drop_area(ui, !self.choosing()).activated(ui);
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(bold(&summary, 14.));
                        pick = ui
                            .add_enabled(!self.choosing(), link("+ Add files…"))
                            .activated(ui);
                    });
                    if let Some(path) = files(ui, &state.files, !self.choosing()) {
                        let mut view = node.view.lock().unwrap();
                        view.remove_file(path);
                        view.selection_notice.clear();
                    }
                    ui.horizontal(|ui| {
                        ui.add_space((ui.available_width() - 160.).max(0.));
                        if ui
                            .add_enabled(!self.choosing(), primary("Choose device  →"))
                            .activated(ui)
                        {
                            self.step = Step::Device;
                        }
                    });
                }
                if pick {
                    self.advance_after_pick = state.files.is_empty();
                    self.file_dialog = Some(platform::pick_file(node));
                }
            }
            Step::Device => {
                headline(ui, "Choose a device");
                self.devices(ui, state, node);
                ui.horizontal_wrapped(|ui| {
                    if ui.add(link("← Files")).activated(ui) {
                        self.step = Step::Files;
                    }
                    muted(ui, summary);
                });
            }
            Step::Review => {
                ui.horizontal_wrapped(|ui| {
                    headline(ui, "Review your transfer");
                    if ui.add(link("Edit files")).activated(ui) {
                        self.step = Step::Files;
                    }
                });
                let to = ui.add(
                    egui::Label::new(bold(format!("\u{f0c1}  To  {}", self.selected_name), 14.))
                        .wrap(),
                );
                name(
                    &to,
                    egui::WidgetType::Label,
                    &format!("To {}", self.selected_name),
                );
                let available = self.available(state);
                if !available {
                    ui.colored_label(AMBER,"Device no longer nearby. Enable receiving there or go back to choose another device.");
                }
                files(ui, &state.files, false);
                muted(ui, summary);
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    if ui.add(link("← Back")).activated(ui) {
                        self.step = Step::Device;
                    }
                    let label = format!(
                        "Send {} to {}  \u{f1d8}",
                        count(state.files.len()),
                        self.selected_name
                    );
                    let ready = available
                        && !state.files.is_empty()
                        && !self.choosing()
                        && self.connect.is_none();
                    let button = primary(&label).wrap();
                    let send = ui
                        .with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_enabled(ready, button)
                        })
                        .inner;
                    name(
                        &send,
                        egui::WidgetType::Button,
                        &format!(
                            "Send {} to {}",
                            count(state.files.len()),
                            self.selected_name
                        ),
                    );
                    if send.activated(ui) {
                        self.send(state, node);
                    }
                });
            }
        }
    }

    fn review(&mut self) {
        self.review_id += 1;
        self.step = Step::Review;
    }

    fn available(&self, state: &DesktopView) -> bool {
        match &self.recipient {
            Some(Recipient::Nearby(addr)) => state.peers.iter().any(|peer| peer.addr.id == addr.id),
            other => other.is_some(),
        }
    }

    fn devices(&mut self, ui: &mut egui::Ui, state: &DesktopView, node: &Engine) {
        let spacing = ui.spacing().item_spacing.y;
        ui.spacing_mut().item_spacing.y = 10.;
        ui.horizontal_wrapped(|ui| {
            ui.label(bold(
                if state.peers.is_empty() {
                    "Send to"
                } else {
                    "Nearby devices"
                },
                14.,
            ));
            let connect = ui.add(link("Enter invitation…"));
            // The modal layer retains focus through its closing frame.
            if self.focus_invitation && ui.ctx().memory(|m| m.top_modal_layer().is_none()) {
                connect.request_focus();
                self.focus_invitation = false;
            }
            if connect.activated(ui) {
                self.connect = Some(Connect::default());
            }
        });
        if self.recipient.is_some() && !self.available(state) {
            ui.colored_label(
                AMBER,
                format!(
                    "{} is no longer nearby. Enable receiving there or choose another device.",
                    self.selected_name
                ),
            );
        }
        if state.ad.starts_with("Nearby discovery unavailable") {
            ui.colored_label(AMBER, &state.ad);
        }
        if state.peers.is_empty() {
            muted(
                ui,
                "No devices nearby. Enable receiving on the other device or use an invitation.",
            );
        }
        for peer in &state.peers {
            let selected =
                matches!(&self.recipient,Some(Recipient::Nearby(a)) if a.id==peer.addr.id);
            let label = node.nearby_label(peer);
            if ui
                .push_id(peer.addr.id, |ui| device_row(ui, &label, selected))
                .inner
                .activated(ui)
            {
                self.recipient = Some(Recipient::Nearby(peer.addr.clone()));
                self.selected_name = label;
                self.review();
            }
        }
        if matches!(self.recipient, Some(Recipient::Manual { .. }))
            && device_row(ui, &self.selected_name, true).activated(ui)
        {
            self.review();
        }
        match node.remembered() {
            Ok(devices) => {
                if devices.iter().any(|device| device.route.is_some()) {
                    ui.label(bold("Remembered devices", 14.));
                }
                for device in devices {
                    let Some(route) = device.route else {
                        continue;
                    };
                    let selected = matches!(&self.recipient,Some(Recipient::Remembered(current)) if *current==route);
                    if ui
                        .push_id(&device.id, |ui| device_row(ui, &device.label, selected))
                        .inner
                        .activated(ui)
                    {
                        self.recipient = Some(Recipient::Remembered(route));
                        self.selected_name = device.label;
                        self.review();
                    }
                }
            }
            Err(error) => {
                ui.colored_label(RED, format!("Could not load remembered devices: {error}"));
            }
        }
        ui.spacing_mut().item_spacing.y = spacing;
    }

    fn send(&mut self, state: &DesktopView, node: &Arc<Engine>) {
        let Some(recipient) = &self.recipient else {
            return;
        };
        let Some((target, verify, name)) = destination(recipient, &state.peers) else {
            return;
        };
        let job = Job::Send {
            target,
            device: self.selected_name.clone(),
            name,
            paths: state.files.iter().map(|file| file.path.clone()).collect(),
            verify,
        };
        node.spawn(self.core.rt.handle(), job);
        self.page = Page::Transfers;
    }
    fn receive_page(&mut self, ui: &mut egui::Ui, state: &DesktopView, node: &Arc<Engine>) {
        if let Some((from, code)) = &state.pairing {
            card(ui, ui.available_width(), PANEL, BORDER, |ui| {
                announce(&heading(ui, &wording::pairing_title(from)));
                ui.separator();
                comparison(ui, wording::compare_prompt(from.new), code);
                muted(ui, wording::PAIRING_WAIT);
                if ui.button("Decline").activated(ui)
                    && let Some(current) = {
                        let mut view = node.view.lock().unwrap();
                        view.pairing.take_if(|pairing| pairing.code == *code)
                    }
                {
                    let _ = current.decline.send(());
                }
            });
            return;
        }
        if let Some(request) = &state.request {
            card(ui, ui.available_width(), PANEL, BORDER, |ui| {
                announce(&heading(
                    ui,
                    &wording::request_title(&request.from, request.files.len().max(1)),
                ));
                if request.files.is_empty() {
                    file_row(ui, &request.name, request.size, false);
                } else {
                    if request.replacement {
                        ui.colored_label(AMBER, &request.name);
                    }
                    for file in &request.files {
                        file_row(ui, &file.name, file.size, false);
                    }
                }
                muted(ui, format!("{} in total", size_label(request.size)));
                ui.separator();
                if node.trusted(request.from.id) {
                    ui.colored_label(GREEN, "Remembered device");
                } else {
                    comparison(ui, wording::compare_prompt(true), &request.code);
                    checkbox(ui, &mut self.remember_sender, "Codes match, remember it")
                        .activated(ui);
                }
                if let Some(error) = &self.trust_error {
                    ui.colored_label(RED, error);
                }
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(!self.choosing(), primary("Accept and save…"))
                        .activated(ui)
                    {
                        if self.remember_sender
                            && let Err(error) = node.remember(&request.from)
                        {
                            self.trust_error = Some(format!("Could not remember device: {error}"));
                            return;
                        }
                        self.file_dialog =
                            platform::destination(&request.name, &request.code, node);
                        if self.file_dialog.is_some() {
                            self.open_error = None;
                            self.page = Page::Transfers;
                        }
                    }
                    if ui
                        .add_enabled(!self.choosing(), Button::new("Decline"))
                        .activated(ui)
                        && let Some(current) = {
                            let mut view = node.view.lock().unwrap();
                            view.request.take_if(|r| r.code == request.code)
                        }
                    {
                        let _ = current.answer.send(None);
                        self.open_error = None;
                        self.page = Page::Transfers;
                    }
                });
            });
            return;
        }
        let receiving = node.receiving.load(Ordering::Acquire);
        let toggle = if receiving {
            heading(ui, "Ready to receive");
            let color = match state.ad.as_str() {
                "Discoverable nearby" => GREEN,
                "Starting nearby discovery…" | "" => MUTED,
                _ => AMBER,
            };
            ui.colored_label(color, format!("{} · {}", state.ad, self.hostname));
            if color == AMBER {
                muted(ui, "Share an invitation to connect directly.");
            }
            let clicked = ui.button("Disable receiving").activated(ui);
            ui.separator();
            self.invitation_card(ui, node);
            clicked
        } else {
            empty(
                ui,
                Page::Receive,
                "Receiving is off",
                &format!(
                    "Let nearby devices find {}.\nYou approve each request.",
                    self.hostname
                ),
                "Enable receiving",
            )
        };
        if toggle {
            let receiving = !receiving;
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
                    node.view.lock().unwrap().advertisement = format!("Nearby discovery: {error}");
                }
            } else if receiving {
                node.view.lock().unwrap().advertisement = "Nearby discovery unavailable".into();
            }
        }
    }
    fn invitation_card(&mut self, ui: &mut egui::Ui, node: &Engine) {
        let addr = platform::pairing_addr(node);
        ui.scope(|ui| {
            heading(ui, "Invitation");
            if addr.is_empty() {
                muted(
                    ui,
                    "No address is available yet. Check your network connection.",
                );
                return;
            }
            let token = invitation(&addr, node.own_name().as_deref());
            if self
                .qr
                .as_ref()
                .is_none_or(|(previous, _)| *previous != token)
            {
                self.qr = make_qr(ui.ctx(), &token).map(|texture| (token.clone(), texture));
            }
            ui.with_layout(
                if compact_window(ui.ctx()) {
                    egui::Layout::top_down(egui::Align::Min)
                } else {
                    egui::Layout::left_to_right(egui::Align::Min)
                },
                |ui| {
                    if let Some((_, texture)) = &self.qr {
                        let size = texture.size_vec2();
                        let scale = (140. / size.x).floor().max(1.);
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
                            .activated(ui)
                        {
                            ui.ctx().copy_text(token);
                            self.copied_until = Some(Instant::now() + Duration::from_secs(2));
                        }
                        for ip in addr.ip_addrs() {
                            ui.add(
                                egui::Label::new(RichText::new(ip.to_string()).color(MUTED)).wrap(),
                            );
                        }
                    });
                },
            );
        });
    }

    fn remembered_devices(&mut self, ui: &mut egui::Ui, node: &Engine) {
        heading(ui, "Remembered devices");
        let devices = match node.remembered() {
            Ok(devices) => devices,
            Err(error) => {
                ui.colored_label(RED, format!("Could not load remembered devices: {error}"));
                return;
            }
        };
        if devices.is_empty() {
            muted(ui, "None yet.");
        }
        for device in devices {
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .push_id(&device.id, |ui| ui.button("Forget"))
                        .inner
                        .activated(ui)
                    {
                        self.forget(node, &device);
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(bold(&device.label, 13.)).wrap());
                    });
                });
            });
        }
        if let Some(error) = &self.forget_error {
            ui.colored_label(RED, error);
        }
    }

    fn forget(&mut self, node: &Engine, device: &Remembered) {
        if let Err(error) = node.forget(&device.id) {
            self.forget_error = Some(format!("Could not forget the device: {error}"));
            return;
        }
        self.forget_error = None;
        let chosen = match &self.recipient {
            Some(Recipient::Remembered(route)) => device.route.as_ref() == Some(route),
            Some(Recipient::Manual { addr, .. }) => addr.id.to_string() == device.id,
            _ => false,
        };
        if let Some(Recipient::Nearby(addr)) = &self.recipient
            && let Some(label) = node.label_after_forget(addr.id, &device.id)
        {
            self.selected_name = label;
        }
        if chosen {
            self.recipient = None;
            if self.step == Step::Review {
                self.step = Step::Device;
            }
        }
    }

    fn settings_page(&mut self, ui: &mut egui::Ui, node: &Engine) {
        heading(ui, "Device identity");
        property(ui, "Visible device name", &self.hostname);
        ui.separator();
        self.remembered_devices(ui, node);
        ui.separator();
        heading(ui, "Appearance");
        let mut scale = self.interface_scale;
        ui.horizontal_wrapped(|ui| {
            let label = ui.label("Interface scale");
            egui::ComboBox::from_id_salt("interface_scale")
                .width(80.)
                .height(240.)
                .selected_text(interface_scale_label(scale))
                .show_ui(ui, |ui| {
                    ui.spacing_mut().interact_size.y = 24.;
                    ui.spacing_mut().item_spacing.y = 2.;
                    for percent in (MIN_INTERFACE_SCALE..=MAX_INTERFACE_SCALE)
                        .step_by(usize::from(INTERFACE_SCALE_STEP))
                    {
                        ui.selectable_value(&mut scale, percent, interface_scale_label(percent));
                    }
                })
                .response
                .labelled_by(label.id);
        });
        self.set_interface_scale(ui.ctx(), scale);
        if self.scale_save_failed {
            ui.colored_label(AMBER, "Could not save interface scale. Change it to retry.");
        }
        property(ui, "Theme", "Tokyo Night");
        property(ui, "Font", "JetBrains Mono Nerd Font");
    }

    fn set_interface_scale(&mut self, ctx: &egui::Context, scale: u16) {
        if scale == self.interface_scale {
            return;
        }
        self.interface_scale = scale;
        ctx.set_zoom_factor(f32::from(scale) / 100.);
        self.scale_save_failed = save_interface_scale(scale).is_err();
    }

    fn handle_zoom_shortcuts(&mut self, ctx: &egui::Context) {
        use egui::gui_zoom::kb_shortcuts::{ZOOM_IN, ZOOM_IN_SECONDARY, ZOOM_OUT, ZOOM_RESET};

        let scale = ctx.input_mut(|input| {
            if input.consume_shortcut(&ZOOM_RESET) {
                DEFAULT_INTERFACE_SCALE
            } else if input.consume_shortcut(&ZOOM_IN) || input.consume_shortcut(&ZOOM_IN_SECONDARY)
            {
                (self.interface_scale + INTERFACE_SCALE_STEP).min(MAX_INTERFACE_SCALE)
            } else if input.consume_shortcut(&ZOOM_OUT) {
                (self.interface_scale - INTERFACE_SCALE_STEP).max(MIN_INTERFACE_SCALE)
            } else {
                self.interface_scale
            }
        });
        self.set_interface_scale(ctx, scale);
    }

    fn connect_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut connect) = self.connect.take() else {
            return;
        };
        if let Some(pending) = &mut connect.pending {
            match pending.try_recv() {
                Ok(Ok(found)) => {
                    self.selected_name = found.label;
                    self.recipient = Some(Recipient::Manual {
                        addr: found.addr,
                        verify: found.verify,
                        name: found.name,
                    });
                    self.review();
                    return;
                }
                Ok(Err(error)) => {
                    connect.error = Some(
                        if connect
                            .input
                            .trim()
                            .parse::<std::net::SocketAddr>()
                            .is_err()
                        {
                            "Enter a valid AeroFile invitation or IP:port.".into()
                        } else {
                            format!(
                                "Could not connect: {error:#}. Check the address and enable receiving."
                            )
                        },
                    );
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
                ui.set_width((ctx.screen_rect().width() - 86.).min(352.));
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
                    if submit.activated(ui) || (ready && enter) {
                        let target = connect.input.trim().to_owned();
                        let (send, receive) = oneshot::channel();
                        connect.error = None;
                        connect.pending = Some(receive);
                        let ctx = ctx.clone();
                        let node = self.core.node.clone();
                        self.core.rt.spawn(async move {
                            let verify = target.parse::<std::net::SocketAddr>().is_ok();
                            let result = resolve_named(&target).await.map(|(addr, claimed)| {
                                let typed = verify.then_some(target.as_str());
                                let (label, name) =
                                    node.connection(addr.id, claimed.as_deref(), typed);
                                ConnectionResult {
                                    addr,
                                    verify,
                                    label,
                                    name,
                                }
                            });
                            let _ = send.send(result);
                            ctx.request_repaint();
                        });
                    }
                    cancel = ui.button("Cancel").activated(ui);
                });
            });
        if cancel || modal.should_close() || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.focus_invitation = true;
            ctx.request_repaint();
        } else {
            self.connect = Some(connect);
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let node = self.core.node.clone();
        ctx.request_repaint_after(Duration::from_millis(200));
        // Otherwise a screen reader calls the window just "frame".
        ctx.accesskit_node_builder(egui::accesskit_root_id(), |root| root.set_label("AeroFile"));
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
        // Before the snapshot, so an arrival is never paired with the older selection.
        let occupied = node.slot.available_permits() == 0 || {
            let view = node.view.lock().unwrap();
            view.request.is_some() || view.pairing.is_some()
        };
        self.follow_later_launches(ctx, occupied);
        let state = {
            let view = node.view.lock().unwrap();
            let mut state = DesktopView::from(&*view);
            state.busy = node.slot.available_permits() == 0;
            state
        };
        if self.page == Page::Send && !state.busy && !state.incoming() {
            self.opened_files_waiting = false;
        }
        if !self.choosing()
            && std::mem::take(&mut self.advance_after_pick)
            && !state.files.is_empty()
        {
            self.step = Step::Device;
        }
        if state.files.is_empty() {
            self.step = Step::Files;
        }
        let request = state
            .request
            .as_ref()
            .map(|r| r.code.clone())
            .or_else(|| state.pairing.as_ref().map(|(_, code)| code.clone()));
        if self.request_code != request {
            self.remember_sender = false;
            self.trust_error = None;
            if request.is_some() {
                self.connect = None;
            }
            self.request_code = request;
        }
        let can_drop = !state.busy
            && !state.incoming()
            && self.connect.is_none()
            && self.file_dialog.is_none();
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if can_drop && !dropped.is_empty() {
            let count = dropped.len();
            let paths: Vec<_> = dropped.into_iter().filter_map(|f| f.path).collect();
            let node = node.clone();
            self.advance_after_pick |= state.files.is_empty();
            let previous = self.drop_worker.take();
            self.drop_worker = Some(std::thread::spawn(move || {
                if let Some(previous) = previous {
                    let _ = previous.join();
                }
                let missing = count - paths.len();
                node.add_files(paths, missing);
            }));
            self.step = Step::Files;
            self.page = Page::Send;
        }
        let compact = compact_window(ctx);
        if compact {
            egui::TopBottomPanel::bottom("desktop_bottom")
                .frame(
                    Frame::new()
                        .fill(RAIL)
                        .inner_margin(Margin::symmetric(6, 1)),
                )
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing.x = 0.;
                    ui.horizontal(|ui| self.navigate(ui, true));
                });
        } else {
            egui::SidePanel::left("desktop_navigation")
                .exact_width(164.)
                .resizable(false)
                .frame(
                    Frame::new()
                        .fill(RAIL)
                        .inner_margin(Margin::symmetric(14, 22)),
                )
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing.y = 5.;
                    brand(ui);
                    ui.add_space(25.);
                    self.navigate(ui, false);
                });
        }
        let margin = if compact { 16 } else { 24 };
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(CANVAS)
                    .inner_margin(Margin::symmetric(margin, if compact { 12 } else { 28 })),
            )
            .show(ctx, |ui| {
                if compact {
                    brand(ui);
                }
                if self.page != Page::Send {
                    if state.incoming() && self.page == Page::Settings {
                        if ui.add(link("Incoming request  →")).activated(ui) {
                            self.page = Page::Receive;
                        }
                    } else if state.busy
                        && !state.incoming()
                        && self.page != Page::Transfers
                        && ui.add(link("Review transfer  →")).activated(ui)
                    {
                        self.page = Page::Transfers;
                    }
                }
                let page = self.page;
                let width = ui
                    .available_width()
                    .min(if page == Page::Send { 444. } else { 576. });
                ui.vertical_centered(|ui| {
                    ui.set_width(width);
                    egui::ScrollArea::vertical()
                        .id_salt((
                            page.title(),
                            (page == Page::Send).then_some(self.step),
                            (page == Page::Send && self.step == Step::Review)
                                .then_some(self.review_id),
                            self.request_code.as_deref(),
                            state.verify_sender,
                        ))
                        .auto_shrink([false; 2])
                        .show(ui, |ui| {
                            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                ui.set_width(ui.available_width());
                                ui.spacing_mut().item_spacing.y = if compact {
                                    14.
                                } else if page == Page::Send {
                                    26.
                                } else {
                                    20.
                                };
                                if self.opened_files_waiting {
                                    muted(ui, "The files you opened are waiting in Send.");
                                }
                                match page {
                                    Page::Send => self.send_page(ui, &state, &node),
                                    Page::Receive => self.receive_page(ui, &state, &node),
                                    Page::Transfers => self.transfers_page(ui, &state, &node),
                                    Page::Settings => self.settings_page(ui, &node),
                                }
                            });
                        });
                });
            });
        if can_drop && ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let painter =
                ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, "drop".into()));
            let rect = ctx.screen_rect().shrink(10.);
            painter.rect_filled(rect, 12., SELECTED.gamma_multiply(0.97));
            painter.rect_stroke(
                rect,
                12.,
                Stroke::new(2.0_f32, FOCUS),
                egui::StrokeKind::Inside,
            );
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Drop files here",
                FontId::new(20., bold_family()),
                FOCUS,
            );
        }
        self.connect_dialog(ctx);
        self.handle_zoom_shortcuts(ctx);
    }
}

fn interface_scale_label(scale: u16) -> String {
    let half_percent = scale * 5 / 2;
    if half_percent.is_multiple_of(2) {
        format!("{}%", half_percent / 2)
    } else {
        format!("{}.5%", half_percent / 2)
    }
}

fn parse_interface_scale(text: &str) -> Option<u16> {
    let text = text.trim();
    let (value, legacy) = match text.strip_prefix("v1:") {
        Some(value) => (value, false),
        None => (text, true),
    };
    let scale = value.parse::<u16>().ok()?;
    if !(MIN_INTERFACE_SCALE..=MAX_INTERFACE_SCALE).contains(&scale)
        || !scale.is_multiple_of(INTERFACE_SCALE_STEP)
    {
        return None;
    }
    Some(if legacy && scale == 100 { 80 } else { scale })
}

fn load_interface_scale() -> u16 {
    platform::interface_scale_path()
        .ok()
        .and_then(|path| fs::read_to_string(path).ok())
        .and_then(|text| parse_interface_scale(&text))
        .unwrap_or(DEFAULT_INTERFACE_SCALE)
}

fn save_interface_scale(scale: u16) -> anyhow::Result<()> {
    save_interface_scale_to(&platform::interface_scale_path()?, scale)
}

fn save_interface_scale_to(path: &Path, scale: u16) -> anyhow::Result<()> {
    let directory = path.parent().context("No interface scale directory")?;
    fs::create_dir_all(directory)?;
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    writeln!(file, "v1:{scale}")?;
    file.persist(path)?;
    Ok(())
}
struct Incoming {
    replacement: bool,
    name: String,
    files: Vec<crate::engine::Offer>,
    size: u64,
    from: Device,
    code: String,
}

struct DesktopView {
    peers: Vec<crate::engine::Peer>,
    files: Vec<SelectedFile>,
    selection_notice: String,
    resumable: Vec<(String, String)>,
    transfer: Option<Transfer>,
    ad: String,
    request: Option<Incoming>,
    /// The sender being compared with, and the code, before its files are known.
    pairing: Option<(Device, String)>,
    code: String,
    completed: Option<PathBuf>,
    busy: bool,
    trust_target: Option<(EndpointAddr, Option<String>)>,
    verify_sender: bool,
}

impl DesktopView {
    /// Another device is waiting on this one.
    fn incoming(&self) -> bool {
        self.request.is_some() || self.pairing.is_some()
    }
}

impl From<&View> for DesktopView {
    fn from(view: &View) -> Self {
        Self {
            peers: view.nearby.values().cloned().collect(),
            files: view.files.clone(),
            selection_notice: view.selection_notice.clone(),
            resumable: view.resumable.clone(),
            transfer: view.transfer.clone(),
            ad: view
                .discovery_error
                .clone()
                .unwrap_or_else(|| view.advertisement.clone()),
            request: view.request.as_ref().map(|request| Incoming {
                replacement: request.replacement,
                name: request.offer.name.clone(),
                files: request.files.clone(),
                size: request.offer.size,
                from: request.from.clone(),
                code: request.code.clone(),
            }),
            pairing: view
                .pairing
                .as_ref()
                .map(|pairing| (pairing.device.clone(), pairing.code.clone())),
            code: view.code.clone(),
            completed: view.completed.clone(),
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
        style.spacing.item_spacing = egui::vec2(10., 12.);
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

fn heading(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.heading(bold(label, 18.))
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
        ui.label(bold(
            "AeroFile",
            if compact_window(ui.ctx()) { 15. } else { 17. },
        ));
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

#[cfg(test)]
mod send_tests {
    use super::*;

    // Forget must also reach a failed send's retry and a batch waiting to resume.
    #[test]
    fn a_remembered_recipient_is_checked_again_and_a_nearby_one_is_not() {
        let id = iroh::SecretKey::from_bytes(&[1; 32]).public();
        let peer = crate::engine::Peer {
            name: "Pixel 9".into(),
            addr: EndpointAddr::new(id),
        };
        let compares = |recipient| {
            destination(&recipient, std::slice::from_ref(&peer)).map(|(_, verify, _)| verify)
        };
        let route = crate::engine::invite(&peer.addr);
        assert_eq!(compares(Recipient::Remembered(route)), Some(true));
        assert_eq!(compares(Recipient::Nearby(peer.addr.clone())), Some(false));
    }
}

#[cfg(test)]
mod scale_tests {
    use super::*;

    #[test]
    fn approved_scale_labels_and_legacy_preferences() {
        for (raw, label, legacy) in [
            (60, "75%", 60),
            (70, "87.5%", 70),
            (80, "100%", 80),
            (90, "112.5%", 90),
            (100, "125%", 80),
            (110, "137.5%", 110),
            (120, "150%", 120),
        ] {
            assert_eq!(interface_scale_label(raw), label);
            assert_eq!(parse_interface_scale(&raw.to_string()), Some(legacy));
            assert_eq!(parse_interface_scale(&format!("v1:{raw}")), Some(raw));
        }
        for invalid in ["", "abc", "50", "130", "85", "v2:100", "v1:"] {
            assert_eq!(parse_interface_scale(invalid), None);
        }
        assert_eq!(DEFAULT_INTERFACE_SCALE, 80);
    }

    #[test]
    fn approved_follow_default_keeps_new_larger_choice_on_restarts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config/interface-scale");
        save_interface_scale_to(&path, 100).unwrap();
        for _ in 0..2 {
            let stored = fs::read_to_string(&path).unwrap();
            assert_eq!(stored, "v1:100\n");
            assert_eq!(parse_interface_scale(&stored), Some(100));
        }
        let blocker = dir.path().join("not-a-directory");
        fs::write(&blocker, "file").unwrap();
        assert!(save_interface_scale_to(&blocker.join("interface-scale"), 80).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "v1:100\n");
    }
}
