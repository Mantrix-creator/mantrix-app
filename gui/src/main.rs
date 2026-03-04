use eframe::egui;
use mantrix_core::{AppConfig, ModelRegistry, RuntimeManager, Model};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use tokio::runtime::Runtime;

// --- Token System ---
const SURFACE_0: egui::Color32 = egui::Color32::from_rgb(26, 26, 26);
const SURFACE_1: egui::Color32 = egui::Color32::from_rgb(32, 32, 32);
const SURFACE_2: egui::Color32 = egui::Color32::from_rgb(42, 42, 42);
const SURFACE_3: egui::Color32 = egui::Color32::from_rgb(47, 47, 47);
const BORDER: egui::Color32 = egui::Color32::from_rgb(51, 51, 51);
const TEXT_PRIMARY: egui::Color32 = egui::Color32::from_rgb(242, 242, 242);
const TEXT_SECONDARY: egui::Color32 = egui::Color32::from_rgb(181, 181, 181);
const ACCENT: egui::Color32 = egui::Color32::from_rgb(41, 121, 255);
const ACCENT_HOVER: egui::Color32 = egui::Color32::from_rgb(61, 139, 255);
const DANGER: egui::Color32 = egui::Color32::from_rgb(255, 77, 79);
const SUCCESS: egui::Color32 = egui::Color32::from_rgb(61, 220, 132);

#[derive(PartialEq, Clone)]
enum Mode {
    Simple,
    Advanced,
}

#[derive(PartialEq)]
enum SettingsTab {
    General,
    Hardware,
    Models,
    Appearance,
    About,
}

#[derive(Clone)]
struct ChatMessage {
    role: String,
    content: String,
}

struct MantrixApp {
    config: AppConfig,
    registry: Arc<ModelRegistry>,
    runtime: Arc<RuntimeManager>,
    
    models: Vec<Model>,
    marketplace_models: Arc<Mutex<Vec<mantrix_core::marketplace::MarketplaceModel>>>,
    
    chat_log: Arc<Mutex<Vec<ChatMessage>>>,
    chat_input: String,
    search_query: String,
    
    is_generating: Arc<Mutex<bool>>,
    active_generation_task: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    active_blocking_task: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    auto_scroll: bool,
    
    download_status: Arc<Mutex<Option<String>>>,
    tokio_rt: Arc<Runtime>,

    show_settings: bool,
    settings_tab: SettingsTab,
    mode: Mode,
    selected_model: Option<i64>,
}

