use std::net::{TcpStream, TcpListener, ToSocketAddrs};
use std::io::{Read, Write};
use std::thread;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use rand::Rng;

// --- Raft State and Term Definitions ---

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum State {
    Follower,
    Candidate,
    Leader,
}

#[derive(Clone, Debug)]
pub struct RaftNode {
    pub id: u16,
    pub peers: Vec<u16>,
    pub state: Arc<Mutex<State>>, 
    pub current_term: Arc<Mutex<u64>>, 
    pub last_heartbeat: Arc<Mutex<Instant>>, 
    pub voted_for: Arc<Mutex<Option<u16>>>, 
    
    // --- Load Balancing Metrics ---
    pub active_requests: Arc<Mutex<u32>>, 
    pub io_bandwidth_score: Arc<Mutex<u8>>, 
}

// --- Raft Node Implementation ---

impl RaftNode {
    pub fn new(id: u16, peers: Vec<u16>) -> Self {
        RaftNode { 
            id, 
            peers, 
            state: Arc::new(Mutex::new(State::Follower)), 
            current_term: Arc::new(Mutex::new(0)), 
            last_heartbeat: Arc::new(Mutex::new(Instant::now())),
            voted_for: Arc::new(Mutex::new(None)),
            
            active_requests: Arc::new(Mutex::new(0)),
            io_bandwidth_score: Arc::new(Mutex::new(10)), 
        }
    }

    // --- Raft Core RPCs ---

    pub fn send_heartbeats(&self) {
        let peers = self.peers.clone();
        let id = self.id;
        let term = *self.current_term.lock().unwrap();

        for p in peers {
            if p == id { continue; } 

            let target_port = p; 
            let connect_timeout = Duration::from_millis(200); 
            
            let target_ip = resolve_raft_id_to_ip(target_port);
            let addr = format!("{}:{}", target_ip, target_port);
            let socket_addr = match addr.to_socket_addrs() {
                Ok(mut addrs) => addrs.next(),
                Err(_) => None,
            };

            if let Some(s_addr) = socket_addr {
                match TcpStream::connect_timeout(&s_addr, connect_timeout) {
                    Ok(mut s) => {
                        let msg = format!("heartbeat,{}\n", term);
                        if s.write_all(msg.as_bytes()).is_ok() {
                            let _ = s.shutdown(std::net::Shutdown::Write);
                        }
                    },
                    Err(_) => {}
                }
            }
        }
    }

    pub fn request_votes(&self) -> (u32, u32) { 
        let peers = self.peers.clone();
        let id = self.id;
        let term = *self.current_term.lock().unwrap();
        let mut votes = 1;
        let mut unreachable = 0; 

        for p in &peers {
            if *p == id { continue; } 
            let target_port = *p; 
            
            let connect_timeout = Duration::from_millis(500); 
            
            let target_ip = resolve_raft_id_to_ip(target_port);
            let addr = format!("{}:{}", target_ip, target_port);
            let socket_addr = match addr.to_socket_addrs() {
                Ok(mut addrs) => addrs.next(),
                Err(_) => None,
            };
            
            if let Some(s_addr) = socket_addr {
                match TcpStream::connect_timeout(&s_addr, connect_timeout) {
                    Ok(mut s) => {
                        s.set_read_timeout(Some(Duration::from_millis(1000))).ok(); 
                        
                        let msg = format!("request_vote,{},{}\n", term, id);
                        if s.write_all(msg.as_bytes()).is_ok() {
                            let mut response_buf = [0; 64];
                            
                            if let Ok(n) = s.read(&mut response_buf) { 
                                let response = String::from_utf8_lossy(&response_buf[..n]);
                                if response.contains("vote_granted") {
                                    votes += 1;
                                    println!("[S{}] 🗳️ Received vote from peer {}", id, p);
                                }
                            }
                        }
                    },
                    Err(_) => {
                        unreachable += 1; 
                    } 
                }
            } else {
                unreachable += 1; 
            }
        }
        (votes, unreachable) 
    }
    
    pub fn request_workload_metrics(&self) -> Vec<(u16, u32, u8)> {
        let peers = self.peers.clone();
        let id = self.id;
        let mut metrics = Vec::new();

        metrics.push((
            id,
            *self.active_requests.lock().unwrap(),
            *self.io_bandwidth_score.lock().unwrap(),
        ));

        for p in &peers {
            if *p == id { continue; } 
            
            let target_port = *p; 
            let connect_timeout = Duration::from_millis(1000);
            
            let target_ip = resolve_raft_id_to_ip(target_port);
            let addr = format!("{}:{}", target_ip, target_port);
            let socket_addr = match addr.to_socket_addrs() {
                Ok(mut addrs) => addrs.next(),
                Err(_) => None,
            };

            if let Some(s_addr) = socket_addr {
                if let Ok(mut s) = TcpStream::connect_timeout(&s_addr, connect_timeout) {
                    s.set_read_timeout(Some(Duration::from_millis(1000))).ok(); 
                    if s.write_all(b"get_metrics\n").is_ok() {
                        let mut response_buf = [0; 64];
                        if let Ok(n) = s.read(&mut response_buf) {
                            let response = String::from_utf8_lossy(&response_buf[..n]);
                            let parts: Vec<&str> = response.trim().split(',').collect();
                            if parts.len() == 3 && parts[0] == "metrics" {
                                if let (Ok(active), Ok(io_score)) = (parts[1].parse::<u32>(), parts[2].parse::<u8>()) {
                                    metrics.push((*p, active, io_score));
                                }
                            }
                        }
                    }
                }
            }
        }
        metrics
    }


    // --- Election Logic ---

