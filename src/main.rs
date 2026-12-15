#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use reqwest::blocking::Client;
use roxmltree::Document;
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::Mutex,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc,
    },
    thread,
    time::Duration,
};

const LOGO_WHITE: &[u8] = include_bytes!("../assets/logo-w.png");
const BG: egui::Color32 = egui::Color32::from_rgb(20, 23, 29);
const SIDE: egui::Color32 = egui::Color32::from_rgb(20, 23, 29);
const ROW: egui::Color32 = egui::Color32::from_rgb(28, 32, 41);
const BORDER: egui::Color32 = egui::Color32::from_rgb(42, 47, 58);
const ACCENT: egui::Color32 = egui::Color32::from_rgb(83, 172, 106);
const MUTED: egui::Color32 = egui::Color32::from_rgb(136, 144, 158);

const DEFAULT_URL: &str = "";

#[cfg(windows)]
mod native_menu {
    use std::{ffi::c_void, sync::atomic::{AtomicBool, AtomicU32, Ordering}};

    type Handle = *mut c_void;
    type SubclassProc = unsafe extern "system" fn(Handle, u32, usize, isize, usize, usize) -> isize;
    const MF_STRING: u32 = 0;
    const MF_POPUP: u32 = 0x0010;
    const WM_COMMAND: u32 = 0x0111;
    const MENU_FR: u32 = 1001;
    const MENU_EN: u32 = 1002;
    const MENU_CLEAR: u32 = 2001;
    const MENU_QUIT: u32 = 3001;
    static INSTALLED: AtomicBool = AtomicBool::new(false);
    static ACTION: AtomicU32 = AtomicU32::new(0);
    static LANGUAGE: AtomicU32 = AtomicU32::new(0);

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetActiveWindow() -> Handle;
        fn GetUserDefaultUILanguage() -> u16;
        fn CreateMenu() -> Handle;
        fn CreatePopupMenu() -> Handle;
        fn AppendMenuW(menu: Handle, flags: u32, id: usize, text: *const u16) -> i32;
        fn SetMenu(window: Handle, menu: Handle) -> i32;
        fn DrawMenuBar(window: Handle) -> i32;
        fn DefSubclassProc(window: Handle, message: u32, wparam: usize, lparam: isize) -> isize;
    }
    #[link(name = "comctl32")]
    unsafe extern "system" {
        fn SetWindowSubclass(window: Handle, callback: Option<SubclassProc>, id: usize, data: usize) -> i32;
    }
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(window: Handle, attribute: u32, value: *const c_void, size: u32) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> Handle;
        fn GetProcAddress(module: Handle, name: *const u8) -> *mut c_void;
    }

    unsafe fn set_dark_menu_mode() {
        // uxtheme exports these by ordinal on Windows 10 1809+.
        let module_name: Vec<u16> = "uxtheme.dll".encode_utf16().chain(Some(0)).collect();
        let module = unsafe { GetModuleHandleW(module_name.as_ptr()) };
        if module.is_null() { return; }
        let preferred_mode = unsafe { GetProcAddress(module, 135usize as *const u8) };
        if !preferred_mode.is_null() {
            let set_mode: unsafe extern "system" fn(i32) -> i32 = unsafe { std::mem::transmute(preferred_mode) };
            unsafe { set_mode(2); } // ForceDark
        }
    }

    unsafe fn flush_menu_themes() {
        let module_name: Vec<u16> = "uxtheme.dll".encode_utf16().chain(Some(0)).collect();
        let module = unsafe { GetModuleHandleW(module_name.as_ptr()) };
        if module.is_null() { return; }
        let flush_themes = unsafe { GetProcAddress(module, 136usize as *const u8) };
        if !flush_themes.is_null() {
            let flush: unsafe extern "system" fn() = unsafe { std::mem::transmute(flush_themes) };
            unsafe { flush(); }
        }
    }

    fn wide(text: &str) -> Vec<u16> { text.encode_utf16().chain(Some(0)).collect() }

    pub fn default_english() -> bool {
        let language_id = unsafe { GetUserDefaultUILanguage() };
        (language_id & 0x03ff) != 0x000c
    }

    unsafe fn add(menu: Handle, flags: u32, id: usize, text: &str) {
        let text = wide(text);
        unsafe { AppendMenuW(menu, flags, id, text.as_ptr()); }
    }
    unsafe extern "system" fn menu_proc(window: Handle, message: u32, wparam: usize, lparam: isize, _id: usize, _data: usize) -> isize {
        if message == WM_COMMAND {
            match (wparam & 0xffff) as u32 {
                MENU_FR => { LANGUAGE.store(0, Ordering::Relaxed); return 0; }
                MENU_EN => { LANGUAGE.store(1, Ordering::Relaxed); return 0; }
                MENU_CLEAR | MENU_QUIT => { ACTION.store((wparam & 0xffff) as u32, Ordering::Relaxed); return 0; }
                _ => {}
            }
        }
        unsafe { DefSubclassProc(window, message, wparam, lparam) }
    }

    pub fn install() {
        if INSTALLED.load(Ordering::Relaxed) { return; }
        // Keep the initial menu selection in sync with the OS language before
        // the app reads it back into its UI state.
        LANGUAGE.store(default_english() as u32, Ordering::Relaxed);
        unsafe {
            set_dark_menu_mode();
            let window = GetActiveWindow();
            if window.is_null() { return; }
            let dark_mode: i32 = 1;
            // DWMWA_USE_IMMERSIVE_DARK_MODE (20); Windows versions that do not
            // support it simply keep their system-defined menu appearance.
            DwmSetWindowAttribute(window, 20, &dark_mode as *const _ as *const c_void, std::mem::size_of_val(&dark_mode) as u32);
            let root = CreateMenu();
            let file = CreatePopupMenu();
            let edit = CreatePopupMenu();
            let view = CreatePopupMenu();
            let help = CreatePopupMenu();
            if [root, file, edit, view, help].iter().any(|h| h.is_null()) { return; }
            add(file, MF_STRING, MENU_QUIT as usize, "Quitter");
            add(edit, MF_STRING, MENU_CLEAR as usize, "Effacer le journal");
            add(view, MF_STRING, MENU_FR as usize, "Français");
            add(view, MF_STRING, MENU_EN as usize, "English");
            add(help, MF_STRING, 0, "S3 Downloader");
            add(root, MF_POPUP, file as usize, "Fichier");
            add(root, MF_POPUP, edit as usize, "Modifier");
            add(root, MF_POPUP, view as usize, "Affichage");
            add(root, MF_POPUP, help as usize, "Aide");
            if SetMenu(window, root) == 0 { return; }
            flush_menu_themes();
            if SetWindowSubclass(window, Some(menu_proc), 1, 0) == 0 { return; }
            DrawMenuBar(window);
            INSTALLED.store(true, Ordering::Relaxed);
        }
    }

    pub fn selected_english() -> bool { LANGUAGE.load(Ordering::Relaxed) == 1 }
    pub fn take_action() -> u32 { ACTION.swap(0, Ordering::Relaxed) }
    pub const CLEAR: u32 = MENU_CLEAR;
    pub const QUIT: u32 = MENU_QUIT;
}

