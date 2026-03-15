#![windows_subsystem = "windows"]

use eframe::egui;
use walkdir::WalkDir;
use std::path::PathBuf;
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;
use serde_json::Value;
use std::fs;
use rayon::prelude::*;
use std::sync::{
    Arc,
    Mutex,
    atomic::{AtomicUsize, Ordering},
};
use std::cell::Cell;

// ===== Supported UI Languages =====
// Language codes must match lang/*.json filenames.
const LANGUAGES: &[(&str, &str)] = &[
    ("en", "English"),
    ("ja", "日本語"),
];

// ===== Per-image output destination (for mixed file+folder drops) =====
#[derive(Clone)]
enum OutputDest {
    SameDir,
    Folder {
        webp_dir: Option<PathBuf>,
        avif_dir: Option<PathBuf>,
        root: PathBuf,
    },
}

// ===== Config directory (for language persistence) =====
// Returns a platform-appropriate config directory
// (APPDATA / Library/Application Support / XDG_CONFIG_HOME or ~/.config)
fn config_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var("APPDATA").ok().map(PathBuf::from)
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var("HOME")
            .ok()
            .map(|h| PathBuf::from(h).join("Library/Application Support"))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        std::env::var("XDG_CONFIG_HOME")
            .ok()
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var("HOME").ok().map(|h| PathBuf::from(h).join(".config"))
            })
    }
    .map(|p| p.join("img2avifwebp"))
}

fn config_path() -> Option<PathBuf> {
    config_dir().map(|p| p.join("config.json"))
}

// ===== Load saved language setting =====
fn load_saved_lang() -> Option<String> {
    let path = config_path()?;
    let text = fs::read_to_string(path).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    let code = v.get("lang")?.as_str()?;
    let valid = LANGUAGES.iter().any(|(c, _)| *c == code);
    if valid {
        Some(code.to_string())
    } else {
        None
    }
}

// ===== Save language setting =====
fn save_lang(code: &str) {
    if let Some(dir) = config_dir() {
        let _ = fs::create_dir_all(&dir);
        if let Some(path) = config_path() {
            let v = serde_json::json!({ "lang": code });
            let _ = fs::write(path, v.to_string());
        }
    }
}

// ===== Application Entry Point =====
fn main() -> eframe::Result<()> {

    // Limit Rayon threads to half of logical CPUs
    let threads = std::thread::available_parallelism()
        .map(|n| std::cmp::max(1, n.get() / 2))
        .unwrap_or(1);

    rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build_global()
        .ok();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([240.0, 320.0])
            .with_min_inner_size([240.0, 320.0]),
        ..Default::default()
    };

    eframe::run_native(
        "img2avifwebp",
        options,
        Box::new(|cc| {
            setup_fonts(&cc.egui_ctx);
            Ok(Box::new(MyApp::default()))
        }),
    )
}

// ===== Application State =====
struct MyApp {

    export_webp: bool,
    export_avif: bool,

    always_on_top: bool,

    lang: Value,
    lang_code: String,

    show_confirm: bool,
    pending_images_with_dest: Vec<(PathBuf, OutputDest)>,

    status_message: String,

    progress_total: usize,
    progress_done: Arc<AtomicUsize>,
    encoding_error: Arc<Mutex<Option<String>>>,

    encoding: bool,
}

// ===== Default application state =====
impl Default for MyApp {
    fn default() -> Self {

        let lang_code = load_saved_lang().unwrap_or_else(|| "en".to_string());
        let lang = load_lang(&lang_code)
            .or_else(|| load_lang("en"))
            .expect("lang/en.json must exist");

        let status_message = tr(&lang, "status_ready");

        Self {
            export_webp: true,
            export_avif: true,
            always_on_top: false,

            lang,
            lang_code,

            show_confirm: false,
            pending_images_with_dest: Vec::new(),

            status_message,

            progress_total: 0,
            progress_done: Arc::new(AtomicUsize::new(0)),
            encoding_error: Arc::new(Mutex::new(None)),
            encoding: false,
        }
    }
}