impl MantrixApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut style = egui::Style::default();
        style.visuals = egui::Visuals::dark();
        
        // Apply Global Token System
        style.visuals.window_rounding = 8.0.into();
        style.visuals.menu_rounding = 8.0.into();
        style.visuals.panel_fill = SURFACE_0;
        style.visuals.window_fill = SURFACE_1;
        style.visuals.faint_bg_color = SURFACE_2;
        style.visuals.extreme_bg_color = SURFACE_0;
        style.visuals.window_stroke = egui::Stroke::new(1.0, BORDER);
        
        style.visuals.widgets.noninteractive.bg_fill = SURFACE_1;
        style.visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, TEXT_PRIMARY);
        style.visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, BORDER);
        
        style.visuals.widgets.inactive.bg_fill = SURFACE_2;
        style.visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, TEXT_SECONDARY);
        style.visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, BORDER);
        style.visuals.widgets.inactive.rounding = 8.0.into();
        
        style.visuals.widgets.hovered.bg_fill = SURFACE_3;
        style.visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, TEXT_PRIMARY);
        style.visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, ACCENT_HOVER);
        style.visuals.widgets.hovered.rounding = 8.0.into();
        
        style.visuals.widgets.active.bg_fill = ACCENT;
        style.visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0, egui::Color32::WHITE);
        style.visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0, ACCENT);
        style.visuals.widgets.active.rounding = 8.0.into();
        
        style.visuals.selection.bg_fill = ACCENT;
        style.visuals.selection.stroke = egui::Stroke::new(1.0, TEXT_PRIMARY);
        
        cc.egui_ctx.set_style(style);
        egui_extras::install_image_loaders(&cc.egui_ctx);

        let config = AppConfig::load().expect("Failed to load config");
        let registry = Arc::new(ModelRegistry::new(&config.database_path).expect("Failed to open registry"));
        let runtime = Arc::new(RuntimeManager::new().expect("Failed to init runtime"));
        let tokio_rt = Arc::new(Runtime::new().expect("Failed to create tokio runtime"));

        let models = registry.list_models().unwrap_or_default();
        let selected_model = models.first().map(|m| m.id);

        Self {
            config,
            registry,
            runtime,
            models,
            marketplace_models: Arc::new(Mutex::new(Vec::new())),
            chat_log: Arc::new(Mutex::new(Vec::new())),
            chat_input: String::new(),
            search_query: String::new(),
            is_generating: Arc::new(Mutex::new(false)),
            active_generation_task: Arc::new(Mutex::new(None)),
            active_blocking_task: Arc::new(Mutex::new(None)),
            auto_scroll: true,
            download_status: Arc::new(Mutex::new(None)),
            tokio_rt,
            show_settings: false,
            settings_tab: SettingsTab::General,
            mode: Mode::Simple,
            selected_model,
        }
    }

    fn refresh_models(&mut self) {
        if let Ok(models) = self.registry.list_models() {
            self.models = models;
            if self.selected_model.is_none() {
                self.selected_model = self.models.first().map(|m| m.id);
            }
        }
    }

    fn scan_disk_for_models(&mut self) {
        if !self.config.models_dir.exists() {
            return;
        }
        
        // Ensure we have current models list to avoid duplicates
        if let Ok(existing_models) = self.registry.list_models() {
            let existing_paths: std::collections::HashSet<String> = existing_models.into_iter().map(|m| m.path).collect();
            
            if let Ok(entries) = std::fs::read_dir(&self.config.models_dir) {
                for entry in entries.filter_map(|e| e.ok()) {
                    let path = entry.path();
                    if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some("gguf") {
                        if let Some(path_str) = path.to_str() {
                            if !existing_paths.contains(path_str) {
                                // Add to db
                                let filename = path.file_name().unwrap_or_default().to_string_lossy().to_string();
                                let size = path.metadata().map(|m| m.len() as i64).unwrap_or(0);
                                let _ = self.registry.add_model(&filename, path_str, size, "GGUF", None);
                                
                                // Ideally we'd extract metadata here, but skipping for fast scan
                            }
                        }
                    }
                }
            }
        }
        self.refresh_models();
    }

    fn fetch_marketplace(&self) {
        let models_arc = self.marketplace_models.clone();
        self.tokio_rt.spawn(async move {
            let mp = mantrix_core::marketplace::Marketplace::new();
            if let Ok(models) = mp.fetch_models().await {
                *models_arc.lock().unwrap() = models;
            }
        });
    }

    fn stop_generation(&self) {
        if let Some(handle) = self.active_generation_task.lock().unwrap().take() {
            handle.abort();
        }
        if let Some(handle) = self.active_blocking_task.lock().unwrap().take() {
             // We can't strictly abort a spawn_blocking from proceeding intrinsically without a token,
             // but dropping the rx stream (which happens because the async handle aborted) 
             // will return an error when it tries to tx.send() next, breaking the C++ run natively.
             handle.abort();
        }
        *self.is_generating.lock().unwrap() = false;
    }

    fn draw_settings_modal(&mut self, ctx: &egui::Context) {
        let mut open = self.show_settings;
        let mut close_modal = false;
        
        let screen_rect = ctx.screen_rect();
        
        // Dim the background
        ctx.layer_painter(egui::LayerId::new(egui::Order::PanelResizeLine, egui::Id::new("dim_bg")))
            .rect_filled(screen_rect, 0.0, egui::Color32::from_black_alpha(150));
        
        egui::Window::new("⚙ Settings")
            .open(&mut open)
            .default_width(720.0)
            .default_height(500.0)
            .collapsible(false)
            .resizable(false)
            .title_bar(false) // Custom title bar
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(egui::Frame::none().fill(SURFACE_1).rounding(12.0).inner_margin(0.0).stroke(egui::Stroke::new(1.0, BORDER)))
            .show(ctx, |ui| {
                // Header
                egui::Frame::none()
                    .fill(SURFACE_2)
                    .rounding(egui::Rounding { nw: 12.0, ne: 12.0, sw: 0.0, se: 0.0 })
                    .inner_margin(16.0)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.heading(egui::RichText::new("Settings").color(TEXT_PRIMARY).size(20.0).strong());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.add(egui::Button::new(egui::RichText::new("✖").color(TEXT_SECONDARY)).fill(egui::Color32::TRANSPARENT)).clicked() {
                                    close_modal = true;
                                }
                            });
                        });
                    });
                    
                ui.separator();

                // TABS & CONTENT
                egui::SidePanel::left("settings_tabs_panel")
                    .exact_width(160.0)
                    .resizable(false)
                    .frame(egui::Frame::none().fill(SURFACE_1).inner_margin(16.0))
                    .show_inside(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 12.0;

                        let mut tab_btn = |tab: SettingsTab, label: &str| {
                            let is_selected = self.settings_tab == tab;
                            let text_color = if is_selected { TEXT_PRIMARY } else { TEXT_SECONDARY };
                            let bg_color = if is_selected { SURFACE_2 } else { egui::Color32::TRANSPARENT };
                            
                            let resp = ui.add_sized(
                                [ui.available_width(), 36.0],
                                egui::Button::new(egui::RichText::new(label).color(text_color).size(15.0))
                                    .fill(bg_color)
                            );
                            if resp.clicked() {
                                self.settings_tab = tab;
                            }
                        };

                        tab_btn(SettingsTab::General, "General");
                        tab_btn(SettingsTab::Hardware, "Hardware");
                        tab_btn(SettingsTab::Models, "Models");
                        tab_btn(SettingsTab::Appearance, "Appearance");
                        tab_btn(SettingsTab::About, "About");
                    });

                egui::CentralPanel::default()
                    .frame(egui::Frame::none().fill(SURFACE_1).inner_margin(16.0))
                    .show_inside(ui, |ui| {
                        ui.set_max_width(ui.available_width());
                        ui.set_max_height(ui.available_height());
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            match self.settings_tab {
                                SettingsTab::General => {
                                    ui.heading(egui::RichText::new("General Options").color(TEXT_PRIMARY));
                                    ui.add_space(16.0);
                                    ui.checkbox(&mut self.config.auto_start, "Auto-start on boot");
                                    ui.add_space(16.0);
                                    ui.label(egui::RichText::new("Default Interaction Mode").color(TEXT_SECONDARY));
                                    ui.add_space(8.0);
                                    ui.horizontal(|ui| {
                                        ui.selectable_value(&mut self.mode, Mode::Simple, "Simple");
                                        ui.selectable_value(&mut self.mode, Mode::Advanced, "Advanced");
                                    });
                                }
                                SettingsTab::Hardware => {
                                    ui.heading(egui::RichText::new("Hardware Profile").color(TEXT_PRIMARY));
                                    ui.add_space(16.0);
                                    ui.label(egui::RichText::new("Profile (Auto/Performance/Low RAM) feature coming in next update.").color(TEXT_SECONDARY));
                                    ui.add_space(12.0);
                                    ui.group(|ui| {
                                        ui.set_width(ui.available_width());
                                        ui.label(egui::RichText::new("GPU Layers").color(TEXT_PRIMARY).strong());
                                        ui.label(egui::RichText::new("Managed automatically based on system VRAM probing.").color(TEXT_SECONDARY));
                                        ui.add_space(8.0);
                                        ui.label(egui::RichText::new("Context Length").color(TEXT_PRIMARY).strong());
                                        ui.label(egui::RichText::new("Configured dynamically using model metadata limits.").color(TEXT_SECONDARY));
                                    });
                                }
                                SettingsTab::Models => {
                                    ui.horizontal(|ui| {
                                        ui.heading(egui::RichText::new("Manage Local Models").color(TEXT_PRIMARY));
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            if ui.button("🌐 Explore Marketplace").clicked() {
                                                self.fetch_marketplace();
                                            }
                                            if ui.button("🔄 Rescan Disks").clicked() {
                                                self.scan_disk_for_models();
                                            }
                                        });
                                    });
                                    ui.add_space(16.0);

                                    let mut models_to_remove = Vec::new();
                                    
                                    for model in &self.models {
                                        egui::Frame::none()
                                            .fill(SURFACE_2)
                                            .rounding(8.0)
                                            .inner_margin(12.0)
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.vertical(|ui| {
                                                        ui.label(egui::RichText::new(&model.name).color(TEXT_PRIMARY).strong());
                                                        ui.add_space(4.0);
                                                        ui.horizontal(|ui| {
                                                            ui.label(egui::RichText::new(format!("{:.1} GB", model.size as f64 / 1_073_741_824.0)).small().color(TEXT_SECONDARY));
                                                            ui.label(egui::RichText::new("•").small().color(TEXT_SECONDARY));
                                                            ui.label(egui::RichText::new(format!("Quant: {}", model.quantization.as_deref().unwrap_or("unknown"))).small().color(TEXT_SECONDARY));
                                                            ui.label(egui::RichText::new("•").small().color(TEXT_SECONDARY));
                                                            ui.label(egui::RichText::new(format!("Ctx: {}", model.context_size.unwrap_or(0))).small().color(TEXT_SECONDARY));
                                                        });
                                                    });
                                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                        if ui.add(egui::Button::new(egui::RichText::new("🗑").color(DANGER)).fill(egui::Color32::TRANSPARENT)).clicked() {
                                                            models_to_remove.push(model.id);
                                                        }
                                                        let is_loaded = self.runtime.is_loaded(model.id);
                                                        if is_loaded {
                                                            if ui.button(egui::RichText::new("⏏ Unload").color(DANGER)).clicked() {
                                                                self.runtime.unload_model(model.id);
                                                            }
                                                            ui.add_space(8.0);
                                                            ui.label(egui::RichText::new("✓ In VRAM").color(SUCCESS).strong());
                                                        } else {
                                                            if ui.button("▶ Load").clicked() {
                                                                let rt = self.runtime.clone();
                                                                let m = model.clone();
                                                                std::thread::spawn(move || {
                                                                    if let Err(e) = rt.load_model(m) {
                                                                        log::error!("Failed to load model from disk: {:?}", e);
                                                                    }
                                                                });
                                                            }
                                                        }
                                                    });
                                                });
                                            });
                                        ui.add_space(8.0);
                                    }

                                    for id in models_to_remove {
                                        if let Ok(_) = self.registry.remove_model(id) {
                                            self.refresh_models();
                                        }
                                    }

                                    ui.add_space(24.0);
                                    ui.heading(egui::RichText::new("HuggingFace Marketplace").color(TEXT_PRIMARY));
                                    ui.add_space(12.0);
                                    
                                    let mp_models = self.marketplace_models.lock().unwrap().clone();
                                    if mp_models.is_empty() {
                                        ui.label(egui::RichText::new("Retrieving models from network... (click Explore Marketplace if pending)").color(TEXT_SECONDARY));
                                    } else {
                                        let mut trigger_download = None;
                                        for m in mp_models {
                                            egui::Frame::none().fill(SURFACE_2).rounding(8.0).inner_margin(12.0).show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.vertical(|ui| {
                                                        ui.label(egui::RichText::new(&m.name).color(TEXT_PRIMARY).strong());
                                                        ui.add_space(4.0);
                                                        ui.label(egui::RichText::new(format!("{} • {:.1} GB", m.quantization, m.size_gb)).small().color(TEXT_SECONDARY));
                                                    });
                                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                        if ui.button(egui::RichText::new("📥 Download").color(SUCCESS)).clicked() {
                                                            trigger_download = Some((m.repo_id.clone(), m.filename.clone()));
                                                        }
                                                    });
                                                });
                                            });
                                            ui.add_space(8.0);
                                        }
                                        
                                        if let Some((repo, file)) = trigger_download {
                                            let dl_status = self.download_status.clone();
                                            *dl_status.lock().unwrap() = Some(format!("Downloading {}", file));
                                            let config = self.config.clone();
                                            let registry = self.registry.clone();
                                            let backend = self.runtime.backend();
                                            self.tokio_rt.spawn(async move {
                                                let downloader = mantrix_core::downloader::ModelDownloader::new(config, registry, backend);
                                                match downloader.download_hf_model(&repo, &file).await {
                                                    Ok(_) => *dl_status.lock().unwrap() = Some("Download Complete!".to_string()),
                                                    Err(e) => *dl_status.lock().unwrap() = Some(format!("Error: {}", e)),
                                                }
                                            });
                                        }
                                        
                                        if let Some(status) = self.download_status.lock().unwrap().clone() {
                                            ui.add_space(10.0);
                                            let color = if status.contains("Complete") { SUCCESS } else if status.starts_with("Error") { DANGER } else { ACCENT };
                                            ui.label(egui::RichText::new(&status).color(color).strong());
                                        }
                                    }
                                }
                                SettingsTab::Appearance => {
                                    ui.heading(egui::RichText::new("Appearance & Theme").color(TEXT_PRIMARY));
                                    ui.add_space(16.0);
                                    ui.label(egui::RichText::new("Mantrix strictly employs a unified Modern Dark theme designed specifically for developer focus. Light mode is intentionally omitted.").color(TEXT_SECONDARY));
                                }
                                SettingsTab::About => {
                                    ui.heading(egui::RichText::new("Mantrix 1.0").color(TEXT_PRIMARY));
                                    ui.add_space(16.0);
                                    ui.label(egui::RichText::new("Private AI. Fast. Offline. Beautiful.").color(ACCENT).size(16.0).strong());
                                    ui.add_space(12.0);
                                    ui.label(egui::RichText::new("Built entirely for seamless, uncompromised desktop execution without the enterprise bloat.").color(TEXT_SECONDARY));
                                }
                            }
                        });
                    });
            });

        if close_modal || !open {
            self.show_settings = false;
        }
    }
}

