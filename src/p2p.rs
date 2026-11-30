// FIX: Added ToSocketAddrs to the import list
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::io::{Read, Write, stdin, Cursor};
use std::thread;
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::sync::mpsc::Sender; 
use crate::{stego, discovery, logs};
use image::imageops::FilterType;

// --- SHARED DATA STRUCTURES FOR GUI ---
#[derive(Clone)]
pub struct PendingRequest {
    pub id: String,
    pub requester: String,
    pub filename: String,
    pub views: u32,
    pub is_offline_mail: bool,
}

pub enum P2PEvent {
    RequestReceived(PendingRequest, Sender<bool>), 
}

// --- SERVER SIDE (Owner) ---
pub fn start_node(
    username: String, 
    full_address: String, 
    gui_sender: Sender<P2PEvent> 
) {
    let parts: Vec<&str> = full_address.split(':').collect();
    let port: u16 = parts[1].parse().expect("Invalid port");
    let listener = TcpListener::bind(("0.0.0.0", port)).expect("Failed to bind");
    
    let gallery_path = format!("{}_Gallery", username); 
    
    logs::log(&format!("[Node] 🟢 User '{}' Online at {}", username, full_address));
    logs::log(&format!("[Node] 🔒 Gallery: '{}/'", gallery_path));

    fs::create_dir_all(&gallery_path).unwrap_or(());
    discovery::init(); 

    let owner_name = username.clone();
    let gallery_path_tcp = gallery_path.clone(); 
    let gui_sender_tcp = gui_sender.clone();

    // 1. TCP Listener (Live Requests)
    thread::spawn(move || {
        for stream in listener.incoming() {
            match stream {
                Ok(s) => handle_negotiation(s, &owner_name, &gallery_path_tcp, &gui_sender_tcp),
                Err(e) => logs::log(&format!("[Node] Error: {}", e)),
            }
        }
    });

    // 2. Heartbeat
    let full_address_clone = full_address.clone();
    let username_clone = username.clone();
    thread::spawn(move || {
        loop {
            discovery::register_user(username_clone.clone(), full_address_clone.clone());
            thread::sleep(Duration::from_secs(15));
        }
    });

    // 3. MAIN LOOP: Poll Drive
    loop {
        let requests = discovery::get_my_requests(&username);
        
        for (req_path, req) in requests {
            let (decision_tx, decision_rx) = std::sync::mpsc::channel();
            
            let event = PendingRequest {
                id: req_path.clone(),
                requester: req.requester.clone(),
                filename: req.filename.clone(),
                views: req.views,
                is_offline_mail: true,
            };
            
            if gui_sender.send(P2PEvent::RequestReceived(event, decision_tx)).is_ok() {
                if let Ok(approved) = decision_rx.recv() {
                    if approved {
                        let file_path = format!("{}/{}", gallery_path, req.filename);
                        if Path::new(&file_path).exists() {
                            let base_image = fs::read(&file_path).unwrap();
                            match stego::embed_access_rights(&base_image, username.clone(), req.requester.clone(), req.views) {
                                Ok(permissioned_img) => {
                                    discovery::upload_response(&req.requester, &req.filename, &permissioned_img);
                                    logs::log("✅ Response uploaded to Drive.");
                                },
                                Err(e) => logs::log(&format!("❌ Stego Error: {}", e)),
                            }
                        } else {
                            logs::log(&format!("❌ File not found: {}", file_path));
                        }
                    } else {
                        logs::log("⛔ Denied via GUI.");
                        let deny_msg = b"ACCESS_DENIED";
                        discovery::upload_response(&req.requester, &req.filename, deny_msg);
                    }
                }
            }
            discovery::cleanup_request(&req_path);
        }
        
        // FIX: Reduced sleep to 1s for responsiveness
        thread::sleep(Duration::from_secs(1)); 
    }
}