enum Event {
    Log(String),
    ValidationFinished { valid: bool, message: String },
    Found(usize),
    Progress { current: usize, total: usize },
    Finished { downloaded: usize, skipped: usize, failed: usize, cancelled: bool },
}

struct App {
    base_url: String,
    destination: PathBuf,
    exclusions: String,
    extensions: String,
    parallelism: usize,
    logs: Vec<String>,
    receiver: Option<Receiver<Event>>,
    cancel: Option<Arc<AtomicBool>>,
    running: bool,
    checking: bool,
    total: usize,
    current: usize,
    summary: Option<String>,
    logo: Option<egui::TextureHandle>,
    english: bool,
}

impl Default for App {
    fn default() -> Self {
        Self {
            base_url: DEFAULT_URL.into(),
            destination: std::env::current_dir().unwrap_or_default().join("s3"),
            exclusions: String::new(),
            extensions: String::new(),
            parallelism: 8,
            logs: Vec::new(),
            receiver: None,
            cancel: None,
            running: false,
            checking: false,
            total: 0,
            current: 0,
            summary: None,
            logo: None,
            english: {
                #[cfg(windows)]
                { native_menu::default_english() }
                #[cfg(not(windows))]
                { false }
            },
        }
    }
}

impl App {
    fn validate_source(&mut self) {
        let url = self.base_url.trim().trim_end_matches('/').to_owned();
        if url.is_empty() {
            self.logs.push("[ERREUR] L’adresse source est obligatoire.".into());
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.receiver = Some(rx);
        self.checking = true;
        thread::spawn(move || {
            let result = (|| -> Result<String, String> {
                let client = Client::builder().user_agent("S3-Image-Downloader/1.0").build().map_err(|e| e.to_string())?;
                let response = client.get(format!("{url}/")).query(&[("max-keys", "1")]).send().map_err(|e| e.to_string())?;
                let status = response.status();
                if !status.is_success() { return Err(format!("Le serveur répond avec le statut HTTP {status}.")); }
                let body = response.text().map_err(|e| e.to_string())?;
                let doc = Document::parse(&body).map_err(|_| "Réponse reçue, mais le XML du bucket est invalide.".to_owned())?;
                if doc.root_element().tag_name().name() != "ListBucketResult" {
                    return Err("Le serveur ne renvoie pas une réponse de listing S3 valide.".into());
                }
                Ok("Le bucket répond correctement et son listing S3 est valide.".into())
            })();
            let (valid, message) = match result { Ok(message) => (true, message), Err(message) => (false, message) };
            let _ = tx.send(Event::ValidationFinished { valid, message });
        });
    }

    fn start(&mut self) {
        let url = self.base_url.trim().trim_end_matches('/').to_owned();
        let destination = self.destination.clone();
        let exclusions: Vec<String> = self.exclusions.lines()
            .map(|line| line.trim().replace('\\', "/"))
            .filter(|line| !line.is_empty())
            .map(|line| if line.ends_with('/') { line } else { format!("{line}/") })
            .collect();
        let extensions: Vec<String> = self.extensions
            .split(|c: char| c == ',' || c.is_whitespace() || c == ';')
            .map(|ext| ext.trim().trim_start_matches('*').to_ascii_lowercase())
            .filter(|ext| !ext.is_empty())
            .map(|ext| if ext.starts_with('.') { ext } else { format!(".{ext}") })
            .collect();
        let parallelism = self.parallelism.clamp(1, 32);
        if url.is_empty() {
            self.logs.push("L’adresse source est obligatoire.".into());
            return;
        }
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        thread::spawn(move || download_all(url, destination, exclusions, extensions, parallelism, tx, worker_cancel));
        self.receiver = Some(rx);
        self.cancel = Some(cancel);
        self.running = true;
        self.current = 0;
        self.total = 0;
        self.summary = None;
        self.logs.clear();
    }

    fn receive_events(&mut self) {
        let mut done = false;
        if let Some(rx) = &self.receiver {
            while let Ok(event) = rx.try_recv() {
                match event {
                    Event::Log(line) => self.logs.push(line),
                    Event::ValidationFinished { valid, message } => {
                        self.checking = false;
                        let message = if self.english {
                            if valid { "The bucket responds correctly and returns a valid S3 listing.".to_owned() }
                            else { format!("Bucket validation failed: {message}") }
                        } else { message };
                        self.logs.push(format!("{} {message}", if valid { "[OK]" } else if self.english { "[ERROR]" } else { "[ERREUR]" }));
                        done = true;
                    }
                    Event::Found(total) => self.total = total,
                    Event::Progress { current, total } => {
                        self.current = current;
                        self.total = total;
                    }
                    Event::Finished { downloaded, skipped, failed, cancelled } => {
                        self.summary = Some(if self.english {
                            format!("{} · Downloaded: {downloaded} · Already up to date: {skipped} · Errors: {failed}", if cancelled { "Download stopped" } else { "Download complete" })
                        } else if cancelled {
                            format!("Téléchargement interrompu · Fichiers téléchargés : {downloaded} · Déjà à jour : {skipped} · Erreurs : {failed}")
                        } else {
                            format!("Téléchargement terminé · Fichiers téléchargés : {downloaded} · Déjà à jour : {skipped} · Erreurs : {failed}")
                        });
                        done = true;
                    }
                }
            }
        }
        if done {
            self.running = false;
            self.receiver = None;
            self.cancel = None;
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(windows)]
        {
            native_menu::install();
            self.english = native_menu::selected_english();
            match native_menu::take_action() {
                native_menu::CLEAR => self.logs.clear(),
                native_menu::QUIT => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                _ => {}
            }
        }
        self.receive_events();
        if self.running { ctx.request_repaint_after(Duration::from_millis(150)); }
        let mut style = (*ctx.style()).clone();
        style.visuals = egui::Visuals::dark();
        style.visuals.window_fill = SIDE;
        style.visuals.panel_fill = BG;
        style.visuals.extreme_bg_color = ROW;
        style.visuals.selection.bg_fill = egui::Color32::from_rgb(42, 86, 53);
        style.visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, BORDER);
        style.visuals.widgets.inactive.weak_bg_fill = egui::Color32::from_rgb(34, 39, 50);
        style.visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(34, 39, 50);
        style.visuals.widgets.hovered.weak_bg_fill = egui::Color32::from_rgb(46, 53, 68);
        style.visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, ACCENT);
        style.visuals.widgets.active.weak_bg_fill = egui::Color32::from_rgb(42, 86, 53);
        for widget in [
            &mut style.visuals.widgets.noninteractive,
            &mut style.visuals.widgets.inactive,
            &mut style.visuals.widgets.hovered,
            &mut style.visuals.widgets.active,
            &mut style.visuals.widgets.open,
        ] {
            widget.corner_radius = egui::CornerRadius::same(8);
        }
        style.spacing.item_spacing = egui::vec2(10.0, 9.0);
        style.spacing.button_padding = egui::vec2(12.0, 7.0);
        style.text_styles.insert(egui::TextStyle::Heading, egui::FontId::proportional(22.0));
        style.text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(14.5));
        style.text_styles.insert(egui::TextStyle::Button, egui::FontId::proportional(14.5));
        style.text_styles.insert(egui::TextStyle::Small, egui::FontId::proportional(12.0));
        ctx.set_style(style);
        let muted = MUTED;
        let text = egui::Color32::from_rgb(226, 232, 240);
        let card = SIDE;
        let blue = ACCENT;
        let en = self.english;
        if self.logo.is_none() {
            if let Ok(image) = image::load_from_memory(LOGO_WHITE) {
                let rgba = image.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let color_image = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                self.logo = Some(ctx.load_texture("app-logo", color_image, egui::TextureOptions::LINEAR));
            }
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::ZERO))
            .show(ctx, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
            let page = ui.available_rect_before_wrap();
            let header_width = page.width();
            let header_height = 84.0;
            let header_rect = egui::Rect::from_min_size(page.min, egui::vec2(header_width, header_height));
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(header_rect), |header_ui| {
              header_ui.set_clip_rect(header_rect);
              egui::Frame::new().fill(SIDE).stroke(egui::Stroke::new(1.0_f32, BORDER)).corner_radius(egui::CornerRadius::ZERO).inner_margin(egui::Margin::symmetric(22, 18)).show(header_ui, |ui| {
                ui.set_min_width((header_width - 44.0).max(0.0));
                ui.horizontal(|ui| {
                    if let Some(logo) = &self.logo { ui.add(egui::Image::new(logo).fit_to_exact_size(egui::vec2(48.0, 48.0))); }
                    ui.add_space(16.0);
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(if en { "File downloads" } else { "Téléchargement des fichiers" }).size(20.0).strong().color(text));
                        ui.add_space(3.0);
                        ui.label(egui::RichText::new(if en { "Download files from an S3 bucket" } else { "Télécharger des fichiers d’un bucket S3" }).color(muted));
                    });
                });
              });
            });
            ui.columns(2, |cols| {
                let config_inner_width = (cols[0].available_width() - 36.0).max(0.0);
                let journal_inner_width = (cols[1].available_width() - 32.0).max(0.0);
                let panel_height = cols[0].available_height();
                egui::Frame::new().fill(card).stroke(egui::Stroke::new(1.0_f32, BORDER)).corner_radius(egui::CornerRadius::ZERO).inner_margin(egui::Margin::same(18)).show(&mut cols[0], |ui| {
                    ui.set_min_width(config_inner_width);
                    ui.set_max_width(config_inner_width);
                    ui.set_min_height((panel_height - 36.0).max(0.0));
                    ui.label(egui::RichText::new(if en { "Source" } else { "Source" }).size(16.0).strong().color(text));
                    ui.label(egui::RichText::new(if en { "Bucket URL to download from" } else { "Adresse du bucket à télécharger" }).small().color(muted));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        // Largeur extérieure du cadre ; retrancher ses 20 px de marge,
                        // le bouton de 84 px et l’espace de 6 px pour rester dans la colonne.
                        let source_field_width = (config_inner_width - 110.0).max(100.0);
                        egui::Frame::new()
                            .fill(ROW)
                            .stroke(egui::Stroke::new(1.0_f32, BORDER))
                            .corner_radius(egui::CornerRadius::same(7))
                            .inner_margin(egui::Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.set_min_width(source_field_width);
                                ui.set_max_width(source_field_width);
                                ui.set_min_height(16.0);
                                ui.add_enabled(!self.running && !self.checking,
                                    egui::TextEdit::singleline(&mut self.base_url)
                                        .hint_text("https://…")
                                        .frame(false)
                                        .desired_width((source_field_width - 20.0).max(80.0))
                                );
                            });
                        ui.add_space(6.0);
                        let check_label = if self.checking { if en { "Checking…" } else { "Test…" } } else if en { "Verify" } else { "Vérifier" };
                        if ui.add_enabled(!self.running && !self.checking, egui::Button::new(check_label).min_size(egui::vec2(84.0, 36.0))).clicked() {
                            self.validate_source();
                        }
                    });
                    ui.add_space(16.0);
                    ui.label(egui::RichText::new(if en { "Destination" } else { "Destination" }).size(16.0).strong().color(text));
                    ui.label(egui::RichText::new(if en { "Local folder for downloaded files" } else { "Emplacement local des fichiers" }).small().color(muted));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let path_text = self.destination.to_string_lossy().to_string();
                        let path_width = (ui.available_width() - 118.0).max(100.0);
                        egui::Frame::new()
                            .fill(ROW)
                            .stroke(egui::Stroke::new(1.0_f32, BORDER))
                            .corner_radius(egui::CornerRadius::same(7))
                            .inner_margin(egui::Margin::symmetric(10, 9))
                            .show(ui, |ui| {
                                // La hauteur minimale est celle du contenu ; les marges du cadre
                                // ajoutent 18 px pour obtenir 34 px au total, comme le bouton.
                                ui.set_min_height(16.0);
                                ui.set_min_width(path_width);
                                ui.set_max_width(path_width);
                                ui.add(egui::Label::new(
                                    egui::RichText::new(format!("📁  {path_text}")).color(text).size(12.5),
                                ).truncate()).on_hover_text(&path_text);
                            });
                        ui.add_space(6.0);
                        if ui.add_enabled(!self.running, egui::Button::new(if en { "Browse…" } else { "Parcourir…" }).min_size(egui::vec2(94.0, 34.0))).clicked() {
                            if let Some(path) = rfd::FileDialog::new().set_directory(&self.destination).pick_folder() { self.destination = path; }
                        }
                    });
                    ui.add_space(16.0);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(if en { "Excluded folders" } else { "Exclus" }).size(16.0).strong().color(text));
                        ui.add_space(8.0);
                        let count = self.exclusions.lines().filter(|s| !s.trim().is_empty()).count();
                        ui.label(egui::RichText::new(if en { format!("{count} folders") } else { format!("{count} dossiers") }).small().color(muted));
                    });
                    ui.label(egui::RichText::new(if en { "One path per line, relative to the bucket." } else { "Un chemin par ligne, relatif au bucket." }).small().color(muted));
                    ui.add_space(8.0);
                    ui.add_enabled(!self.running, egui::TextEdit::multiline(&mut self.exclusions).font(egui::TextStyle::Monospace).desired_width(config_inner_width).desired_rows(5).hint_text("exemple/dossier/"));
                    ui.add_space(12.0);
                    ui.label(egui::RichText::new(if en { "File extensions (optional)" } else { "Extensions (facultatif)" }).size(14.0).strong().color(text));
                    ui.label(egui::RichText::new(if en { "Leave empty to download all files." } else { "Laisser vide pour télécharger tous les fichiers." }).small().color(muted));
                    ui.add_space(6.0);
                    ui.add_enabled(!self.running, egui::TextEdit::singleline(&mut self.extensions)
                        .desired_width(config_inner_width)
                        .hint_text(".png, .jpg, .pdf"));
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(if en { "Simultaneous downloads" } else { "Téléchargements simultanés" }).small().color(muted));
                        ui.add_space(6.0);
                        ui.label(egui::RichText::new(self.parallelism.to_string()).small().strong().color(ACCENT));
                    });
                    ui.add_enabled_ui(!self.running, |ui| {
                        ui.add_sized(egui::vec2(config_inner_width, 18.0), egui::Slider::new(&mut self.parallelism, 1..=32).show_value(false));
                    });
                    ui.add_space(12.0);
                    let button = if self.running {
                        egui::Button::new(if en { "Stop download" } else { "Arrêter le téléchargement" }).fill(egui::Color32::from_rgb(185, 28, 28)).min_size(egui::vec2(config_inner_width, 42.0))
                    } else {
                        egui::Button::new(egui::RichText::new(if en { "Download files" } else { "Télécharger les fichiers" }).strong().color(BG)).fill(ACCENT).min_size(egui::vec2(config_inner_width, 42.0))
                    };
                    if ui.add(button).clicked() {
                        if self.running { if let Some(flag) = &self.cancel { flag.store(true, Ordering::Relaxed); } }
                        else { self.start(); }
                    }
                    if self.running {
                        ui.add_space(8.0);
                        let ratio = if self.total == 0 { 0.0 } else { self.current as f32 / self.total as f32 };
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(format!("{:.0} %", ratio * 100.0)).strong().color(ACCENT));
                            ui.add_space(6.0);
                            ui.label(egui::RichText::new(if en { "Progress" } else { "Progression" }).small().color(muted));
                        });
                        let (bar_rect, _) = ui.allocate_exact_size(
                            egui::vec2(config_inner_width, 12.0),
                            egui::Sense::hover(),
                        );
                        let radius = egui::CornerRadius::same(6);
                        ui.painter().rect_filled(bar_rect, radius, ROW);
                        if ratio > 0.0 {
                            let fill_width = (bar_rect.width() * ratio.clamp(0.0, 1.0))
                                .max(bar_rect.height())
                                .min(bar_rect.width());
                            let fill_rect = egui::Rect::from_min_max(
                                bar_rect.min,
                                egui::pos2(bar_rect.left() + fill_width, bar_rect.bottom()),
                            );
                            ui.painter().rect_filled(fill_rect, radius, ACCENT);
                        }
                        ui.label(egui::RichText::new(if en { format!("{} of {} files", self.current, self.total) } else { format!("{} sur {} fichiers", self.current, self.total) }).small().color(muted));
                    }
                    if let Some(summary) = &self.summary {
                        ui.add_space(6.0);
                        ui.label(egui::RichText::new(summary).small().color(muted));
                    }
                });
                egui::Frame::new().fill(card).stroke(egui::Stroke::new(1.0_f32, BORDER)).corner_radius(egui::CornerRadius::ZERO).inner_margin(egui::Margin::same(16)).show(&mut cols[1], |ui| {
                    ui.set_min_width(journal_inner_width);
                    ui.set_max_width(journal_inner_width);
                    ui.set_min_height((panel_height - 32.0).max(0.0));
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new(if en { "Activity log" } else { "Journal" }).size(17.0).strong().color(text));
                            ui.label(egui::RichText::new(if en { if self.running { "Live activity" } else { "Recent activity" } } else if self.running { "Activité en temps réel" } else { "Activité récente" }).small().color(muted));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(egui::RichText::new(format!("{}", self.logs.len())).small().color(blue));
                        });
                    });
                    ui.separator();
                    let journal_scroll_height = (ui.available_height() - 8.0).max(0.0);
                    egui::ScrollArea::vertical().max_height(journal_scroll_height).auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
                        if self.logs.is_empty() {
                            ui.add_space((ui.available_height() * 0.4).max(32.0));
                            ui.vertical_centered(|ui| {
                                ui.label(egui::RichText::new(if en { "Waiting to start" } else { "En attente du démarrage" }).size(15.0).strong().color(text));
                                ui.label(egui::RichText::new(if en { "Download activity will appear here." } else { "Les étapes du téléchargement apparaîtront ici." }).small().color(muted));
                            });
                        }
                        for line in &self.logs {
                            let color = if line.contains("[ERREUR]") || line.starts_with("Erreur") { egui::Color32::from_rgb(248, 113, 113) }
                                else if line.contains("[MODIFIÉ]") { egui::Color32::from_rgb(251, 191, 36) }
                                else if line.contains("[OK]") { egui::Color32::from_rgb(74, 222, 128) }
                                else { muted };
                            ui.add_space(3.0);
                            ui.label(egui::RichText::new(line).color(color).size(12.0));
                        }
                    });
                    ui.add_space(8.0);
                });
            });
        });
    }
}
fn send(tx: &Sender<Event>, line: impl Into<String>) {
    let _ = tx.send(Event::Log(line.into()));
}

