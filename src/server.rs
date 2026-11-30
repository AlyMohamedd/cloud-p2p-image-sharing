use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::thread;
use std::time::Duration; 
use image::RgbaImage; 
use crate::raft::{RaftNode, State, resolve_raft_id_to_ip}; 
use crate::stego::{process_image_in_memory, decrypt_image_in_memory}; 
// No longer need std::fs
// use std::fs; 

pub fn start_server(port: u16) {
    // FIX: Renamed to _app_peers to suppress 'unused_variables' warning
    let _app_peers: Vec<&str> = vec![
        "127.0.0.1:7878", // Device B
        "127.0.0.1:7879", // Device C
        "127.0.0.1:7880", // Device A (Laptop)
    ]; 
    let raft_peers: Vec<u16> = vec![8878, 8879, 8880];
    
    println!("[S{}] Pre-loading cover image...", port);
    let cover_dyn = image::open("uploads/cover.jpg")
        .expect("Failed to open cover.jpg. Make sure it's in the 'uploads' folder.");
    let cover_rgba = Arc::new(cover_dyn.to_rgba8());
    println!("[S{}] Cover image loaded into memory.", port);
    
    let node = Arc::new(RaftNode::new(port + 1000, raft_peers));
    
    node.run(); 

    println!("[S{}] Server started on app port {}", port, port);
    
    let listener = TcpListener::bind(("0.0.0.0", port))
        .expect(&format!("Failed to bind app port {}", port));
    println!("[S{}] App listener active on 0.0.0.0:{}", port, port);
    
    for stream_res in listener.incoming() {
        let stream = stream_res.unwrap();
        let node_for_thread = node.clone();
        let cover_clone = cover_rgba.clone(); 
        
        thread::spawn(move || {
            handle_connection(stream, node_for_thread, cover_clone);
        });
    }
}

/// Handles a single incoming TCP connection
fn handle_connection(mut stream: TcpStream, node: Arc<RaftNode>, cover_rgba: Arc<RgbaImage>) {
    let mut buffer = Vec::new();
    if stream.read_to_end(&mut buffer).is_err() || buffer.is_empty() {
        return; 
    }

    let app_port = node.id - 1000;

    // Check for the delegation header
    if buffer.starts_with(b"DELEGATE\n") {
        println!("[Worker {}] Received delegated work.", app_port);
        let image_data = buffer[9..].to_vec();
        handle_client_workload(stream, app_port, image_data, &node, cover_rgba);

    } else {
        use crate::raft::State;
        let is_leader = *node.state.lock().unwrap() == State::Leader;

        if !is_leader {
            let leader_app_port = 7880; 
            let _ = stream.write_all(format!("redirect 127.0.0.1:{}", leader_app_port).as_bytes());
            return;
        }

        println!("[Leader {}] Received image ({} bytes). Determining best server...", app_port, buffer.len());
        let metrics = node.request_workload_metrics();
        
        let followers: Vec<_> = metrics.into_iter()
            .filter(|(id, _, _)| *id != node.id)
            .collect();

        let best_peer = followers.iter().max_by(|a, b| {
            let score_a = (a.2 as i32) - (a.1 as i32 * 2); 
            let score_b = (b.2 as i32) - (b.1 as i32 * 2);
            score_a.cmp(&score_b)
        });

        let mut delegation_success = false;

        if let Some((best_peer_id, _, _)) = best_peer {
            
            println!("[Leader {}] Assigned work to server (Raft ID): {}", app_port, best_peer_id);
            let best_peer_port = best_peer_id - 1000; 

            // FIX: Dereference and use the remote network address
            let target_ip = resolve_raft_id_to_ip(*best_peer_id); 
            let target_addr = format!("{}:{}", target_ip, best_peer_port);
            
            const MAX_RETRIES: u8 = 3;
            const RETRY_DELAY_MS: u64 = 100;

            for attempt in 0..MAX_RETRIES {
                match TcpStream::connect(&target_addr) { 
                    Ok(mut delegate_stream) => {
                        
                        if delegate_stream.write_all(b"DELEGATE\n").is_err() || delegate_stream.write_all(&buffer).is_err() {
                            if attempt < MAX_RETRIES - 1 {
                                thread::sleep(Duration::from_millis(RETRY_DELAY_MS));
                                continue;
                            }
                            let _ = stream.write_all(b"error: delegation write failed");
                            return;
                        }
                        delegate_stream.shutdown(std::net::Shutdown::Write).unwrap();
                        
                        let mut response_buffer = Vec::new();
                        if delegate_stream.read_to_end(&mut response_buffer).is_err() {
                            let _ = stream.write_all(b"error: failed to read delegation response");
                            return;
                        }
                        
                        // FIX: Pass a mutable reference (&mut stream)
                        // This response_buffer now contains the 4-byte header + enc_bytes + dec_bytes
                        // We just pass it all back to the original client
                        let _ = stream.write_all(&response_buffer);
                        println!("[Leader] Delegation complete. Relayed worker response to client.");

                        delegation_success = true;
                        break; 
                    }
                    Err(e) => {
                        eprintln!("[Leader {}] Delegation Attempt {} failed to connect to {}: {}", app_port, attempt + 1, target_addr, e);
                        if attempt < MAX_RETRIES - 1 {
                            thread::sleep(Duration::from_millis(RETRY_DELAY_MS));
                            continue;
                        }
                    }
                }
            }
        }
        
        if !delegation_success {
             println!("[Leader {}] No followers available or delegation failed. Processing work locally.", app_port);
             handle_client_workload(stream, app_port, buffer, &node, cover_rgba);
        }
    }
}


