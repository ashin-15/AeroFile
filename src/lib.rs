mod appearance;
#[cfg(not(target_os = "android"))]
mod desktop_ui;
#[cfg(not(target_os = "android"))]
use desktop_ui as ui;
mod engine;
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
fn launch(options: eframe::NativeOptions) -> eframe::Result {
    eframe::run_native(
        "AeroFile",
        options,
        Box::new(|cc| {
            #[cfg(not(target_os = "android"))]
            let core = AppCore::start()?;
            #[cfg(not(target_os = "android"))]
            if let Some(path) = std::env::args_os().nth(1) {
                let path = std::path::absolute(path)?;
                if path.is_file() {
                    core.node.add_files(vec![path], 0);
                } else {
                    core.node.view.lock().unwrap().selection_notice =
                        "The supplied path is not a regular file".into();
                }
            }
            #[cfg(target_os = "android")]
            let core = platform::core()?;
            Ok(Box::new(ui::App::new(core, &cc.egui_ctx)))
        }),
    )
}
#[cfg(not(target_os = "android"))]
pub fn desktop() -> eframe::Result {
    launch(eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_app_id("aerofile")
            .with_inner_size([780., 640.])
            .with_min_inner_size([360., 440.]),
        ..Default::default()
    })
}
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: android_activity::AndroidApp) {
    platform::activity(&app);
    let options = eframe::NativeOptions {
        android_app: Some(app),
        ..Default::default()
    };
    if let Err(e) = launch(options) {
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