#[derive(Clone, Debug)]
struct RemoteFile { key: String, etag: String, size: u64, modified: String }

#[derive(Clone, Debug)]
struct RemoteMeta { etag: String, size: u64, modified: String }

impl RemoteMeta {
    fn matches(&self, file: &RemoteFile) -> bool {
        self.etag == file.etag && self.size == file.size && self.modified == file.modified
    }
}

fn download_all(base_url: String, output: PathBuf, exclusions: Vec<String>, extensions: Vec<String>, parallelism: usize, tx: Sender<Event>, cancel: Arc<AtomicBool>) {
    let mut downloaded = 0;
    let mut skipped = 0;
    let mut failed = 0;
    let mut cancelled = false;
    let client = match Client::builder().user_agent("S3-Image-Downloader/1.0").build() {
        Ok(c) => c,
        Err(e) => { send(&tx, format!("Erreur de configuration HTTP : {e}")); let _ = tx.send(Event::Finished { downloaded, skipped, failed: 1, cancelled }); return; }
    };
    let result = (|| -> Result<Vec<RemoteFile>, String> {
        send(&tx, "Lecture du bucket…");
        std::fs::create_dir_all(&output).map_err(|e| format!("Création du dossier impossible : {e}"))?;
        let mut keys = Vec::new();
        let mut marker: Option<String> = None;
        let mut page = 0;
        loop {
            if cancel.load(Ordering::Relaxed) { break; }
            page += 1;
            send(&tx, format!("Lecture de la page {page}…"));
            let mut request = client.get(format!("{base_url}/")).query(&[("max-keys", "1000")]);
            if let Some(ref m) = marker { request = request.query(&[("marker", m)]); }
            let body = request.send().and_then(|r| r.error_for_status()).and_then(|r| r.text()).map_err(|e| format!("Lecture du bucket impossible : {e}"))?;
            let doc = Document::parse(&body).map_err(|e| format!("Réponse XML invalide : {e}"))?;
            let root = doc.root_element();
            let contents: Vec<_> = root.descendants().filter(|n| n.has_tag_name("Contents")).collect();
            let mut last_key = None;
            for item in &contents {
                if let Some(node) = item.children().find(|n| n.has_tag_name("Key")) {
                    let key = node.text().unwrap_or_default().to_owned();
                    last_key = Some(key.clone());
                    // Les clés terminées par `/` sont des marqueurs de dossier S3,
                    // pas des fichiers à écrire sur le disque.
                    if !key.is_empty() && !key.ends_with('/') && !exclusions.iter().any(|prefix| key.starts_with(prefix)) {
                        let matches_extension = extensions.is_empty() || extensions.iter().any(|ext| key.to_ascii_lowercase().ends_with(ext));
                        if matches_extension {
                            let child_text = |name: &str| item.children().find(|n| n.has_tag_name(name)).and_then(|n| n.text()).unwrap_or("").trim().to_owned();
                            let etag = child_text("ETag").trim_matches('"').to_owned();
                            let size = child_text("Size").parse().unwrap_or(0);
                            let modified = child_text("LastModified");
                            keys.push(RemoteFile { key, etag, size, modified });
                        }
                    }
                }
            }
            let truncated = root.descendants().find(|n| n.has_tag_name("IsTruncated")).and_then(|n| n.text()).unwrap_or("false");
            if truncated != "true" || contents.is_empty() { break; }
            marker = last_key;
            if marker.is_none() { break; }
        }
        Ok(keys)
    })();

    let keys = match result {
        Ok(keys) => keys,
        Err(e) => { send(&tx, e); failed += 1; Vec::new() }
    };
    let total = keys.len();
    let _ = tx.send(Event::Found(total));
    send(&tx, format!("{total} fichier(s) trouvé(s)."));
    let manifest_path = output.join(".s3-image-downloader-index.tsv");
    let mut manifest = HashMap::<String, RemoteMeta>::new();
    if let Ok(contents) = std::fs::read_to_string(&manifest_path) {
        for line in contents.lines() {
            let fields: Vec<_> = line.split('\t').collect();
            if fields.len() == 4 {
                if let Ok(key) = urlencoding::decode(fields[0]) {
                    let meta = RemoteMeta { etag: fields[1].to_owned(), size: fields[2].parse().unwrap_or(0), modified: fields[3].to_owned() };
                    manifest.insert(key.into_owned(), meta);
                }
            }
        }
    }
    let manifest = Arc::new(Mutex::new(manifest));
    let manifest_file = Arc::new(Mutex::new(()));
    let remaining = Arc::new(Mutex::new(VecDeque::from(keys)));
    let counters = Arc::new(Mutex::new((0usize, 0usize, 0usize)));
    let workers = parallelism.clamp(1, 32).min(total.max(1));
    thread::scope(|scope| {
        for _ in 0..workers {
            let queue = remaining.clone();
            let counters = counters.clone();
            let client = client.clone();
            let base_url = base_url.clone();
            let output = output.clone();
            let tx = tx.clone();
            let cancel = cancel.clone();
            let manifest = manifest.clone();
            let manifest_file = manifest_file.clone();
            let manifest_path = manifest_path.clone();
            scope.spawn(move || loop {
                if cancel.load(Ordering::Relaxed) { break; }
                let key = queue.lock().ok().and_then(|mut q| q.pop_front());
                let Some(file) = key else { break; };
                let relative = PathBuf::from(file.key.replace('/', "\\"));
                let destination = output.join(relative);
                let mut counts = match counters.lock() { Ok(c) => c, Err(_) => break };
                if destination.exists() {
                    let known_same = manifest.lock().ok().and_then(|m| m.get(&file.key).cloned()).map(|m| m.matches(&file)).unwrap_or(false);
                    let legacy_same = if !known_same && file.etag.len() == 32 && !file.etag.contains('-') {
                        std::fs::read(&destination).ok().map(|bytes| format!("{:x}", md5::compute(bytes)) == file.etag).unwrap_or(false)
                    } else { false };
                    if known_same || legacy_same {
                        counts.1 += 1;
                        let _ = tx.send(Event::Progress { current: counts.0 + counts.1 + counts.2, total });
                        continue;
                    }
                }
                drop(counts);
                let was_present = destination.exists();
                let result = fetch_file(&client, &base_url, &file.key, &destination);
                let mut counts = match counters.lock() { Ok(c) => c, Err(_) => break };
                match result {
                    Ok(()) => {
                        counts.0 += 1;
                        if let Ok(mut m) = manifest.lock() { m.insert(file.key.clone(), RemoteMeta { etag: file.etag.clone(), size: file.size, modified: file.modified.clone() }); }
                        if let Ok(_guard) = manifest_file.lock() {
                            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&manifest_path) {
                                use std::io::Write;
                                let encoded = urlencoding::encode(&file.key);
                                let _ = writeln!(f, "{}\t{}\t{}\t{}", encoded, file.etag, file.size, file.modified);
                            }
                        }
                        send(&tx, format!("{} {}", if was_present { "[MODIFIÉ]" } else { "[OK]" }, file.key));
                    }
                    Err(e) => { counts.2 += 1; send(&tx, format!("[ERREUR] {} : {e}", file.key)); }
                }
                let completed = counts.0 + counts.1 + counts.2;
                let _ = tx.send(Event::Progress { current: completed, total });
            });
        }
    });
    cancelled = cancel.load(Ordering::Relaxed);
    if let Ok(counts) = counters.lock() {
        downloaded = counts.0;
        skipped = counts.1;
        failed += counts.2;
    }
    let _ = tx.send(Event::Finished { downloaded, skipped, failed, cancelled });
}