/// This function performs the actual encryption work (used by the worker when delegating fails).
fn handle_client_workload(
    mut stream: TcpStream, 
    port: u16, 
    buffer: Vec<u8>, 
    node: &Arc<RaftNode>, 
    cover_rgba: Arc<RgbaImage>
) {
    *node.active_requests.lock().unwrap() += 1; 

    println!("[Worker {}] Starting in-memory processing. Current load: {}", port, *node.active_requests.lock().unwrap());

    match process_image_in_memory(&cover_rgba, &buffer) {
        Ok(result_bytes) => {
            // Worker encrypts, then decrypts, then sends BOTH back
            handle_and_decrypt_image(&mut stream, &result_bytes); 
            println!("[Worker {}] ✅ Processing complete. Result sent back to leader/client.", port);
        }
        Err(e) => {
            eprintln!("[Worker {}] ❌ In-memory processing error: {}", port, e);
            let _ = stream.write_all(b"error: processing failed");
        }
    }
    
    *node.active_requests.lock().unwrap() -= 1;
}

/// FIX: This function now sends BOTH images back, prefixed with a 4-byte length header.
fn handle_and_decrypt_image(stream: &mut TcpStream, encrypted_data: &[u8]) {
    
    // 1. Decrypt the image data in memory
    match decrypt_image_in_memory(encrypted_data) {
        Ok(decrypted_bytes) => {
            
            // 2. Get the length of the FIRST image (encrypted) as a 4-byte array
            let encrypted_len = encrypted_data.len() as u32;
            let len_bytes = encrypted_len.to_le_bytes(); // Little-endian 4-byte array

            // 3. Send all data back to the client in order:
            //    [4-byte header] + [encrypted_bytes] + [decrypted_bytes]
            if stream.write_all(&len_bytes).is_err() {
                eprintln!("[Handler] Failed to send length header.");
                return;
            }
            if stream.write_all(encrypted_data).is_err() {
                eprintln!("[Handler] Failed to send encrypted data.");
                return;
            }
            if stream.write_all(&decrypted_bytes).is_err() {
                eprintln!("[Handler] Failed to send decrypted data.");
                return;
            }
            
            println!("⭐ Decryption complete. Sent 4-byte header, encrypted PNG, and decrypted PNG to client.");
        }
        Err(e) => {
            eprintln!("❌ Decryption failed: {}", e);
            let _ = stream.write_all(b"error: decryption failed");
        }
    }
}