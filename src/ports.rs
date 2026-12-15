use std::{error::Error, net::SocketAddr};

use listeners::{get_all, Protocol, SocketState};

struct PortRow {
    socket: SocketAddr,
    protocol: Protocol,
    state: SocketState,
    pid: u32,
    process: String,
}

pub fn print_ports() -> Result<(), Box<dyn Error>> {
    let mut rows: Vec<PortRow> = get_all()?
        .into_iter()
        .filter(|listener| {
            (listener.protocol == Protocol::TCP && listener.state == SocketState::Listen)
                || (listener.protocol == Protocol::UDP && listener.socket.port() != 0)
        })
        .map(|listener| PortRow {
            socket: listener.socket,
            protocol: listener.protocol,
            state: listener.state,
            pid: listener.process.pid,
            process: listener.process.name,
        })
        .collect();

    rows.sort_by(|left, right| {
        left.socket
            .port()
            .cmp(&right.socket.port())
            .then_with(|| left.protocol.to_string().cmp(&right.protocol.to_string()))
            .then_with(|| left.pid.cmp(&right.pid))
    });

    if rows.is_empty() {
        println!("No listening TCP ports or bound UDP sockets found.");
        return Ok(());
    }

    println!(
        "\n  {:<8} {:<7} {:<8} {:<24} {:<24} {}",
        "PORT", "PROTO", "PID", "PROCESS", "ADDRESS", "STATE"
    );
    println!("  {}", "─".repeat(108));

    for row in rows {
        let process = truncate(&row.process, 24);
        let state = if row.protocol == Protocol::TCP {
            row.state.to_string()
        } else {
            "BOUND".to_owned()
        };
        println!(
            "  {:<8} {:<7} {:<8} {:<24} {:<24} {}",
            row.socket.port(),
            row.protocol,
            row.pid,
            process,
            row.socket,
            state
        );
    }

    println!();
    Ok(())
}

fn truncate(value: &str, max_chars: usize) -> String {
    let mut chars = value.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}…", prefix.chars().take(max_chars.saturating_sub(1)).collect::<String>())
    } else {
        prefix
    }
}