// ===== Collect images with per-image output destination =====
fn collect_images_with_dest(
    dropped_files: &[egui::DroppedFile],
    export_webp: bool,
    export_avif: bool,
) -> Vec<(PathBuf, OutputDest)> {

    let mut out = Vec::new();

    for file in dropped_files {

        let Some(path) = &file.path else { continue };

        if path.is_file() {

            if is_image(path) {
                out.push((path.to_path_buf(), OutputDest::SameDir));
            }

            continue;
        }

        if path.is_dir() {

            let (webp_dir, avif_dir) = if let (Some(parent), Some(name)) = (
                path.parent(),
                path.file_name().map(|n| n.to_string_lossy().into_owned()),
            ) {
                let w = export_webp.then(|| parent.join(format!("{}_webp", name)));
                let a = export_avif.then(|| parent.join(format!("{}_avif", name)));
                (w, a)
            } else {
                (None, None)
            };

            let dest = OutputDest::Folder {
                webp_dir,
                avif_dir,
                root: path.to_path_buf(),
            };

            for entry in WalkDir::new(path).into_iter().filter_map(|e| e.ok()) {

                let p = entry.path();

                if p.is_file() && is_image(p) {
                    out.push((p.to_path_buf(), dest.clone()));
                }

            }

        }

    }

    out
}

// ===== Start encoding job =====
// Runs encoding in a background thread so the GUI stays responsive.
// Actual image processing is parallelized using Rayon.
fn start_encoding(
    images_with_dest: Vec<(PathBuf, OutputDest)>,
    export_webp: bool,
    export_avif: bool,
    progress: Arc<AtomicUsize>,
    errors: Arc<Mutex<Option<String>>>,
) {

    std::thread::spawn(move || {

        images_with_dest.par_iter().for_each(|(path, dest)| {

            encode_image(path, dest, export_webp, export_avif, &errors);

            progress.fetch_add(1, Ordering::Relaxed);

        });

    });

}

struct ConfirmConditions {
    same_dir_multi: bool,
    has_overwrite_risk: bool,
}

// ===== Compute confirmation conditions =====
fn compute_confirm_conditions(
    images_with_dest: &[(PathBuf, OutputDest)],
    export_webp: bool,
    export_avif: bool,
) -> ConfirmConditions {

    // Multiple files going to original directories?
    let same_dir_multi = images_with_dest
        .iter()
        .filter(|(_, d)| matches!(d, OutputDest::SameDir))
        .count() > 1;

    // Detect existing output files / folders that would be overwritten
    let mut existing_files = 0usize;
    let mut existing_folders = false;

    for (path, dest) in images_with_dest {

        if export_webp {
            let out = webp_output_path(path, dest);
            if out.exists() {
                existing_files += 1;
            }
            if let OutputDest::Folder { webp_dir, .. } = dest {
                if let Some(dir) = webp_dir {
                    if dir.exists() {
                        existing_folders = true;
                    }
                }
            }
        }

        if export_avif {
            let out = avif_output_path(path, dest);
            if out.exists() {
                existing_files += 1;
            }
            if let OutputDest::Folder { avif_dir, .. } = dest {
                if let Some(dir) = avif_dir {
                    if dir.exists() {
                        existing_folders = true;
                    }
                }
            }
        }
    }

    let has_overwrite_risk = existing_files > 0 || existing_folders;

    ConfirmConditions {
        same_dir_multi,
        has_overwrite_risk,
    }
}

// ===== Compute output paths =====
fn webp_output_path(path: &std::path::Path, dest: &OutputDest) -> std::path::PathBuf {
    match dest {
        OutputDest::SameDir => path.with_extension("webp"),
        OutputDest::Folder { webp_dir, root, .. } => {
            if let Some(dir) = webp_dir {
                if let Ok(rel) = path.strip_prefix(root) {
                    dir.join(rel).with_extension("webp")
                } else {
                    dir.join(path.file_stem().unwrap_or_default()).with_extension("webp")
                }
            } else {
                path.with_extension("webp")
            }
        }
    }
}

fn avif_output_path(path: &std::path::Path, dest: &OutputDest) -> std::path::PathBuf {
    match dest {
        OutputDest::SameDir => path.with_extension("avif"),
        OutputDest::Folder { avif_dir, root, .. } => {
            if let Some(dir) = avif_dir {
                if let Ok(rel) = path.strip_prefix(root) {
                    dir.join(rel).with_extension("avif")
                } else {
                    dir.join(path.file_stem().unwrap_or_default()).with_extension("avif")
                }
            } else {
                path.with_extension("avif")
            }
        }
    }
}

// ===== Supported image formats =====
// Extensions we allow to pass to the encoders.
fn is_image(path: &std::path::Path) -> bool {

    if let Some(ext) = path.extension() {

        let ext = ext.to_string_lossy().to_lowercase();

        return matches!(
            ext.as_str(),
            "jpg" | "jpeg" | "png" | "bmp" | "tiff" | "webp" | "avif" | "gif"
        );
    }

    false
}

