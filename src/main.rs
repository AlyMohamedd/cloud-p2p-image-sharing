#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")] 

mod raft;
mod server;
mod client;
mod stego;
mod stress;
mod discovery;
mod p2p;
mod logs; 
mod gui;

use std::env;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::Duration;
use eframe::egui;
// FIX: Import mpsc for the dummy channel
use std::sync::mpsc; 

fn main() -> Result<(), eframe::Error> {
    let args: Vec<String> = env::args().collect();

    if args.len() > 1 {
        run_cli(args);
        return Ok(());
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([800.0, 600.0]), 
        ..Default::default()
    };
    
    eframe::run_native(
        "Cloud P2P Dashboard", 
        options,
        Box::new(|cc| Box::new(gui::CloudApp::new(cc))),
    )
}

fn get_vscode_path() -> String {
    if let Ok(local) = env::var("LOCALAPPDATA") {
        let path = format!(r"{}\Programs\Microsoft VS Code\Code.exe", local);
        if Path::new(&path).exists() { return path; }
    }
    if let Ok(prog) = env::var("ProgramFiles") {
        let path = format!(r"{}\Microsoft VS Code\Code.exe", prog);
        if Path::new(&path).exists() { return path; }
    }
    "code".to_string()
}

fn run_cli(args: Vec<String>) {
    let vscode_path = get_vscode_path();

    match args[1].as_str() {
        "server" => {
            if args.len() != 3 { return; }
            server::start_server(args[2].parse().unwrap());
        }
        "client" => {
            if args.len() < 3 { return; }
            let count: u32 = if args.len() >= 4 { args[3].parse().unwrap_or(1) } else { 1 };
            let username = if args.len() >= 5 { Some(args[4].clone()) } else { None };
            client::start_client(args[2].clone(), count, username);
        }
        "stress" => {
            if args.len() != 4 { return; }
            stress::start_stress_test(args[2].parse().unwrap(), args[3].clone());
        }
        "run_client_loop" => {
            if args.len() != 4 { return; }
            client::start_client_loop(args[2].clone(), args[3].parse().unwrap());
        }
        "list_peers" => {
             let peers = discovery::get_peers();
             println!("--- Network Status ---");
             for p in peers {
                 println!("👤 {} | 📍 {}", p.username, p.ip_address);
             }
        }
        
        "start_node" => {
            if args.len() != 4 { return; }
            // FIX: Create a dummy channel to satisfy the function signature.
            // Since this is CLI mode, we don't have a GUI to handle events, 
            // so we just pass a channel where the receiver is immediately dropped.
            let (tx, _rx) = mpsc::channel();
            p2p::start_node(args[2].clone(), args[3].clone(), tx);
        }

        "browse" => {
            if args.len() != 3 { return; }
            let owner = args[2].clone();
            let peers = discovery::get_peers();
            if let Some(peer) = peers.iter().find(|p| p.username == owner) {
                p2p::request_list(&peer.ip_address);
            }
        }
        "request_access" => {
            // CLI logic if needed
        }
        "register" => {
             if args.len() != 4 { return; }
             discovery::register_user(args[2].clone(), args[3].clone());
        }
        _ => eprintln!("Invalid command."),
    }
}