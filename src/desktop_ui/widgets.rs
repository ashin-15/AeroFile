use super::*;
use egui::{Align2, Pos2, Response, Sense, Shape, Ui, pos2, vec2};

pub(super) trait Action {
    fn activated(&self, ui: &Ui) -> bool;
}
impl Action for Response {
    fn activated(&self, ui: &Ui) -> bool {
        let response = self;
        if response.has_focus() {
            ui.painter().rect_stroke(
                response.rect.expand(2.),
                8.,
                Stroke::new(1.5_f32, FOCUS),
                egui::StrokeKind::Inside,
            );
        }
        if response.gained_focus() {
            response.scroll_to_me(None);
        }
        response.clicked()
    }
}
pub(super) fn link(label: &str) -> Button<'_> {
    Button::new(RichText::new(label).size(12.).color(FOCUS)).frame(false)
}
pub(super) fn headline(ui: &mut Ui, label: &str) {
    ui.label(bold(
        label,
        if compact_window(ui.ctx()) { 20. } else { 24. },
    ));
}
pub(super) fn property(ui: &mut Ui, label: &str, value: &str) {
    ui.horizontal_wrapped(|ui| {
        muted(ui, label);
        let label = bold(value, 13.);
        if value.chars().count() as f32 * 8. <= ui.available_width() {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(label);
            });
        } else {
            ui.add(egui::Label::new(label).wrap());
        }
    });
}
/// Asks a screen reader to read this when it appears or changes. Tab never reaches plain text, so
/// a result or a code to compare would otherwise go unheard.
pub(super) fn announce(response: &Response) {
    response.ctx.accesskit_node_builder(response.id, |node| {
        node.set_live(egui::accesskit::Live::Polite)
    });
}
pub(super) fn comparison(ui: &mut Ui, prompt: &str, code: &str) {
    muted(ui, prompt);
    announce(&ui.label(bold(wording::code(code), 24.).color(FOCUS)));
}
pub(super) fn count(n: usize) -> String {
    format!("{n} file{}", if n == 1 { "" } else { "s" })
}
pub(super) fn summary(files: &[SelectedFile]) -> String {
    let total = files.iter().fold(0u64, |sum, f| sum.saturating_add(f.size));
    format!("{} · {}", count(files.len()), size_label(total))
}
pub(super) fn steps(ui: &mut Ui, step: Step) {
    let compact = compact_window(ui.ctx());
    let (r, progress) = ui.allocate_exact_size(vec2(ui.available_width(), 24.), Sense::hover());
    let current = step as usize;
    let titles = ["Files", "Device", "Review"];
    name(
        &progress,
        egui::WidgetType::Label,
        &format!("Step {} of 3: {}", current + 1, titles[current]),
    );
    let space = (r.width() - if compact { 218. } else { 242. }) / 2.;
    let mut x = r.left();
    let y = r.center().y;
    let p = ui.painter();
    for (i, label) in titles.iter().enumerate() {
        let active = i == current;
        let done = i < current;
        let color = if active { FOCUS } else { MUTED };
        let center = pos2(x + 11., y);
        p.circle(
            center,
            11.,
            if active {
                SELECTED
            } else if done {
                Color32::from_rgb(38, 54, 59)
            } else {
                CANVAS
            },
            Stroke::new(1.0_f32, if active { FOCUS } else { BORDER }),
        );
        p.text(
            center,
            Align2::CENTER_CENTER,
            if done {
                "\u{f00c}".into()
            } else {
                (i + 1).to_string()
            },
            FontId::proportional(12.),
            if done { GREEN } else { color },
        );
        x += if compact { 27. } else { 30. };
        p.text(
            pos2(x, y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(if compact { 11. } else { 12. }),
            color,
        );
        x += if compact { 45. } else { 50. };
        if i < 2 {
            p.hline(x + 3. ..=x + space - 8., y, Stroke::new(1.0_f32, BORDER));
            x += space;
        }
    }
}

pub(super) fn empty(ui: &mut Ui, page: Page, title: &str, message: &str, action: &str) -> bool {
    ui.add_space((ui.available_height() * 0.5 - 115.).max(0.));
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 12.;
        badge(ui, page.icon(), FOCUS);
        headline(ui, title);
        if !message.is_empty() {
            muted(ui, message);
        }
        ui.add(if page == Page::Transfers {
            link(action)
        } else {
            primary(action)
        })
        .activated(ui)
    })
    .inner
}
pub(super) fn badge(ui: &mut Ui, icon: &str, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(54.), Sense::hover());
    ui.painter()
        .circle_filled(rect.center(), 27., color.gamma_multiply(0.14));
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(23.),
        color,
    );
}
pub(super) fn device_row(ui: &mut Ui, device: &str, selected: bool) -> Response {
    let label = bold(format!("\u{f0c1}  {device}"), 13.).color(if selected { FOCUS } else { TEXT });
    let button = Button::new((
        label,
        egui::Atom::grow(),
        RichText::new(if selected { "\u{f00c}" } else { "" }).color(FOCUS),
    ))
    .fill(if selected { SELECTED } else { PANEL })
    .stroke(Stroke::new(1.0_f32, if selected { FOCUS } else { BORDER }))
    .wrap();
    let response = ui.add_sized([ui.available_width(), 54.], button);
    name_selected(&response, selected, device);
    response.on_hover_text(device)
}
pub(super) fn files<'a>(
    ui: &mut Ui,
    files: &'a [SelectedFile],
    editable: bool,
) -> Option<&'a Path> {
    let mut remove = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 6.;
        for (i, file) in files.iter().enumerate() {
            if i != 0 {
                ui.separator();
            }
            let name = file.path.file_name().unwrap_or_default().to_string_lossy();
            if ui
                .push_id(&file.path, |ui| {
                    local_file_row(ui, &name, file.size, editable, Some(&file.path))
                })
                .inner
            {
                remove = Some(file.path.as_path());
            }
        }
    });
    remove
}
pub(super) fn file_row(ui: &mut Ui, name: &str, size: u64, editable: bool) -> bool {
    local_file_row(ui, name, size, editable, None)
}
fn local_file_row(ui: &mut Ui, name: &str, size: u64, editable: bool, path: Option<&Path>) -> bool {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.;
        let photo = matches!(
            name.rsplit('.')
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str(),
            "png" | "jpg" | "jpeg" | "webp" | "gif"
        );
        let (r, _) = ui.allocate_exact_size(Vec2::splat(30.), Sense::hover());
        ui.painter().rect_filled(r, 7, SELECTED);
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            if photo { "\u{f03e}" } else { "\u{f15b}" },
            FontId::proportional(15.),
            if photo { GREEN } else { FOCUS },
        );
        let w = (ui.available_width() - if editable { 130. } else { 88. }).max(65.);
        ui.allocate_ui_with_layout(
            vec2(w, 30.),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_width(w);
                let label = ui.add(egui::Label::new(bold(name, 13.)).wrap());
                if let Some(path) = path {
                    label.on_hover_text(path.display().to_string());
                }
            },
        );
        ui.label(RichText::new(size_label(size)).color(MUTED).size(12.));
        editable && {
            let remove =
                ui.add(Button::new(RichText::new("×").size(17.).color(MUTED)).frame(false));
            crate::appearance::name(&remove, egui::WidgetType::Button, &format!("Remove {name}"));
            remove
                .on_hover_text(format!(
                    "Remove {}",
                    path.unwrap_or_else(|| Path::new(name)).display()
                ))
                .activated(ui)
        }
    })
    .inner
}

