mod appearance;
#[cfg(not(target_os = "android"))]
mod desktop_ui;
#[cfg(not(target_os = "android"))]
use desktop_ui as ui;
mod engine;
#[cfg(not(target_os = "android"))]
mod instance;
mod platform;
#[cfg(target_os = "android")]
mod ui;
use anyhow::Result;
use std::sync::Arc;
struct AppCore {
    node: Arc<engine::Engine>,
    rt: tokio::runtime::Runtime,
    discovery: Option<platform::Discovery>,
}
impl AppCore {
    fn start() -> Result<Arc<Self>> {
        let rt = tokio::runtime::Runtime::new()?;
        let node = rt.block_on(engine::Engine::start(platform::root()?, Default::default()))?;
        let discovery = platform::Discovery::start(node.clone())
            .map_err(|e| node.note(format!("Nearby discovery unavailable: {e}")))
            .ok();
        Ok(Arc::new(Self {
            node,
            rt,
            discovery,
        }))
    }
}
fn launch(options: eframe::NativeOptions, app: eframe::AppCreator<'_>) -> eframe::Result {
    eframe::run_native("AeroFile", options, app)
}
#[cfg(not(target_os = "android"))]
pub fn desktop() -> eframe::Result {
    // Resolved here because the running window has its own working directory.
    let files: Vec<_> = std::env::args_os()
        .skip(1)
        .filter_map(|path| std::path::absolute(path).ok())
        .collect();
    let instance = engine::configured_port()
        .and_then(|port| instance::claim(&platform::root()?, port, &files))
        .map_err(|e| eframe::Error::AppCreation(e.into()))?;
    let primary = match instance {
        instance::Launch::Open(primary) => primary,
        instance::Launch::HandedOver => return Ok(()),
    };
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_app_id("aerofile")
            .with_inner_size([780., 640.])
            .with_min_inner_size([360., 440.]),
        ..Default::default()
    };
    launch(
        options,
        Box::new(|cc| {
            let core = AppCore::start()?;
            if !files.is_empty() {
                core.node.add_files(files, 0);
            }
            let (opened, later_launches) = std::sync::mpsc::channel();
            if let Some(primary) = primary {
                let node = core.node.clone();
                let ctx = cc.egui_ctx.clone();
                // Files are added here, not in the UI, which may not repaint while hidden.
                primary.serve(move |files| {
                    let added = (!files.is_empty()).then(|| {
                        let first = node.view.lock().unwrap().files.is_empty();
                        node.add_files(files, 0);
                        first
                    });
                    let _ = opened.send(added);
                    ctx.request_repaint();
                });
            }
            Ok(Box::new(ui::App::new(core, &cc.egui_ctx, later_launches)))
        }),
    )
}
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: android_activity::AndroidApp) {
    platform::activity(&app);
    let options = eframe::NativeOptions {
        android_app: Some(app),
        ..Default::default()
    };
    let app: eframe::AppCreator =
        Box::new(|cc| Ok(Box::new(ui::App::new(platform::core()?, &cc.egui_ctx))));
    if let Err(e) = launch(options, app) {
        eprintln!("AeroFile: {e}");
    }
}

#[cfg(target_os = "android")]
fn batch_actions(
    ui: &mut eframe::egui::Ui,
    rt: &tokio::runtime::Runtime,
    node: &Arc<engine::Engine>,
    batches: &[(String, String)],
) {
    for (id, label) in batches {
        ui.horizontal_wrapped(|ui| {
            ui.label(label);
            let idle = node.slot.available_permits() > 0;
            for (label, resume) in [("Resume", true), ("Discard", false)] {
                if ui
                    .add_enabled(idle, eframe::egui::Button::new(label))
                    .clicked()
                {
                    let id = id.clone();
                    let node = node.clone();
                    rt.spawn(async move {
                        let result = if resume {
                            node.resume_batch(id).await
                        } else {
                            node.discard_batch(&id)
                        };
                        if let Err(error) = result {
                            node.note(format!("{error:#}"));
                        }
                    });
                }
            }
        });
    }
}
