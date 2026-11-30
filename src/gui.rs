use eframe::egui;
use std::sync::mpsc::{Receiver, Sender};
use std::thread;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};
use crate::{server, client, p2p, discovery, logs, stego};

struct GalleryImage {
    filename: String,
    texture: Option<egui::TextureHandle>,
}

pub struct CloudApp {
    current_tab: Tab,
    username: String,
    my_ip: String,
    node_started: bool,
    target_peer: String,
    feed_images: Vec<GalleryImage>,
    downloaded_images: Vec<GalleryImage>, 
    upload_path: String,
    view_request_count: String,
    
    // Viewing State
    secret_image_texture: Option<egui::TextureHandle>,
    viewing_secret: bool,
    views_remaining_msg: String,

    // Notification State
    p2p_event_rx: Option<Receiver<p2p::P2PEvent>>, 
    active_request: Option<(p2p::PendingRequest, Sender<bool>)>, 
    
    // Manage State
    manage_target_user: String,
    manage_filename: String,
    manage_new_views: String,
}

#[derive(PartialEq)]
enum Tab {
    Feed,
    Upload,
    Downloads, 
    Manage, 
    Network, // --- NEW TAB ---
    Activity,
}

impl CloudApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        let mut style = (*cc.egui_ctx.style()).clone();
        style.visuals.widgets.noninteractive.bg_fill = egui::Color32::from_rgb(10, 10, 10);
        cc.egui_ctx.set_style(style);

        Self {
            current_tab: Tab::Feed,
            username: "Aly".to_owned(),
            my_ip: "10.40.32.200:8081".to_owned(), 
            target_peer: "Mohamed".to_owned(),
            upload_path: "uploads/secret.jpg".to_owned(),
            view_request_count: "3".to_owned(),
            feed_images: Vec::new(),
            downloaded_images: Vec::new(),
            node_started: false,
            secret_image_texture: None,
            viewing_secret: false,
            views_remaining_msg: String::new(),
            p2p_event_rx: None,
            active_request: None,
            manage_target_user: "".to_owned(),
            manage_filename: "stego.png".to_owned(),
            manage_new_views: "5".to_owned(),
        }
    }

    fn refresh_feed_images(&mut self, ctx: &egui::Context) {
        self.feed_images = self.load_images_from_dir("previews", ctx);
    }

    fn refresh_downloads(&mut self, ctx: &egui::Context) {
        self.downloaded_images = self.load_images_from_dir("downloads", ctx);
    }

    fn load_images_from_dir(&self, dir: &str, ctx: &egui::Context) -> Vec<GalleryImage> {
        let mut images = Vec::new();
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|s| s.to_str()) == Some("png") {
                    let filename = path.file_name().unwrap().to_string_lossy().to_string();
                    if filename == "revealed_secret.png" { continue; }
                    if let Ok(image_data) = fs::read(&path) {
                        if let Ok(image) = image::load_from_memory(&image_data) {
                            let size = [image.width() as _, image.height() as _];
                            let image_buffer = image.to_rgba8();
                            let pixels = image_buffer.as_flat_samples();
                            let color_image = egui::ColorImage::from_rgba_unmultiplied(size, pixels.as_slice());
                            let texture = ctx.load_texture(&filename, color_image, egui::TextureOptions::LINEAR);
                            images.push(GalleryImage { filename, texture: Some(texture) });
                        }
                    }
                }
            }
        }
        images
    }
}

