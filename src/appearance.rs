use eframe::egui::{self, Color32, Stroke};

/// egui's default box outline is about 1.4:1 against a panel; this is above the 3:1 a control needs.
const CHECKBOX_OUTLINE: Color32 = Color32::from_rgb(171, 179, 205);

pub(crate) fn checkbox(ui: &mut egui::Ui, checked: &mut bool, label: &str) -> egui::Response {
    ui.scope(|ui| {
        ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1.5_f32, CHECKBOX_OUTLINE);
        ui.checkbox(checked, label)
    })
    .inner
}

/// Gives a painted or icon-only control the name a screen reader announces.
pub(crate) fn name(response: &egui::Response, kind: egui::WidgetType, label: &str) {
    let enabled = response.enabled();
    response.widget_info(|| egui::WidgetInfo::labeled(kind, enabled, label));
}

/// `name` for a control that is also chosen or not.
pub(crate) fn name_selected(response: &egui::Response, selected: bool, label: &str) {
    let enabled = response.enabled();
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, enabled, selected, label)
    });
}

pub(crate) fn paint_logo(ui: &mut egui::Ui, primary: Color32, accent: Color32) {
    let (mark, _) = ui.allocate_exact_size(egui::vec2(23., 23.), egui::Sense::hover());
    let points = |vertices: &[(f32, f32)]| {
        vertices
            .iter()
            .map(|&(x, y)| mark.min + egui::vec2(x, y))
            .collect()
    };
    ui.painter().add(egui::Shape::convex_polygon(
        points(&[(11.5, 1.), (1., 22.), (8., 17.), (11.5, 8.)]),
        primary,
        Stroke::NONE,
    ));
    ui.painter().add(egui::Shape::convex_polygon(
        points(&[(11.5, 1.), (22., 22.), (15., 17.), (11.5, 8.)]),
        accent,
        Stroke::NONE,
    ));
    ui.painter().add(egui::Shape::convex_polygon(
        points(&[(6., 14.), (17., 14.), (11.5, 17.)]),
        primary,
        Stroke::NONE,
    ));
}

pub(crate) fn size_label(bytes: u64) -> String {
    const MIB: u64 = 1024 * 1024;
    const GIB: u64 = 1024 * MIB;
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..MIB => format!("{:.1} KiB", bytes as f64 / 1024.),
        MIB..GIB => format!("{:.1} MiB", bytes as f64 / MIB as f64),
        _ => format!("{:.1} GiB", bytes as f64 / GIB as f64),
    }
}

pub(crate) fn name_progress(response: &egui::Response, fraction: f32) {
    let percent = (fraction * 100.).floor().clamp(0., 100.);
    name(
        response,
        egui::WidgetType::ProgressIndicator,
        &format!("Transfer progress, {percent}%"),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(color: Color32) -> f32 {
        let linear = |value: u8| {
            let value = f32::from(value) / 255.;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(color.r()) + 0.7152 * linear(color.g()) + 0.0722 * linear(color.b())
    }

    /// Approved accessibility work: the remember-device box needs at least 3:1 against its card.
    #[test]
    fn approved_checkbox_outline_stands_out_from_the_card() {
        // The card fill and control outline both apps set.
        let panel = Color32::from_rgb(32, 35, 50);
        let ctx = egui::Context::default();
        ctx.style_mut(|style| {
            style.visuals.widgets.inactive.bg_stroke =
                Stroke::new(1.0_f32, Color32::from_rgb(55, 61, 82));
        });
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                checkbox(ui, &mut false, "Codes match");
            });
        });
        // The box is the only square the checkbox draws.
        let outline = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect)
                    if rect.rect.width() == rect.rect.height() && rect.stroke.width > 0. =>
                {
                    Some(rect.stroke.color)
                }
                _ => None,
            })
            .expect("checkbox outline");
        let ratio = (luminance(outline) + 0.05) / (luminance(panel) + 0.05);
        assert!(ratio >= 3., "{ratio}:1");
    }
}