    pub fn start_election(&self) {
        *self.current_term.lock().unwrap() += 1;
        *self.state.lock().unwrap() = State::Candidate;
        *self.voted_for.lock().unwrap() = Some(self.id);
        let current_term = *self.current_term.lock().unwrap();
        
        println!("[S{}] 🗳️ Starting election for Term {}", self.id, current_term);

        let (votes, unreachable_peers) = self.request_votes();
        let total_peers_count = self.peers.len() as u32;
        let other_peers_count = total_peers_count - 1; 

        // "LAST MAN STANDING" OVERRIDE
        if other_peers_count > 0 && unreachable_peers == other_peers_count {
            *self.state.lock().unwrap() = State::Leader;
            println!("[S{}] ⚠️ All {} other peers unreachable. Forcing leadership (Last Man Standing).", self.id, other_peers_count);
            self.send_heartbeats();
        } 
        // REGULAR RAFT MAJORITY LOGIC
        else {
            let majority = (total_peers_count / 2) + 1;

            if votes >= majority {
                *self.state.lock().unwrap() = State::Leader;
                println!("[S{}] 👑 Elected Leader for Term {}!", self.id, current_term);
                self.send_heartbeats();
            } else {
                *self.state.lock().unwrap() = State::Follower;
                println!("[S{}] ❌ Election failed ({} votes, {} needed). Back to Follower.", self.id, votes, majority);
            }
        }
        
        *self.last_heartbeat.lock().unwrap() = Instant::now(); 
    }

    // --- Main Run Loop (Pure Raft) ---

    pub fn run(&self) {
        // 1. BIND THE LISTENER FIRST
        let listener = TcpListener::bind(("0.0.0.0", self.id))
            .expect(&format!("Failed to bind Raft port {}", self.id));
        
        println!("[S{}] Raft listener active on 0.0.0.0:{}", self.id, self.id);
        
        let self_clone_for_listener = self.clone();

        // 2. SPAWN THE LISTENER THREAD
        // This ensures we can accept connections immediately, even while sleeping below.
        thread::spawn(move || {
            for stream_res in listener.incoming() {
                let mut stream = match stream_res {
                    Ok(s) => s,
                    Err(_) => continue,
                };
                
                let mut buf = [0; 64];
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 { continue; }
                let msg = String::from_utf8_lossy(&buf[..n]);
                let parts: Vec<&str> = msg.trim().split(',').collect();

                let mut current_term = self_clone_for_listener.current_term.lock().unwrap();
                let mut state = self_clone_for_listener.state.lock().unwrap();
                
                match parts[0] {
                    "heartbeat" => {
                        let sender_term: u64 = parts[1].parse().unwrap_or(0);
                        
                        if sender_term >= *current_term {
                            *current_term = sender_term;
                            *state = State::Follower;
                            *self_clone_for_listener.last_heartbeat.lock().unwrap() = Instant::now();
                        }
                    },
                    "request_vote" => {
                        let sender_term: u64 = parts[1].parse().unwrap_or(0);
                        let candidate_id: u16 = parts[2].parse().unwrap_or(0);
                        let mut voted_for = self_clone_for_listener.voted_for.lock().unwrap();

                        if sender_term < *current_term {
                            let _ = stream.write_all(b"vote_denied");
                        } else if sender_term > *current_term {
                            *current_term = sender_term;
                            *state = State::Follower;
                            *voted_for = Some(candidate_id);
                            *self_clone_for_listener.last_heartbeat.lock().unwrap() = Instant::now();
                            let _ = stream.write_all(b"vote_granted");
                        } else if voted_for.is_none() || *voted_for == Some(candidate_id) { 
                            *voted_for = Some(candidate_id);
                            *self_clone_for_listener.last_heartbeat.lock().unwrap() = Instant::now();
                            let _ = stream.write_all(b"vote_granted");
                        } else {
                            let _ = stream.write_all(b"vote_denied");
                        }
                    },
                    "get_metrics" => {
                        let active = *self_clone_for_listener.active_requests.lock().unwrap();
                        let io_score = *self_clone_for_listener.io_bandwidth_score.lock().unwrap();
                        let response = format!("metrics,{},{}\n", active, io_score);
                        let _ = stream.write_all(response.as_bytes());
                    },
                    _ => {}
                }
            }
        });

        // 3. NOW WE SLEEP (Safe Startup Delay)
        // We sleep to let other servers come online. 
        // Because step 1 & 2 are done, our ears are open while we sleep!
        println!("[S{}] Initializing... waiting 5 seconds for peers...", self.id);
        thread::sleep(Duration::from_millis(5000));

        // 4. START THE TICKER (Election Logic)
        let self_clone_for_ticker = self.clone();
        thread::spawn(move || {
            let mut rng = rand::thread_rng();
            loop {
                let state = *self_clone_for_ticker.state.lock().unwrap();

                match state {
                    State::Leader => {
                        self_clone_for_ticker.send_heartbeats();
                        thread::sleep(Duration::from_millis(250));
                    }
                    State::Follower | State::Candidate => {
                        let election_timeout = Duration::from_millis(rng.gen_range(1500..3000)); 
                        
                        let elapsed = self_clone_for_ticker.last_heartbeat.lock().unwrap().elapsed();

                        if elapsed >= election_timeout {
                            let _ = elapsed;
                            self_clone_for_ticker.start_election();
                        } 
                        
                        thread::sleep(Duration::from_millis(100));
                    }
                }
            }
        });
    }
}

pub fn resolve_raft_id_to_ip(raft_id: u16) -> String {
    match raft_id {
        // REPLACE THESE WITH YOUR REAL IPS
        8878 => "127.0.0.1".to_string(), 
        8879 => "127.0.0.1".to_string(), 
        8880 => "127.0.0.1".to_string(), 
        _ => "127.0.0.1".to_string(), 
    }
}