impl eframe::App for CloudApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        
        // --- POLL FOR NOTIFICATIONS (Offline Mailbox Logic) ---
        if let Some(rx) = &self.p2p_event_rx {
            if let Ok(event) = rx.try_recv() {
                match event {
                    p2p::P2PEvent::RequestReceived(req, sender) => {
                        // This triggers when the Owner comes online and finds a request
                        self.active_request = Some((req, sender));
                    }
                }
            }
        }

        // --- NOTIFICATION MODAL ---
        if let Some((req, sender)) = &self.active_request {
            let mut responded = false;
            let mut response_val = false;

            egui::Window::new("🔔 Incoming Request")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    let source = if req.is_offline_mail { "OFFLINE MAIL" } else { "LIVE REQUEST" };
                    ui.heading(format!("{} from '{}'", source, req.requester));
                    ui.label(format!("File: {}", req.filename));
                    ui.label(format!("Requested Views: {}", req.views));
                    ui.add_space(10.0);
                    
                    ui.horizontal(|ui| {
                        if ui.button("✅ Approve").clicked() {
                            responded = true;
                            response_val = true;
                        }
                        if ui.button("⛔ Deny").clicked() {
                            responded = true;
                            response_val = false;
                        }
                    });
                });

            if responded {
                let _ = sender.send(response_val);
                self.active_request = None;
            }
        }

        // --- TOP BAR ---
        egui::TopBottomPanel::top("header").show(ctx, |ui| {
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.heading("CloudGram ☁️");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(if self.node_started { "🟢 Online" } else { "🔴 Offline" });
                    ui.label(format!("User: {}", self.username));
                });
            });
            ui.add_space(10.0);
        });

        // --- BOTTOM NAV ---
        egui::TopBottomPanel::bottom("footer").show(ctx, |ui| {
            ui.add_space(5.0);
            ui.horizontal_centered(|ui| {
                let w = ui.available_width() / 6.0 - 10.0;
                if ui.add_sized([w, 40.0], egui::Button::new("🏠 Feed")).clicked() { self.current_tab = Tab::Feed; }
                if ui.add_sized([w, 40.0], egui::Button::new("📥 Downloads")).clicked() { 
                    self.current_tab = Tab::Downloads; 
                    self.refresh_downloads(ctx);
                }
                if ui.add_sized([w, 40.0], egui::Button::new("➕ Upload")).clicked() { self.current_tab = Tab::Upload; }
                if ui.add_sized([w, 40.0], egui::Button::new("⚙️ Manage")).clicked() { self.current_tab = Tab::Manage; }
                // NEW TAB BUTTON
                if ui.add_sized([w, 40.0], egui::Button::new("🌍 Network")).clicked() { self.current_tab = Tab::Network; }
                if ui.add_sized([w, 40.0], egui::Button::new("🔔 Activity")).clicked() { self.current_tab = Tab::Activity; }
            });
            ui.add_space(5.0);
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            if self.viewing_secret {
                egui::Window::new("Secret Revealed")
                    .collapsible(false)
                    .resizable(false)
                    .show(ctx, |ui| {
                        if let Some(tex) = &self.secret_image_texture {
                            ui.add(egui::Image::new(tex).fit_to_exact_size(egui::vec2(400.0, 400.0)));
                        }
                        ui.label(egui::RichText::new(&self.views_remaining_msg).color(egui::Color32::YELLOW));
                        if ui.button("Close & Burn").clicked() {
                            self.viewing_secret = false;
                            self.secret_image_texture = None;
                            let _ = fs::remove_file("downloads/revealed_secret.png");
                        }
                    });
            }

            match self.current_tab {
                Tab::Feed => self.view_feed(ui, ctx),
                Tab::Downloads => self.view_downloads(ui, ctx),
                Tab::Upload => self.view_upload(ui),
                Tab::Manage => self.view_manage(ui),
                Tab::Network => self.view_network(ui),
                Tab::Activity => self.view_activity(ui),
            }
        });
        
        ctx.request_repaint();
    }
}

impl CloudApp {
    // --- NEW: NETWORK STATUS TAB ---
    fn view_network(&mut self, ui: &mut egui::Ui) {
        ui.heading("Network Status (Discovery Service)");
        if ui.button("🔄 Refresh Peers").clicked() {
            // Just triggers a repaint which calls get_peers below
        }
        ui.separator();

        let peers = discovery::get_peers();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();

        egui::ScrollArea::vertical().show(ui, |ui| {
            if peers.is_empty() {
                ui.label("No peers found in directory.");
            }
            for p in peers {
                ui.group(|ui| {
                    ui.horizontal(|ui| {
                        let diff = now - p.last_seen;
                        if diff < 30 {
                            ui.label("🟢");
                            ui.label(egui::RichText::new("ONLINE").color(egui::Color32::GREEN));
                        } else {
                            ui.label("🔴");
                            ui.label(egui::RichText::new("OFFLINE").color(egui::Color32::RED));
                        }
                        
                        ui.vertical(|ui| {
                            ui.label(format!("User: {}", p.username));
                            ui.label(format!("IP: {}", p.ip_address));
                            ui.label(format!("Last seen: {}s ago", diff));
                        });
                    });
                });
            }
        });
    }