impl eframe::App for MantrixApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Enforce repaint pacing if generating to save CPU/GPU cycles but feel smooth
        let is_generating = *self.is_generating.lock().unwrap();
        if is_generating {
            ctx.request_repaint_after(std::time::Duration::from_millis(16)); // ~60fps smooth flush
        }

        // --- TOP BAR (48px) ---
        let top_frame = egui::Frame::none()
            .fill(SURFACE_0)
            .inner_margin(egui::Margin::symmetric(16.0, 6.0));
            
        egui::TopBottomPanel::top("top_bar").exact_height(48.0).frame(top_frame).show(ctx, |ui| {
            ui.horizontal(|ui| {
                // Logo
                ui.allocate_ui(egui::vec2(140.0, 36.0), |ui| {
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Image::new(egui::include_image!("../../assets/logo.png")).max_height(28.0).rounding(14.0));
                        ui.add_space(8.0);
                        ui.heading(egui::RichText::new("Mantrix").size(20.0).strong().color(TEXT_PRIMARY));
                    });
                });

                // Model Selector (260px)
                ui.allocate_ui(egui::vec2(260.0, 36.0), |ui| {
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let selected_name = if let Some(id) = self.selected_model {
                            self.models.iter().find(|m| m.id == id).map(|m| m.name.clone()).unwrap_or_else(|| "Select Model".to_string())
                        } else {
                            "Select a Model".to_string()
                        };
                        
                        egui::ComboBox::from_id_source("model_selector")
                            .width(260.0)
                            .selected_text(egui::RichText::new(selected_name).color(TEXT_PRIMARY))
                            .show_ui(ui, |ui| {
                                for model in &self.models {
                                    let is_loaded = self.runtime.is_loaded(model.id);
                                    let label = if is_loaded { format!("{} (Loaded)", model.name) } else { model.name.clone() };
                                    ui.selectable_value(&mut self.selected_model, Some(model.id), label);
                                }
                            });
                    });
                });

                // Right Side Tools
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let settings_btn = ui.add(egui::Button::new(egui::RichText::new("⚙").size(20.0).color(TEXT_SECONDARY)).fill(egui::Color32::TRANSPARENT));
                    if settings_btn.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if settings_btn.clicked() {
                        self.show_settings = true;
                    }
                    ui.add_space(24.0);
                    
                    // Simple / Advanced Toggle
                    egui::Frame::none().fill(SURFACE_1).rounding(8.0).inner_margin(4.0).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.selectable_value(&mut self.mode, Mode::Simple, "Simple");
                            ui.selectable_value(&mut self.mode, Mode::Advanced, "Advanced");
                        });
                    });
                });
            });
            // Bottom 1px Divider
            let rect = ui.max_rect();
            ui.painter().line_segment(
                [egui::pos2(rect.min.x, rect.max.y), egui::pos2(rect.max.x, rect.max.y)],
                egui::Stroke::new(1.0, BORDER)
            );
        });

        // --- LEFT SIDEBAR (260px) ---
        let sidebar_frame = egui::Frame::none()
            .fill(SURFACE_0)
            .inner_margin(16.0);
            
        egui::SidePanel::left("sidebar").exact_width(260.0).frame(sidebar_frame).show(ctx, |ui| {
            let new_chat_btn = ui.add_sized(
                [ui.available_width(), 40.0], 
                egui::Button::new(egui::RichText::new("+ New Chat").color(TEXT_PRIMARY).strong())
                    .fill(ACCENT)
            );
            if new_chat_btn.hovered() { ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
            if new_chat_btn.clicked() {
                self.chat_log.lock().unwrap().clear();
                self.stop_generation();
            }
            
            ui.add_space(16.0);
            
            // Search Input
            ui.add_sized(
                [ui.available_width(), 34.0],
                egui::TextEdit::singleline(&mut self.search_query)
                    .hint_text("Search Chats...")
                    .margin(egui::vec2(10.0, 8.0))
            );
            ui.add_space(16.0);
            
            // Conversation List
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.label(egui::RichText::new("Conversations").color(TEXT_SECONDARY).small().strong());
                ui.add_space(8.0);
                
                // Placeholder - empty state
                ui.label(egui::RichText::new("No recent chats.").italics().color(SURFACE_3));
            });
            
            ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                ui.add_space(8.0);
                let manage_btn = ui.add_sized([ui.available_width(), 36.0], egui::Button::new(egui::RichText::new("📦 Manage Models").color(TEXT_SECONDARY)).fill(egui::Color32::TRANSPARENT));
                if manage_btn.hovered() { ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
                if manage_btn.clicked() {
                    self.show_settings = true;
                    self.settings_tab = SettingsTab::Models;
                }
                ui.add_space(8.0);
                ui.separator();
            });
            
            // Right Sidebar Divider
            let rect = ui.max_rect();
            ui.painter().line_segment(
                [egui::pos2(rect.max.x, rect.min.y), egui::pos2(rect.max.x, rect.max.y)],
                egui::Stroke::new(1.0, BORDER)
            );
        });

        // --- MAIN CHAT AREA ---
        let central_frame = egui::Frame::none().fill(SURFACE_1);
        egui::CentralPanel::default().frame(central_frame).show(ctx, |ui| {
            // INPUT AREA (Bottom)
            egui::TopBottomPanel::bottom("input_area")
                .frame(egui::Frame::none().fill(SURFACE_1).inner_margin(egui::Margin::symmetric(32.0, 24.0)))
                .show_inside(ui, |ui| {
                    
                    ui.vertical_centered(|ui| {
                        ui.set_max_width(720.0);
                        
                        ui.horizontal(|ui| {
                            let text_edit_resp = ui.add_sized(
                                [ui.available_width() - 86.0, 60.0],
                                egui::TextEdit::multiline(&mut self.chat_input)
                                    .hint_text("Message Mantrix...")
                                    .font(egui::TextStyle::Body)
                                    .margin(egui::vec2(16.0, 16.0))
                            );

                            ui.vertical_centered(|ui| {
                                if is_generating {
                                    // STOP BUTTON
                                    let stop_btn = ui.add_sized(
                                        [76.0, 60.0],
                                        egui::Button::new(egui::RichText::new("Stop").color(DANGER).strong())
                                            .fill(SURFACE_2)
                                            .stroke(egui::Stroke::new(1.0, DANGER))
                                    );
                                    if stop_btn.hovered() { ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
                                    if stop_btn.clicked() {
                                        self.stop_generation();
                                    }
                                } else {
                                    // SEND BUTTON
                                    let can_send = !self.chat_input.trim().is_empty();
                                    let send_btn_color = if can_send { ACCENT } else { SURFACE_2 };
                                    let send_text_color = if can_send { TEXT_PRIMARY } else { TEXT_SECONDARY };
                                    
                                    let send_btn = ui.add_sized(
                                        [76.0, 60.0],
                                        egui::Button::new(egui::RichText::new("Send").strong().color(send_text_color))
                                            .fill(send_btn_color)
                                    );
                                    
                                    if can_send && send_btn.hovered() { ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
                                    
                                    let enter_pressed = ctx.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift);
                                    
                                    if (send_btn.clicked() || (enter_pressed && text_edit_resp.has_focus())) && can_send {
                                        if let Some(model_id) = self.selected_model {
                                            if !self.runtime.is_loaded(model_id) {
                                                // auto-load if not loaded
                                                if let Some(m) = self.models.iter().find(|m| m.id == model_id) {
                                                    let rt = self.runtime.clone();
                                                    let m_clone = m.clone();
                                                    std::thread::spawn(move || { let _ = rt.load_model(m_clone); });
                                                }
                                            }

                                            let prompt = self.chat_input.trim().to_string();
                                            self.chat_input.clear();
                                            
                                            {
                                                let mut log = self.chat_log.lock().unwrap();
                                                log.push(ChatMessage { role: "User".to_string(), content: prompt.clone() });
                                                log.push(ChatMessage { role: "Mantrix".to_string(), content: String::new() });
                                                
                                                // Prevent infinite memory creep (Long-Session Memory Audit)
                                                // Retain strictly the most recent 500 messages
                                                let count = log.len();
                                                if count > 500 {
                                                    log.drain(0..(count - 500));
                                                }
                                            }
                                            
                                            self.auto_scroll = true;
                                            *self.is_generating.lock().unwrap() = true;
                                            
                                            let (tx, mut rx) = mpsc::channel::<Result<String, String>>(200);
                                            let rt_manager = self.runtime.clone();
                                            let log_arc = self.chat_log.clone();
                                            let gen_flag = self.is_generating.clone();
                                            let gui_ctx = ctx.clone();
                                            
                                            let config = mantrix_core::runtime::GenerationConfig::default();
                                            
                                            // Spawn blocking generator (will error/die if rx drops)
                                            let blocking_handle = self.tokio_rt.spawn_blocking(move || {
                                                let _ = rt_manager.generate_sync(model_id, &prompt, config, tx);
                                            });
                                            *self.active_blocking_task.lock().unwrap() = Some(blocking_handle);

                                            // Spawn token collector (can be aborted via UI)
                                            let task_handle = self.tokio_rt.spawn(async move {
                                                while let Some(res) = rx.recv().await {
                                                    let mut log = log_arc.lock().unwrap();
                                                    if let Some(last) = log.last_mut() {
                                                        match res {
                                                            Ok(text) => last.content.push_str(&text),
                                                            Err(_) => {} // Silent drop on stream cut
                                                        }
                                                    }
                                                    // Request layout recalculation safely on async boundary
                                                    gui_ctx.request_repaint();
                                                }
                                                *gen_flag.lock().unwrap() = false;
                                                gui_ctx.request_repaint();
                                            });
                                            
                                            *self.active_generation_task.lock().unwrap() = Some(task_handle);
                                        }
                                    }
                                }
                            });
                        });
                        
                        ui.add_space(8.0);
                        ui.label(egui::RichText::new("Tokens: Auto • Hardware: Dynamic Load").small().color(SURFACE_3));
                    });
                });

            // MESSAGE LIST (Central)
            egui::CentralPanel::default().frame(egui::Frame::none().inner_margin(32.0)).show_inside(ui, |ui| {
                let mut scroll_area = egui::ScrollArea::vertical().auto_shrink([false, false]);
                if self.auto_scroll {
                    scroll_area = scroll_area.stick_to_bottom(true);
                }
                
                scroll_area.show(ui, |ui| {
                    // Check if user scrolled up
                    if ui.input(|i| i.raw_scroll_delta.y) > 0.0 {
                        self.auto_scroll = false;
                    }

                    ui.vertical_centered(|ui| {
                        ui.set_max_width(720.0);
                        
                        // Render Virtualization: Only keep the most recent 100 visible messages instantiated 
                        // as UI nodes to prevent trailing lag across 6-hour sessions on massive output outputs
                        let log = self.chat_log.lock().unwrap();
                        let msg_count = log.len();
                        let start_index = if msg_count > 100 { msg_count - 100 } else { 0 };
                        let local_log: Vec<ChatMessage> = log.iter().skip(start_index).cloned().collect(); 

                        if local_log.is_empty() {
                            ui.add_space(120.0);
                            ui.heading(egui::RichText::new("🧠").size(48.0));
                            ui.add_space(20.0);
                            ui.heading(egui::RichText::new("How can I help you today?").color(TEXT_PRIMARY).size(24.0));
                            ui.add_space(10.0);
                            ui.label(egui::RichText::new("Select a model and start typing.").color(TEXT_SECONDARY));
                        } else {
                            for (index, message) in local_log.iter().enumerate() {
                                let is_last = index == local_log.len() - 1;
                                
                                if message.role == "User" {
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                                        egui::Frame::none()
                                            .fill(SURFACE_2)
                                            .rounding(14.0)
                                            .inner_margin(egui::Margin::symmetric(16.0, 14.0))
                                            .show(ui, |ui| {
                                                // A simple layout for line-wrapping user message properly within to the right
                                                ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
                                                    ui.add(egui::Label::new(egui::RichText::new(&message.content).color(TEXT_PRIMARY).size(15.0)).wrap(true));
                                                });
                                            });
                                    });
                                    ui.add_space(24.0);
                                } else {
                                    ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
                                        let mut text = message.content.clone();
                                        
                                        // Soft blinking cursor logic
                                        if is_last && is_generating {
                                            let time = ui.input(|i| i.time);
                                            let blink = (time * 2.5).sin() > 0.0;
                                            if blink {
                                                text.push_str(" █");
                                            } else {
                                                text.push_str("  "); // Spacer for stable layout
                                            }
                                        }
                                        
                                        ui.add(egui::Label::new(
                                            egui::RichText::new(text).color(TEXT_PRIMARY).size(15.0)
                                        ).wrap(true));
                                    });
                                    ui.add_space(32.0);
                                }
                            }
                        }
                    });
                });
            });
        });

        // Modals Overlay Front-Layer Pass
        if self.show_settings {
            self.draw_settings_modal(ctx);
        }
    }
}

pub fn main() -> Result<(), eframe::Error> {
    env_logger::init();
    
    let icon_data = if let Ok(image) = image::load_from_memory(include_bytes!("../../assets/icon.png")) {
        let image = image.into_rgba8();
        let (width, height) = image.dimensions();
        let rgba = image.into_raw();
        Some(std::sync::Arc::new(egui::IconData { rgba, width, height }))
    } else {
        None
    };

    let mut native_options = eframe::NativeOptions::default();
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size((1280.0, 820.0))
        .with_min_inner_size((1024.0, 720.0));
        
    if let Some(icon) = icon_data {
        viewport = viewport.with_icon(icon);
    }
    native_options.viewport = viewport;
        
    eframe::run_native(
        "🧠 Mantrix Desktop",
        native_options,
        Box::new(|cc| Box::new(MantrixApp::new(cc))),
    )
}
