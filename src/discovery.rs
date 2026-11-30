use std::fs;
use std::path::Path;
use serde::{Serialize, Deserialize};
use std::time::{SystemTime, UNIX_EPOCH};

// --- CONFIG ---
// We now treat this as a DIRECTORY of peer files, not a single file.
const PEERS_DIR: &str = "G:/Shared drives/CloudProject/peers"; 
const REQUESTS_DIR: &str = "G:/Shared drives/CloudProject/requests";
const RESPONSES_DIR: &str = "G:/Shared drives/CloudProject/responses";

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct PeerEntry {
    pub username: String,
    pub ip_address: String,
    pub last_seen: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct AccessRequest {
    pub requester: String,
    pub target_owner: String,
    pub filename: String,
    pub views: u32,
    pub timestamp: u64,
}

pub fn init() {
    // Create all necessary folders on the G: drive
    fs::create_dir_all(PEERS_DIR).unwrap_or(());
    fs::create_dir_all(REQUESTS_DIR).unwrap_or(());
    fs::create_dir_all(RESPONSES_DIR).unwrap_or(());
}

pub fn get_peers() -> Vec<PeerEntry> {
    let mut peers = Vec::new();
    
    // Scan the PEERS_DIR for any file ending in .json
    if let Ok(entries) = fs::read_dir(PEERS_DIR) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) == Some("json") {
                // Try to read and parse the peer file
                if let Ok(content) = fs::read_to_string(&path) {
                    if let Ok(peer) = serde_json::from_str::<PeerEntry>(&content) {
                        peers.push(peer);
                    }
                }
            }
        }
    }
    peers
}

pub fn register_user(username: String, my_ip: String) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    
    let peer = PeerEntry { 
        username: username.clone(), 
        ip_address: my_ip, 
        last_seen: now 
    };

    // FIX: Write to a unique file for this user (e.g., peer_Aly.json)
    // This prevents race conditions where clients overwrite the whole list.
    let filename = format!("{}/peer_{}.json", PEERS_DIR, username);
    let json = serde_json::to_string_pretty(&peer).unwrap();
    
    let _ = fs::write(filename, json);
}

pub fn is_user_online(username: &str) -> bool {
    let peers = get_peers();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    if let Some(p) = peers.iter().find(|p| p.username == username) {
        // Consider online if seen in the last 120 seconds
        return (now - p.last_seen) < 120;
    }
    false
}

// --- MAILBOX FUNCTIONS (UNCHANGED) ---

pub fn send_request(req: AccessRequest) {
    let filename = format!("{}/req_{}{}{}.json", REQUESTS_DIR, req.requester, req.target_owner, req.timestamp);
    let json = serde_json::to_string(&req).unwrap();
    fs::write(filename, json).expect("Failed to write request to Drive");
    println!("bi_directional_arrow Request posted to Cloud Drive. Waiting for owner...");
}

pub fn get_my_requests(owner_name: &str) -> Vec<(String, AccessRequest)> {
    let mut reqs = Vec::new();
    if let Ok(entries) = fs::read_dir(REQUESTS_DIR) {
        for entry in entries {
            if let Ok(entry) = entry {
                let path = entry.path();
                if path.extension().and_then(|s| s.to_str()) == Some("json") {
                    // Slight retry logic for file locking issues on G: drive
                    let content = match fs::read_to_string(&path) {
                        Ok(c) => c,
                        Err(_) => continue, 
                    };
                    
                    if let Ok(req) = serde_json::from_str::<AccessRequest>(&content) {
                        if req.target_owner == owner_name {
                            reqs.push((path.to_string_lossy().to_string(), req));
                        }
                    }
                }
            }
        }
    }
    reqs
}

pub fn upload_response(requester: &str, filename: &str, data: &[u8]) {
    let path = format!("{}/resp_{}_{}", RESPONSES_DIR, requester, filename);
    fs::write(&path, data).expect("Failed to upload response");
    println!("✅ Encrypted response uploaded to Cloud Drive for {}.", requester);
}

pub fn check_for_response(my_name: &str, filename: &str) -> Option<Vec<u8>> {
    let path_str = format!("{}/resp_{}_{}", RESPONSES_DIR, my_name, filename);
    let path = Path::new(&path_str);
    if path.exists() {
        if let Ok(data) = fs::read(path) {
            // Clean up immediately after reading (Self-Destruct from Cloud)
            let _ = fs::remove_file(path);
            return Some(data);
        }
    }
    None
}

pub fn cleanup_request(path: &str) {
    let _ = fs::remove_file(path);
}