    fn view_downloads(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.heading("My Received Files");
        if ui.button("🔄 Refresh List").clicked() { self.refresh_downloads(ctx); }
        ui.separator();
        
        egui::ScrollArea::vertical().show(ui, |ui| {
            for img in &self.downloaded_images {
                ui.group(|ui| {
                    ui.horizontal(|ui| {
                        if let Some(tex) = &img.texture {
                            ui.add(egui::Image::new(tex).fit_to_exact_size(egui::vec2(100.0, 100.0)));
                        }
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new(&img.filename).strong());
                            
                            // --- DECRYPT BUTTON ---
                            if ui.button("👁️ Decrypt & View").clicked() {
                                let path = format!("downloads/{}", img.filename);
                                let me = self.username.clone();
                                if let Ok(data) = fs::read(&path) {
                                    match stego::check_access_and_decrypt(&data, &me) {
                                        Ok((secret, updated, remaining)) => {
                                            fs::write(&path, updated).unwrap();
                                            if let Ok(image) = image::load_from_memory(&secret) {
                                                let size = [image.width() as _, image.height() as _];
                                                let image_buffer = image.to_rgba8();
                                                let pixels = image_buffer.as_flat_samples();
                                                let color_image = egui::ColorImage::from_rgba_unmultiplied(size, pixels.as_slice());
                                                self.secret_image_texture = Some(ctx.load_texture("secret", color_image, egui::TextureOptions::LINEAR));
                                                self.viewing_secret = true;
                                                self.views_remaining_msg = format!("Views Remaining: {}", remaining);
                                            }
                                        },
                                        Err(e) => logs::log(&format!("⛔ Access Denied: {}", e)),
                                    }
                                }
                            }

                            // --- NEW: SYNC BUTTON (Solves Permission Update & Offline Retrieval) ---
                            if ui.button("☁️ Sync Updates from Cloud").clicked() {
                                let me = self.username.clone();
                                let file = img.filename.clone();
                                thread::spawn(move || {
                                    logs::log(&format!("Checking Cloud Drive for updates on {}...", file));
                                    if let Some(data) = p2p::sync_file_from_drive(&me, &file) {
                                        if data == b"ACCESS_DENIED" {
                                            logs::log("⛔ Access Revoked by Owner.");
                                        } else {
                                            fs::write(format!("downloads/{}", file), &data).unwrap();
                                            logs::log("✅ File updated! New permissions applied.");
                                        }
                                    } else {
                                        logs::log("ℹ️ No updates found on Cloud Drive.");
                                    }
                                });
                            }
                        });
                    });
                });
            }
        });
    }

    fn view_manage(&mut self, ui: &mut egui::Ui) {
        ui.heading("Manage Permissions");
        ui.label("Update allowed views for a user on one of your files.");
        
        ui.horizontal(|ui| {
            ui.label("Filename:");
            ui.text_edit_singleline(&mut self.manage_filename);
        });
        ui.horizontal(|ui| {
            ui.label("Target User:");
            ui.text_edit_singleline(&mut self.manage_target_user);
        });
        ui.horizontal(|ui| {
            ui.label("New View Count:");
            ui.text_edit_singleline(&mut self.manage_new_views);
        });

        if ui.button("💾 Update Permissions").clicked() {
            let u = self.username.clone();
            let t = self.manage_target_user.clone();
            let f = self.manage_filename.clone();
            let v = self.manage_new_views.parse().unwrap_or(0);
            
            thread::spawn(move || {
                p2p::update_permissions(u, t, f, v);
            });
        }
    }

    fn view_upload(&mut self, ui: &mut egui::Ui) {
        ui.heading("Identity");
        ui.text_edit_singleline(&mut self.username);
        ui.text_edit_singleline(&mut self.my_ip);
        if ui.button("🔌 Go Online").clicked() {
            let u = self.username.clone();
            let i = self.my_ip.clone();
            self.node_started = true;
            
            let (tx, rx) = std::sync::mpsc::channel();
            self.p2p_event_rx = Some(rx);
            
            thread::spawn(move || { p2p::start_node(u, i, tx); });
        }
        ui.separator();
        ui.heading("Upload");
        ui.label("Path:");
        ui.text_edit_singleline(&mut self.upload_path);
        if ui.button("🚀 Encrypt").clicked() {
            let path = self.upload_path.clone();
            let me = self.username.clone();
            thread::spawn(move || { client::start_client(path, 1, Some(me)); });
        }
    }

    fn view_feed(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            ui.label("Browse User:");
            ui.text_edit_singleline(&mut self.target_peer);
            if ui.button("🔍 Fetch").clicked() {
                let owner = self.target_peer.clone();
                logs::log(&format!("Browsing {}...", owner));
                thread::spawn(move || {
                    if let Some(peer) = discovery::get_peers().iter().find(|p| p.username == owner) {
                        let files = p2p::request_list(&peer.ip_address);
                        for file in files { p2p::request_preview(&peer.ip_address, &file); }
                    }
                });
            }
            if ui.button("🔄 Refresh").clicked() { self.refresh_feed_images(ctx); }
        });
        ui.separator();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for img in &self.feed_images {
                ui.group(|ui| {
                    ui.vertical_centered(|ui| {
                        if let Some(tex) = &img.texture {
                            ui.add(egui::Image::new(tex).fit_to_exact_size(egui::vec2(250.0, 250.0)));
                        }
                        ui.label(&img.filename);
                        ui.horizontal(|ui| {
                            ui.label("Views:");
                            ui.text_edit_singleline(&mut self.view_request_count);
                            if ui.button("🔓 Request").clicked() {
                                let owner = self.target_peer.clone();
                                let file = img.filename.replace("_low_resolution", ""); 
                                let me = self.username.clone();
                                let views = self.view_request_count.parse().unwrap_or(1);
                                logs::log(&format!("Requesting {}...", file));
                                thread::spawn(move || {
                                    let mut enc_data_opt = None;
                                    let mut source = "Cloud Drive";

                                    let peers = discovery::get_peers();
                                    if let Some(peer) = peers.iter().find(|p| p.username == owner) {
                                        logs::log(&format!("Attempting Direct P2P to {}...", owner));
                                        if let Some(data) = p2p::request_file_direct(&peer.ip_address, &file, &me, views) {
                                            enc_data_opt = Some(data);
                                            source = "Direct P2P";
                                        }
                                    }

                                    if enc_data_opt.is_none() {
                                        logs::log("⚠️ Direct P2P failed. Trying Cloud Drive...");
                                        enc_data_opt = p2p::request_file_async(&owner, &file, &me, views);
                                    }

                                    if let Some(enc_data) = enc_data_opt {
                                        if enc_data == b"ACCESS_DENIED" {
                                            logs::log("⛔ Request Denied by Owner.");
                                        } else {
                                            fs::create_dir_all("downloads").unwrap_or(());
                                            fs::write(format!("downloads/{}", file), &enc_data).unwrap();
                                            logs::log(&format!("✅ Received via {}. Go to Downloads.", source));
                                        }
                                    } else {
                                        logs::log("❌ Request failed (Timeout).");
                                    }
                                });
                            }
                        });
                    });
                });
            }
        });
    }

    fn view_activity(&mut self, ui: &mut egui::Ui) {
        if ui.button("Start Cloud Server").clicked() { thread::spawn(|| server::start_server(7878)); }
        egui::ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
            for line in logs::get_logs() { ui.label(line); }
        });
    }
}