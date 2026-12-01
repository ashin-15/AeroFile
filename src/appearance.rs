use eframe::egui::{self, Color32, Stroke};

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