// ===== Execute external encoders =====
fn encode_image(
    path: &std::path::Path,
    dest: &OutputDest,
    webp: bool,
    avif: bool,
    errors: &Arc<Mutex<Option<String>>>,
) {

    if webp {

        let output = webp_output_path(path, dest);

        if let Some(parent) = output.parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        let mut cmd = Command::new("cwebp");
        cmd.arg("-q").arg("80").arg("-mt").arg(path).arg("-o").arg(&output);
        #[cfg(windows)]
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        let out = cmd.output();

        if out.as_ref().map(|o| !o.status.success()).unwrap_or(true) {
            if let Ok(mut e) = errors.lock() {
                if e.is_none() {
                    *e = Some("WebP encoding failed (is cwebp installed?)".to_string());
                }
            }
        }
    }

    if avif {

        let output = avif_output_path(path, dest);

        if let Some(parent) = output.parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        let mut cmd = Command::new("avifenc");
        cmd.arg("--jobs").arg("1").arg(path).arg(&output);
        #[cfg(windows)]
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        let out = cmd.output();

        if out.as_ref().map(|o| !o.status.success()).unwrap_or(true) {
            if let Ok(mut e) = errors.lock() {
                if e.is_none() {
                    *e = Some("AVIF encoding failed (is avifenc installed?)".to_string());
                }
            }
        }
    }
}

