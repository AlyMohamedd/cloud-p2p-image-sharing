use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::thread;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MAX_ALLOCATION_SIZE: usize = 50 * 1024 * 1024; 

pub fn start_client(image_path: String, count: u32, save_as_user: Option<String>) {
    println!("[CLIENT] Trying to open: {}", image_path);
    let data = match fs::read(&image_path) {
        Ok(d) => d,
        Err(e) => {
            println!("⚠️ Failed to read image: {}", e);
            return;
        }
    };
    println!("[CLIENT] Loaded {} bytes. Will send {} time(s).", data.len(), count);
    
    // --- FIX: Ensure these are 127.0.0.1 for local testing ---
    let servers = vec![
        "127.0.0.1:7878", 
        "127.0.0.1:7879", 
        "127.0.0.1:7880", 
    ];

    for i in 0..count {
        if count > 1 {
            print!("\r[CLIENT] Request {}/{}... ", i + 1, count);
            use std::io::Write; 
            std::io::stdout().flush().unwrap_or(());
        }
        
        let mut success = false;
        for addr in &servers {
            // Attempt connection
            if let Ok(mut stream) = TcpStream::connect(addr) {
                // Send Data
                if stream.write_all(&data).is_err() { continue; }
                stream.shutdown(std::net::Shutdown::Write).unwrap();

                // Read 4-byte length header
                let mut len_buf = [0u8; 4];
                if stream.read_exact(&mut len_buf).is_err() { continue; }
                let enc_len = u32::from_le_bytes(len_buf) as usize;

                if enc_len == 0 || enc_len > MAX_ALLOCATION_SIZE { continue; }

                // Read Encrypted
                let mut enc_data = vec![0u8; enc_len];
                if stream.read_exact(&mut enc_data).is_err() { continue; }

                // Read Decrypted (Rest of stream)
                let mut dec_data = Vec::new();
                if stream.read_to_end(&mut dec_data).is_err() { continue; }

                if enc_data.starts_with(b"redirect") { continue; }

                // Save Logic
                if count == 1 {
                    let gallery_folder = match &save_as_user {
                        Some(name) => format!("{}_Gallery", name), 
                        None => "myPrivateGallery".to_string(),    
                    };

                    fs::create_dir_all(&gallery_folder).unwrap();
                    fs::create_dir_all("output").unwrap(); 

                    let gallery_path = format!("{}/stego.png", gallery_folder);
                    fs::write(&gallery_path, &enc_data).unwrap();
                    fs::write("output/decrypted_from_server.png", &dec_data).unwrap();

                    println!("\n✅ Encrypted image received from Cloud!");
                    println!("📂 Automatically saved to '{}'", gallery_path);
                    success = true;
                } else {
                    success = true;
                }
                break; 
            }
        }
        
        if !success && count == 1 {
            println!("❌ Failed to process image. (Could not connect to any server)");
        }
    }
}

// ... (Rest of file: send_single_request and start_client_loop remain the same)
pub fn send_single_request(servers: &Vec<&str>, data: &Vec<u8>) -> Result<Vec<u8>, String> {
    for addr in servers {
        match TcpStream::connect(addr) {
            Ok(mut stream) => {
                if stream.write_all(data).is_err() { continue; }
                stream.shutdown(std::net::Shutdown::Write).unwrap();
                let mut len_buf = [0u8; 4];
                if stream.read_exact(&mut len_buf).is_err() { continue; }
                let enc_len = u32::from_le_bytes(len_buf) as usize;
                if enc_len == 0 || enc_len > MAX_ALLOCATION_SIZE { continue; }
                let mut enc_data = vec![0u8; enc_len];
                if stream.read_exact(&mut enc_data).is_err() { continue; }
                let mut dec_data = Vec::new();
                if stream.read_to_end(&mut dec_data).is_err() { continue; }
                if enc_data.starts_with(b"redirect") || enc_data.starts_with(b"error") { continue; }
                if enc_data.is_empty() || dec_data.is_empty() { continue; }
                return Ok(Vec::new()); 
            }
            Err(_) => { continue; }
        }
    }
    Err("All servers failed".to_string())
}

pub fn start_client_loop(image_path: String, concurrency: u32) {
    // ... (Keep your existing start_client_loop code)
    // JUST MAKE SURE THE IPs IN THIS FUNCTION ARE ALSO 127.0.0.1
    let servers = Arc::new(vec![
        "127.0.0.1:7878",
        "127.0.0.1:7879",
        "127.0.0.1:7880",
    ]);
    // ...
}