pub fn update_permissions(username: String, target_user: String, filename: String, new_views: u32) {
    let gallery_path = format!("{}_Gallery", username);
    let file_path = format!("{}/{}", gallery_path, filename);
    
    if Path::new(&file_path).exists() {
        logs::log(&format!("Updating views for {} to {}...", target_user, new_views));
        let base_image = fs::read(&file_path).unwrap();
        match stego::embed_access_rights(&base_image, username.clone(), target_user.clone(), new_views) {
            Ok(permissioned_img) => {
                discovery::upload_response(&target_user, &filename, &permissioned_img);
                logs::log("✅ Permissions updated on Cloud Drive. User can now download new rights.");
            },
            Err(e) => logs::log(&format!("❌ Update Error: {}", e)),
        }
    } else {
        logs::log("❌ File not found in your gallery.");
    }
}

fn handle_negotiation(mut stream: TcpStream, owner_name: &str, gallery_path: &str, gui_sender: &Sender<P2PEvent>) {
    let mut buffer = [0; 1024];
    let n = match stream.read(&mut buffer) { Ok(n) if n>0 => n, _ => return };
    let request = String::from_utf8_lossy(&buffer[..n]).trim().to_string();
    let parts: Vec<&str> = request.split_whitespace().collect();

    if parts[0] == "LIST" {
        let mut file_list = String::new();
        if let Ok(entries) = fs::read_dir(gallery_path) {
            for entry in entries {
                if let Ok(entry) = entry {
                    if let Some(name) = entry.path().file_name() {
                        file_list.push_str(&name.to_string_lossy());
                        file_list.push('\n');
                    }
                }
            }
        }
        let _ = stream.write_all(file_list.as_bytes());
    }
    else if parts[0] == "PREVIEW" && parts.len() == 2 {
        let filename = parts[1];
        let file_path = format!("{}/{}", gallery_path, filename);
        if Path::new(&file_path).exists() {
            let file_data = fs::read(&file_path).unwrap();
            match stego::extract_raw_secret(&file_data) {
                Ok(secret_bytes) => {
                    if let Ok(secret_img) = image::load_from_memory(&secret_bytes) {
                        let thumb = secret_img.resize(128, 128, FilterType::Triangle);
                        let mut bytes: Vec<u8> = Vec::new();
                        thumb.write_to(&mut Cursor::new(&mut bytes), image::ImageOutputFormat::Png).unwrap();
                        let len = bytes.len() as u32;
                        let _ = stream.write_all(&len.to_le_bytes());
                        let _ = stream.write_all(&bytes);
                    } else { let _ = stream.write_all(b"ERRO"); }
                },
                Err(_) => { let _ = stream.write_all(b"ERRO"); }
            }
        } else { let _ = stream.write_all(b"ERRO"); }
    }
    else if parts[0] == "REQUEST" && parts.len() == 4 {
        let filename = parts[1];
        let requester = parts[2];
        let views: u32 = parts[3].parse().unwrap_or(1);
        
        let (decision_tx, decision_rx) = std::sync::mpsc::channel();
        let event = PendingRequest {
            id: format!("live_{}", SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_micros()),
            requester: requester.to_string(),
            filename: filename.to_string(),
            views,
            is_offline_mail: false,
        };

        if gui_sender.send(P2PEvent::RequestReceived(event, decision_tx)).is_ok() {
            if let Ok(approved) = decision_rx.recv() {
                if approved {
                    let file_path = format!("{}/{}", gallery_path, filename);
                    if Path::new(&file_path).exists() {
                        let base_image = fs::read(&file_path).unwrap();
                        match stego::embed_access_rights(&base_image, owner_name.to_string(), requester.to_string(), views) {
                            Ok(permissioned_img) => {
                                let len = permissioned_img.len() as u32;
                                let _ = stream.write_all(&len.to_le_bytes());
                                let _ = stream.write_all(&permissioned_img);
                                logs::log("✅ Sent file via Live P2P.");
                            },
                            Err(_) => { let _ = stream.write_all(b"ERRO"); }
                        }
                    } else { let _ = stream.write_all(b"ERRO"); }
                } else {
                    logs::log("⛔ Denied via GUI.");
                    let _ = stream.write_all(b"DENY"); 
                }
            }
        }
    } else {
        let _ = stream.write_all(b"ERRO");
    }
}

