# A Cloud P2P Environment for Controlled Sharing of Images

A distributed-systems project written in Rust. Users run peer nodes that share images with each other under owner-controlled permissions, backed by a small cluster of servers that elect a leader.

## Features

- **Controlled sharing:** an image owner decides which user may access a file and how many views that user gets. The permissions (`owner`, `allowed_user`, `views_remaining`) travel with the image as metadata (`src/stego.rs`).
- **Image embedding:** a secret image is embedded into a cover image in memory and extracted again when access is granted.
- **Leader election:** the server nodes use a Raft-style protocol (heartbeats, vote requests, election timeouts) in `src/raft/mod.rs`. Followers redirect clients to the current leader, and workload metrics are collected across nodes.
- **Peer-to-peer layer:** peers listen for requests, list their gallery, send previews and negotiate file access (`src/p2p.rs`).
- **Peer discovery:** peers register and find each other through shared peer/request/response folders (`src/discovery.rs`).
- **Desktop dashboard:** an `egui`/`eframe` GUI (`src/gui.rs`).
- **Stress testing:** a concurrent client load generator (`src/stress.rs`).

## Project layout

| Path | Purpose |
|---|---|
| `src/main.rs` | Entry point: launches the GUI, or the CLI when arguments are given |
| `src/server.rs` | Server node that handles client requests and redirects to the leader |
| `src/client.rs` | Client that sends images to the cluster |
| `src/raft/` | Leader election and heartbeats |
| `src/p2p.rs` | Peer node and access negotiation |
| `src/discovery.rs` | Peer registry |
| `src/stego.rs` | Image embedding and permission metadata |
| `src/stress.rs` | Load testing |
| `src/gui.rs`, `src/logs.rs` | Dashboard and logging |

## Build and run

Requires a recent [Rust toolchain](https://rustup.rs/).

```bash
cargo build --release

# GUI dashboard
cargo run --release

# CLI
cargo run --release -- server <port>
cargo run --release -- client <image_path> [count] [username]
cargo run --release -- stress <num_clients> <image_path>
cargo run --release -- list_peers
cargo run --release -- start_node <username> <gallery_path>
```

## Configuration

- Server addresses are hardcoded in `src/server.rs`, `src/client.rs` and `src/raft/mod.rs`. They default to `127.0.0.1` with ports 7878-7880 for the apps and 8878-8880 for Raft. Change them to your machines' IPs to run across devices.
- Peer discovery paths are constants at the top of `src/discovery.rs` and currently point at a shared drive (`G:/Shared drives/CloudProject/...`). Change them for your setup.
- Dependency versions are in `Cargo.toml`. The code uses Windows-specific APIs (`winapi`) for the GUI.
