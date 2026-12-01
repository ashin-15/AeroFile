use crate::{
    AppCore,
    engine::{invite, resolve},
    platform,
};
use eframe::egui::{self, Color32, RichText};
use std::{
    sync::{Arc, atomic::Ordering},
    time::Duration,
};
const BLUE: Color32 = Color32::from_rgb(122, 162, 247);
const BACKGROUND: Color32 = Color32::from_rgb(26, 27, 38);
const BORDER: Color32 = Color32::from_rgb(59, 66, 97);
const AMBER: Color32 = Color32::from_rgb(224, 175, 104);
const GREEN: Color32 = Color32::from_rgb(158, 206, 106);
const PANEL: Color32 = Color32::from_rgb(36, 40, 59);
const MUTED: Color32 = Color32::from_rgb(169, 177, 214);
pub struct App {
    core: Arc<AppCore>,
    target: String,
    qr: bool,
    manual: bool,
    remember: bool,
    recipient: Option<String>,
}
impl App {
    pub(crate) fn new(core: Arc<AppCore>, ctx: &egui::Context) -> Self {
        let mut v = egui::Visuals::dark();
        v.panel_fill = BACKGROUND;
        v.window_fill = PANEL;
        v.override_text_color = Some(Color32::from_rgb(192, 202, 245));
        v.selection.bg_fill = BLUE.gamma_multiply(0.45);
        v.widgets.active.bg_stroke = egui::Stroke::new(2.0_f32, BLUE);
        v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, BLUE);
        v.widgets.inactive.weak_bg_fill = PANEL;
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
            qr: false,
            manual: false,
            remember: false,
            recipient: None,
        }
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let node = &self.core.node;
        ctx.request_repaint_after(Duration::from_millis(200));
        if let Some(file) = ctx.input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone()))
        {
            node.view.lock().unwrap().selected_file = Some(file);
        }
        let (
            peers,
            file,
            status,
            ad,
            request,
            progress,
            code,
            completed,
            paused,
            selecting_destination,
            trust_target,
            verify_sender,
        ) = {
            let mut v = node.view.lock().unwrap();
            if let Some(link) = v.pasted.take() {
                self.target = link;
                self.recipient = None;
                self.manual = true;
            }
            (
                v.nearby.values().cloned().collect::<Vec<_>>(),
                v.selected_file.clone(),
                v.notice.clone(),
                v.advertisement.clone(),
                v.request
                    .as_ref()
                    .map(|r| (r.offer.name.clone(), r.offer.size, r.peer, r.code.clone())),
                v.progress,
                v.code.clone(),
                v.completed.clone(),
                v.paused,
                v.selecting_destination,
                v.trust_target.clone(),
                v.verify_sender.is_some(),
            )
        };
        egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(BACKGROUND).inner_margin(egui::Margin::same(20)))
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                #[cfg(target_os = "android")]
                ui.add_space(14.);
                ui.heading(RichText::new("AeroFile").size(32.).strong());
                let mut on = node.receiving.load(Ordering::Acquire);
                let label = if on { "Stop receiving" } else { "Enable receiving" };
                if ui.button(label).clicked() {
                    on = !on;
                    node.receiving.store(on, Ordering::Release);
                    node.view.lock().unwrap().advertisement = if on {
                        "Advertising…"
                    } else {
                        "Receiving off"
                    }
                    .into();
                    match &self.core.discovery {
                        Some(d) => {
                            if let Err(e) = d.advertise(on) {
                                node.note(e.to_string())
                            }
                        }
                        None => node.note("Use an invitation to connect directly"),
                    }
                }
                if on {
                    ui.colored_label(MUTED, &ad);
                    let addr = platform::pairing_addr(node);
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Show pairing QR").clicked() {
                            self.qr = !self.qr
                        }
                        if ui.button("Copy invitation").clicked() {
                            #[cfg(not(target_os = "android"))]
                            ctx.copy_text(invite(&addr));
                            #[cfg(target_os = "android")]
                            platform::copy_invitation(node, &invite(&addr));
                        }
                    });
                    for a in addr.ip_addrs().filter(|a| a.is_ipv4()) {
                        ui.label(format!("Address   {a}"));
                    }
                    if self.qr
                        && let Ok(qr) = qrcode::QrCode::new(invite(&addr))
                    {
                        let side = qr.width() + 8;
                        let scale = (ui.available_width() / side as f32).floor().clamp(2., 5.);
                        let (rect, _) = ui.allocate_exact_size(
                            egui::Vec2::splat(side as f32 * scale),
                            egui::Sense::hover(),
                        );
                        let p = ui.painter();
                        p.rect_filled(rect, 0, Color32::WHITE);
                        for y in 0..qr.width() {
                            for x in 0..qr.width() {
                                if qr[(x, y)] == qrcode::Color::Dark {
                                    let pos = rect.min
                                        + egui::vec2(
                                            (x + 4) as f32 * scale,
                                            (y + 4) as f32 * scale,
                                        );
                                    p.rect_filled(
                                        egui::Rect::from_min_size(pos, egui::Vec2::splat(scale)),
                                        0,
                                        Color32::BLACK,
                                    );
                                }
                            }
                        }
                    }
                }
                ui.separator();
                ui.heading("Nearby");
                if peers.is_empty() {
                    egui::Frame::new().fill(PANEL).stroke(egui::Stroke::new(1.0_f32, BORDER))
                        .corner_radius(10).inner_margin(egui::Margin::same(14))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.label("No nearby devices yet");
                            ui.colored_label(MUTED, "Enable receiving on the other device, or connect by address or QR.");
                        });
                }
                for peer in peers {
                    let token = invite(&peer.addr);
                    if ui
                        .selectable_label(self.target == token, &peer.name)
                        .clicked()
                    {
                        self.target = token;
                        self.recipient = Some(peer.name);
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Enter address or invitation").clicked() {
                        #[cfg(not(target_os = "android"))]
                        {
                            self.manual = !self.manual;
                        }
                        #[cfg(target_os = "android")]
                        platform::edit_target(node, &self.target);
                    }
                    #[cfg(target_os = "android")]
                    if ui.button("Scan QR").clicked() {
                        platform::scan(node);
                    }
                });
                #[cfg(not(target_os = "android"))]
                if self.manual
                    && ui
                        .add(
                            egui::TextEdit::singleline(&mut self.target)
                                .hint_text("IP:port or aerofile:// invitation")
                                .desired_width(f32::INFINITY),
                        )
                        .changed()
                    {
                    self.recipient = None;
                }
                if let Ok(routes) = node.remembered_routes()
                    && !routes.is_empty()
                {
                    ui.collapsing("Remembered devices", |ui| {
                        for (id, route) in routes {
                            let label = format!("Device {}", &id[..12]);
                            if ui.selectable_label(self.target == route, &label).clicked() {
                                self.target = route;
                                self.recipient = Some(label);
                            }
                        }
                    });
                }
                ui.separator();
                ui.heading("Send a file");
                if !self.target.trim().is_empty() {
                    ui.colored_label(
                        MUTED,
                        format!(
                            "To {}",
                            self.recipient
                                .as_deref()
                                .unwrap_or("device from address or invitation")
                        ),
                    );
                }
                if ui.button("Choose file…").clicked() {
                    platform::pick_file(node);
                }
                if let Some(path) = file {
                    ui.label(path.file_name().unwrap_or_default().to_string_lossy());
                    if ui
                        .add_enabled(
                            !self.target.is_empty() && node.slot.available_permits() > 0,
                            egui::Button::new(
                                RichText::new("Send file").color(BACKGROUND),
                            )
                            .fill(BLUE)
                            .stroke(egui::Stroke::NONE),
                        )
                        .clicked()
                    {
                        let target = self.target.clone();
                        let n = node.clone();
                        self.core.rt.spawn(async move {
                            if let Err(e) = async {
                                let addr = resolve(&target).await?;
                                n.send(
                                    addr,
                                    path,
                                    target.trim().parse::<std::net::SocketAddr>().is_ok(),
                                )
                                .await
                            }
                            .await
                            {
                                n.note(format!("{e:#}"));
                            }
                        });
                    }
                }
                if !status.is_empty() {
                    ui.separator();
                    ui.heading("Transfer");
                    if paused { ui.colored_label(AMBER, status); }
                    else if completed.is_some() && status == "Received and verified" { ui.colored_label(GREEN, status); }
                    else { ui.label(status); }
                }
                if !code.is_empty() {
                    ui.label(format!("Compare on both devices   {code}"));
                    if verify_sender {
                        ui.horizontal(|ui| {
                            for (label, confirmed) in [("Codes match", true), ("Cancel", false)] {
                                if ui.button(label).clicked()
                                    && let Some(answer) =
                                        node.view.lock().unwrap().verify_sender.take()
                                {
                                    let _ = answer.send(confirmed);
                                }
                            }
                        });
                    }
                    if let Some(target) = trust_target
                        && !verify_sender
                        && !node.trusted(target.id)
                        && ui.button("Codes match · remember this device").clicked()
                        && let Err(e) = node.remember_route(&target)
                    {
                        node.note(e.to_string());
                    }
                }
                if let Some((done, total)) = progress {
                    ui.add(
                        egui::ProgressBar::new(done as f32 / total.max(1) as f32)
                            .fill(BLUE)
                            .text(format!("{done} / {total} bytes")),
                    );
                }
                if paused {
                    if let Some((done, total)) = progress {
                        ui.colored_label(AMBER, format!("{} bytes remaining", total.saturating_sub(done)));
                    }
                    if ui.button("Continue on mobile data").clicked() {
                        node.allow_meter();
                    }
                }
                if let Some(p) = completed
                    && ui.button("Open received file").clicked()
                    && let Err(e) = platform::open(&p)
                {
                    node.note(e.to_string())
                }
            });
        });
        if let Some((name, size, peer, code)) = request {
            let mut window = egui::Window::new("Incoming file")
                .collapsible(false)
                .resizable(false);
            if ctx.screen_rect().width() < 560. {
                window = window.anchor(egui::Align2::CENTER_BOTTOM, [0., -10.]);
            }
            window.show(ctx, |ui| {
                ui.heading(name.as_str());
                ui.label(format!("{size} bytes"));
                ui.label(format!("Sender   {}", &peer.to_string()[..12]));
                if node.trusted(peer) {
                    ui.colored_label(GREEN, "Remembered device");
                } else {
                    ui.label(format!("Compare on both devices   {code}"));
                    ui.checkbox(&mut self.remember, "Codes match · remember this device");
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !selecting_destination,
                            egui::Button::new("Accept and save…"),
                        )
                        .clicked()
                    {
                        if self.remember
                            && let Err(e) = node.remember(peer)
                        {
                            node.note(e.to_string());
                            return;
                        }
                        self.remember = false;
                        node.view.lock().unwrap().selecting_destination = true;
                        platform::destination(&name, node);
                    }
                    if ui
                        .add_enabled(!selecting_destination, egui::Button::new("Decline"))
                        .clicked()
                    {
                        self.remember = false;
                        if let Some(r) = node.view.lock().unwrap().request.take() {
                            let _ = r.answer.send(None);
                        }
                    }
                });
            });
        } else {
            self.remember = false;
        }
    }
}
