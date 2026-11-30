use std::sync::Mutex;
use once_cell::sync::Lazy;

// A global buffer to hold log lines
pub static LOG_BUFFER: Lazy<Mutex<Vec<String>>> = Lazy::new(|| {
    Mutex::new(Vec::new())
});

pub fn log(msg: &str) {
    // Print to console (so you still see it in VS Code)
    println!("{}", msg);
    
    // Add to GUI buffer
    if let Ok(mut logs) = LOG_BUFFER.lock() {
        if logs.len() > 1000 { logs.remove(0); } // Keep max 1000 lines
        logs.push(format!("[{}] {}", chrono::Local::now().format("%H:%M:%S"), msg));
    }
}

pub fn get_logs() -> Vec<String> {
    if let Ok(logs) = LOG_BUFFER.lock() {
        return logs.clone();
    }
    Vec::new()
}