// ===== Translation helper =====
fn tr(lang: &Value, key: &str) -> String {
    lang.get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

// ===== Configure system font =====
// egui's default fonts have poor CJK coverage,
// so we try to load a system font depending on the OS.
fn setup_fonts(ctx: &egui::Context) {

    let mut fonts = egui::FontDefinitions::default();

    #[cfg(target_os = "windows")]
    let font_path = "C:\\Windows\\Fonts\\YuGothM.ttc";

    #[cfg(target_os = "macos")]
    let font_path = "/System/Library/Fonts/Hiragino Sans GB.ttc";

    #[cfg(target_os = "linux")]
    let font_path = "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc";

    if let Ok(font) = std::fs::read(font_path) {

        fonts.font_data.insert(
            "system".to_owned(),
            egui::FontData::from_owned(font).into(),
        );

        fonts.families
            .get_mut(&egui::FontFamily::Proportional)
            .unwrap()
            .insert(0, "system".to_owned());

        fonts.families
            .get_mut(&egui::FontFamily::Monospace)
            .unwrap()
            .insert(0, "system".to_owned());

        ctx.set_fonts(fonts);
    }
}

// ===== Load language JSON =====
fn load_lang(code: &str) -> Option<Value> {
    let path = format!("lang/{}.json", code);
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

// ===== Main GUI Update Loop =====
impl eframe::App for MyApp {

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {

        let dropped_files = ctx.input(|i| i.raw.dropped_files.clone());

        if !dropped_files.is_empty() && !self.encoding {

            let images_with_dest = collect_images_with_dest(
                &dropped_files,
                self.export_webp,
                self.export_avif,
            );

            if !self.export_webp && !self.export_avif {
                self.status_message = tr(&self.lang, "no_format");
                return;
            }

            if images_with_dest.is_empty() {
                return;
            }

            let cond = compute_confirm_conditions(
                &images_with_dest,
                self.export_webp,
                self.export_avif,
            );

            // Show confirmation when multiple files go to same dir OR when overwrite may occur
            let show_confirm_dialog = cond.same_dir_multi || cond.has_overwrite_risk;

            if show_confirm_dialog {

                self.pending_images_with_dest = images_with_dest;
                self.show_confirm = true;

            } else {

                self.progress_total = images_with_dest.len();
                self.progress_done = Arc::new(AtomicUsize::new(0));
                self.encoding = true;
                *self.encoding_error.lock().unwrap() = None;

                start_encoding(
                    images_with_dest,
                    self.export_webp,
                    self.export_avif,
                    self.progress_done.clone(),
                    self.encoding_error.clone(),
                );
            }
        }

        // Control window "always on top" state
        ctx.send_viewport_cmd(
            egui::ViewportCommand::WindowLevel(
                if self.always_on_top {
                    egui::WindowLevel::AlwaysOnTop
                } else {
                    egui::WindowLevel::Normal
                }
            )
        );

        // ===== Status Bar =====
        egui::TopBottomPanel::bottom("status_bar")
            .exact_height(32.0)
            .show(ctx, |ui| {

                let line = ui.text_style_height(&egui::TextStyle::Body);
                ui.add_space((ui.available_height() - line) * 0.5 + 2.0);

                ui.horizontal(|ui| {
                    ui.label(&self.status_message);
                });

            });

        // ===== Control Panel =====
        egui::TopBottomPanel::bottom("controls").show(ctx, |ui| {

            ui.add_space(8.0);

            ui.horizontal(|ui| {

                ui.checkbox(&mut self.export_webp, "WebP");
                ui.checkbox(&mut self.export_avif, "AVIF");

                ui.checkbox(
                    &mut self.always_on_top,
                    tr(&self.lang, "always_on_top")
                );

            });

            egui::ComboBox::from_id_salt("lang_selector")
                .selected_text(tr(&self.lang, "lang_name"))
                .show_ui(ui, |ui| {

                    for (code, name) in LANGUAGES {

                        if ui.selectable_label(self.lang_code == *code, *name).clicked() {

                            if let Some(new_lang) = load_lang(code) {
                                self.lang_code = (*code).to_string();
                                self.lang = new_lang;
                                save_lang(&self.lang_code);
                                self.status_message = tr(&self.lang, "status_ready");
                            }

                        }

                    }

                });

            ui.add_space(8.0);
        });

        // ===== Drag & Drop Area =====
        egui::CentralPanel::default().show(ctx, |ui| {

            ui.vertical_centered(|ui| {

                let space = (ui.available_height() - 120.0) * 0.5;
                if space > 0.0 { ui.add_space(space); }

                ui.heading(tr(&self.lang, "drop_title"));

                ui.add_space(10.0);

                let rest_y = ui.style().spacing.item_spacing.y;
                ui.style_mut().spacing.item_spacing.y = 0.0;

                ui.strong(tr(&self.lang, "drop_folder"));
                ui.add_space(-4.0);
                ui.label(tr(&self.lang, "drop_folder_desc"));

                ui.style_mut().spacing.item_spacing.y = rest_y;

                ui.add_space(8.0);

                ui.style_mut().spacing.item_spacing.y = 0.0;

                ui.strong(tr(&self.lang, "supported_formats"));
                ui.add_space(-4.0);
                ui.label(tr(&self.lang, "supported_ext"));

                ui.style_mut().spacing.item_spacing.y = rest_y;

            });
        });

        // ===== Confirmation dialog =====
        if self.show_confirm {

            let convert_clicked = Cell::new(false);
            let cancel_clicked = Cell::new(false);

            let title = tr(&self.lang, "batch_title");

            // Re-evaluate conditions based on pending images
            let cond = compute_confirm_conditions(
                &self.pending_images_with_dest,
                self.export_webp,
                self.export_avif,
            );

            let convert_label = tr(&self.lang, "convert");
            let cancel_label = tr(&self.lang, "cancel");

            egui::Window::new(title)
                .id(egui::Id::new("batch_confirm_dialog"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {

                    if cond.same_dir_multi {
                        ui.label(tr(&self.lang, "same_dir_warning"));
                    }

                    if cond.has_overwrite_risk {
                        ui.label(tr(&self.lang, "overwrite_warning"));
                    }

                    ui.horizontal(|ui| {

                        if ui.button(convert_label).clicked() {
                            convert_clicked.set(true);
                        }

                        if ui.button(cancel_label).clicked() {
                            cancel_clicked.set(true);
                        }

                    });

                });

            if convert_clicked.get() {

                let images_with_dest = std::mem::take(&mut self.pending_images_with_dest);

                self.show_confirm = false;

                self.progress_total = images_with_dest.len();
                self.progress_done = Arc::new(AtomicUsize::new(0));

                self.encoding = true;

                *self.encoding_error.lock().unwrap() = None;

                start_encoding(
                    images_with_dest,
                    self.export_webp,
                    self.export_avif,
                    self.progress_done.clone(),
                    self.encoding_error.clone(),
                );

            } else if cancel_clicked.get() {

                self.show_confirm = false;
                self.pending_images_with_dest.clear();

                self.status_message = tr(&self.lang, "status_ready");

            }
        }

        // ===== Progress Tracking =====
        if self.encoding {

            let done = self.progress_done.load(Ordering::Relaxed);

            let template = tr(&self.lang, "status_encoding");

            self.status_message = template
                .replace("{done}", &done.to_string())
                .replace("{total}", &self.progress_total.to_string());

            if done >= self.progress_total {

                self.encoding = false;

                if let Ok(mut err) = self.encoding_error.lock() {

                    if let Some(msg) = err.take() {
                        self.status_message = msg;
                    } else {
                        self.status_message = tr(&self.lang, "status_done");
                    }

                } else {

                    self.status_message = tr(&self.lang, "status_done");

                }
            }

            ctx.request_repaint();
        }
    }
}