pub(super) fn drop_area(ui: &mut Ui, enabled: bool) -> Response {
    let size = vec2(
        ui.available_width(),
        if compact_window(ui.ctx()) { 185. } else { 210. },
    );
    let response = ui.add_enabled(
        enabled,
        Button::new("")
            .min_size(size)
            .corner_radius(14)
            .fill(Color32::from_rgb(38, 49, 74)),
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, "Choose files")
    });
    let r = response.rect;
    let p = ui.painter();
    let center = r.center();
    if response.has_focus() || response.hovered() {
        p.rect_stroke(
            r,
            14.,
            Stroke::new(2.0_f32, FOCUS),
            egui::StrokeKind::Inside,
        );
    }
    postcard(p, center - vec2(0., 44.));
    p.text(
        center + vec2(0., 13.),
        Align2::CENTER_CENTER,
        "Drop files here",
        FontId::new(
            if compact_window(ui.ctx()) { 18. } else { 22. },
            bold_family(),
        ),
        TEXT,
    );
    let button = egui::Rect::from_center_size(center + vec2(0., 58.), vec2(160., 37.));
    p.rect_filled(button, 8, PRIMARY);
    p.text(
        button.center(),
        Align2::CENTER_CENTER,
        if enabled {
            "\u{f07c}  Choose files…"
        } else {
            "Choosing…"
        },
        FontId::new(13., bold_family()),
        RAIL,
    );
    response
}
fn postcard(p: &egui::Painter, center: Pos2) {
    let point = |x: f32, y: f32| center + vec2(x, y);
    let polygon = |coords: &[(f32, f32)], fill, stroke| {
        p.add(Shape::convex_polygon(
            coords.iter().map(|&(x, y)| point(x, y)).collect(),
            fill,
            stroke,
        ));
    };
    polygon(
        &[(-48., -16.), (11., -29.), (21., 16.), (-39., 29.)],
        SELECTED,
        Stroke::new(1.6_f32, PRIMARY),
    );
    polygon(
        &[(-43., -13.), (8., -24.), (15., 7.), (-36., 18.)],
        Color32::from_rgb(53, 73, 108),
        Stroke::NONE,
    );
    p.circle_filled(point(-29., -6.), 4., FOCUS);
    polygon(
        &[(-37., 13.), (-27., 3.), (-14., 13.), (-36., 18.)],
        PRIMARY,
        Stroke::NONE,
    );
    polygon(&[(-29., 16.), (-9., -9.), (11., 8.)], PRIMARY, Stroke::NONE);
    polygon(
        &[(7., -23.), (31., -19.), (43., -4.), (36., 32.), (-2., 25.)],
        Color32::from_rgb(38, 53, 82),
        Stroke::new(1.6_f32, PRIMARY),
    );
    p.line_segment(
        [point(31., -19.), point(29., -6.)],
        Stroke::new(1.5_f32, PRIMARY),
    );
    p.line_segment(
        [point(29., -6.), point(43., -4.)],
        Stroke::new(1.5_f32, PRIMARY),
    );
    for i in 0..3 {
        let a = point(11. - i as f32, 1. + i as f32 * 7.);
        p.line_segment(
            [
                a,
                a + vec2(if i == 2 { 13. } else { 22. }, if i == 2 { 2. } else { 4. }),
            ],
            Stroke::new(1.8_f32, PRIMARY),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Approved accessibility work: painted and icon-only controls are announced by name.
    #[test]
    fn approved_painted_controls_have_spoken_names() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        configure_style(&ctx);
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                steps(ui, Step::Device);
                device_row(ui, "Pixel 9", true);
                file_row(ui, "report.pdf", 2048, true);
            });
        });
        let update = output.platform_output.accesskit_update.expect("tree");
        let names: Vec<_> = update
            .nodes
            .iter()
            .filter_map(|(_, node)| node.label().or_else(|| node.value()))
            .collect();
        for expected in ["Step 2 of 3: Device", "Pixel 9", "Remove report.pdf"] {
            assert!(names.contains(&expected), "{expected} not in {names:?}");
        }
        // Icon glyphs sit in Unicode's private use area, which a screen reader cannot pronounce.
        assert!(
            !names
                .iter()
                .any(|name| name.chars().any(|c| ('\u{e000}'..='\u{f8ff}').contains(&c))),
            "{names:?}"
        );
    }
}