// --- CLIENT HELPERS ---

pub fn request_file_async(target_user: &str, filename: &str, my_username: &str, views: u32) -> Option<Vec<u8>> {
    let req = discovery::AccessRequest {
        requester: my_username.to_string(),
        target_owner: target_user.to_string(),
        filename: filename.to_string(),
        views,
        timestamp: SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs(),
    };
    
    discovery::send_request(req);
    
    // FIX: Reduced sleep time for faster mailbox checking
    for _ in 0..60 {
        if let Some(data) = discovery::check_for_response(my_username, filename) {
            return Some(data);
        }
        thread::sleep(Duration::from_millis(500));
    }
    None
}

pub fn request_list(target_ip: &str) -> Vec<String> {
    if let Ok(mut stream) = TcpStream::connect(target_ip) {
        stream.write_all(b"LIST").unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        return response.lines().map(|s| s.to_string()).collect();
    }
    Vec::new()
}

pub fn request_preview(target_ip: &str, filename: &str) {
    if let Ok(mut stream) = TcpStream::connect(target_ip) {
        let msg = format!("PREVIEW {}", filename);
        stream.write_all(msg.as_bytes()).unwrap();
        let mut len_buf = [0u8; 4];
        if stream.read_exact(&mut len_buf).is_err() { return; }
        if &len_buf == b"ERRO" { return; }
        let len = u32::from_le_bytes(len_buf) as usize;
        let mut img_data = vec![0u8; len];
        stream.read_exact(&mut img_data).unwrap();
        fs::create_dir_all("previews").unwrap();
        let stem = Path::new(filename).file_stem().unwrap().to_string_lossy();
        let save_path = format!("previews/{}_low_resolution.png", stem);
        fs::write(&save_path, &img_data).unwrap();
    }
}

// --- NEW HELPER: Direct TCP Request ---
// Returns Some(encrypted_bytes) if successful, or None if failed/denied.
pub fn request_file_direct(target_ip: &str, filename: &str, my_username: &str, views: u32) -> Option<Vec<u8>> {
    logs::log(&format!("[P2P] Attempting Direct TCP to {}...", target_ip));
    
    // 1. Attempt Connection
    if let Ok(mut stream) = TcpStream::connect_timeout(
        &target_ip.to_socket_addrs().ok()?.next()?, 
        Duration::from_secs(2)
    ) {
        // 2. Send Request
        let msg = format!("REQUEST {} {} {}", filename, my_username, views);
        if stream.write_all(msg.as_bytes()).is_err() { return None; }

        logs::log("[P2P] Connected. Waiting for owner approval...");

        // 3. Read Response Length
        let mut len_buf = [0u8; 4];
        if stream.read_exact(&mut len_buf).is_err() { return None; }
        
        if &len_buf == b"ERRO" { return None; }
        if &len_buf == b"DENY" { 
            return Some(b"ACCESS_DENIED".to_vec()); 
        }

        // 4. Read Image Data
        let len = u32::from_le_bytes(len_buf) as usize;
        let mut img_data = vec![0u8; len];
        if stream.read_exact(&mut img_data).is_err() { return None; }

        logs::log(&format!("[P2P] ✅ Direct download successful ({} bytes).", len));
        return Some(img_data);
    }

    logs::log("[P2P] Direct connection failed. Target might be offline.");
    None
}

// --- NEW HELPER: Check Drive without sending a request ---
pub fn sync_file_from_drive(my_username: &str, filename: &str) -> Option<Vec<u8>> {
    println!("[P2P] Checking Drive for updates on '{}'...", filename);
    // Just check if a response file exists for us
    if let Some(data) = discovery::check_for_response(my_username, filename) {
        println!("[P2P] ✅ Found updated file on Drive!");
        return Some(data);
    }
    None
}