fn fetch_file(client: &Client, base_url: &str, key: &str, destination: &Path) -> Result<(), String> {
    let mut encoded = String::new();
    for (i, segment) in key.split('/').enumerate() {
        if i > 0 { encoded.push('/'); }
        encoded.push_str(&urlencoding::encode(segment));
    }
    let parent = destination.parent().ok_or("Chemin de destination invalide")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let url = format!("{base_url}/{encoded}");
    let mut last_error = String::new();
    for attempt in 0..4 {
        match client.get(&url).send() {
            Ok(response) if response.status().is_success() => match response.bytes() {
                Ok(bytes) => return std::fs::write(destination, &bytes).map_err(|e| e.to_string()),
                Err(error) => last_error = error.to_string(),
            },
            Ok(response) => {
                let status = response.status();
                last_error = format!("réponse HTTP {status}");
                if status.is_client_error() { return Err(last_error); }
            }
            Err(error) => last_error = error.to_string(),
        }
        if attempt < 3 {
            thread::sleep(Duration::from_millis(400 * (1 << attempt)));
        }
    }
    Err(format!("{last_error} (après 4 tentatives)"))
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1000.0, 800.0])
            .with_min_inner_size([900.0, 620.0])
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../assets/logo-w.png")).expect("logo-w.png invalide")),
        ..Default::default()
    };
    eframe::run_native("S3 Downloader", options, Box::new(|_| Ok(Box::<App>::default())))
}


