use crate::client;
use std::fs;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

// ... (StressStats struct is unchanged) ...
struct StressStats {
    total_requests: u64,
    total_failures: u64,
    total_latency_ms: u128,
}


pub fn start_stress_test(num_clients: u32, image_path: String) {
    // ... (startup print messages are unchanged) ...
    println!("🔥 Starting stress test with {} concurrent clients...", num_clients);
    let data = fs::read(&image_path).expect("Failed to read image file");
    let image_data = Arc::new(data);
    println!("📈 Image loaded: {} bytes. Spawning client threads.", image_data.len());
    let stats = Arc::new(Mutex::new(StressStats {
        total_requests: 0,
        total_failures: 0,
        total_latency_ms: 0,
    }));
    let servers = Arc::new(vec!["127.0.0.1:7878", "127.0.0.1:7879", "127.0.0.1:7880"]);

    // 4. Spawn all client threads
    for i in 0..num_clients {
        let image_data_clone = image_data.clone();
        let stats_clone = stats.clone();
        let servers_clone = servers.clone();

        thread::spawn(move || {
            println!("[Client {}] Thread started.", i);
            loop {
                let start_time = Instant::now();
                
                let result = client::send_single_request(&servers_clone, &image_data_clone);
                
                let elapsed = start_time.elapsed();

                let mut stats_lock = stats_clone.lock().unwrap();
                stats_lock.total_requests += 1;

                match result {
                    Ok(_) => {
                        stats_lock.total_latency_ms += elapsed.as_millis();
                    }
                    Err(_) => {
                        stats_lock.total_failures += 1;
                    }
                }
                
                // --- LINE REMOVED ---
                // thread::sleep(Duration::from_millis(50));
                // By removing the sleep, clients will loop as fast as possible.
            }
        });
    }

    // 5. Start the reporter loop (unchanged)
    println!("📊 Reporter started. Will print stats every 5 seconds.");
    println!("---");
    loop {
        thread::sleep(Duration::from_secs(5));

        let stats_lock = stats.lock().unwrap();

        if stats_lock.total_requests == 0 {
            println!("[REPORT] No requests processed yet...");
            continue;
        }
        
        // Calculate stats (this is all unchanged)
        let success_req = stats_lock.total_requests - stats_lock.total_failures;
        let avg_latency = if success_req > 0 {
            stats_lock.total_latency_ms as f64 / success_req as f64
        } else {
            0.0
        };
        let failure_rate = if stats_lock.total_requests > 0 {
            stats_lock.total_failures as f64 / stats_lock.total_requests as f64 * 100.0
        } else {
            0.0
        };

        println!(
            "[REPORT] Total Req: {} | Failed: {} ({:.2}%) | Avg Success Latency: {:.2} ms",
            stats_lock.total_requests,
            stats_lock.total_failures,
            failure_rate,
            avg_latency
        );
    }
}