mod ports;
mod server;

use std::{
    error::Error,
    io,
    net::{IpAddr, SocketAddr},
    path::PathBuf,
};

use clap::{ArgAction, Parser, Subcommand};
use local_ip_address::local_ip;
use tokio::net::TcpListener;

#[derive(Debug, Parser)]
#[command(
    name = "r-host",
    version,
    about = "A fast static file server with LAN sharing and local port inspection",
    long_about = "Serve the current directory (or another path) over HTTP, with directory listings, range requests, compression, CORS, and an optional QR code.",
    subcommand_precedence_over_arg = true
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,

    /// TCP port to listen on
    #[arg(value_name = "PORT", default_value_t = 8000)]
    port: u16,

    /// Directory to serve
    #[arg(long, value_name = "PATH", default_value = ".")]
    dir: PathBuf,

    /// Explicitly enable permissive CORS (it is enabled by default)
    #[arg(long, action = ArgAction::SetTrue, conflicts_with = "no_cors")]
    cors: bool,

    /// Disable CORS headers
    #[arg(long = "no-cors", action = ArgAction::SetTrue, conflicts_with = "cors")]
    no_cors: bool,

    /// Print a terminal QR code for the LAN URL
    #[arg(long)]
    qr: bool,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// List local TCP listening sockets and bound UDP sockets
    Ps,
}

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<(), Box<dyn Error>> {
    let cli = Cli::parse();

    if let Some(Commands::Ps) = cli.command {
        return ports::print_ports();
    }

    let root = tokio::fs::canonicalize(&cli.dir).await.map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("cannot access directory '{}': {error}", cli.dir.display()),
        )
    })?;

    if !tokio::fs::metadata(&root).await?.is_dir() {
        return Err(format!("'{}' is not a directory", root.display()).into());
    }

    let listener = match TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], cli.port))).await {
        Ok(listener) => listener,
        Err(error) if error.kind() == io::ErrorKind::AddrInUse => {
            if let Some(next_port) = suggest_next_port(cli.port).await {
                eprintln!(
                    "\x1b[31m✗\x1b[0m Port {} is already in use. Try: \x1b[1mr-host {}\x1b[0m",
                    cli.port, next_port
                );
            } else {
                eprintln!(
                    "\x1b[31m✗\x1b[0m Port {} is already in use, and no nearby free port was found.",
                    cli.port
                );
            }
            return Err(Box::new(error));
        }
        Err(error) => return Err(Box::new(error)),
    };

    let bound_port = listener.local_addr()?.port();
    let local_url = format!("http://127.0.0.1:{bound_port}");
    let lan_ip = local_ip().ok();
    let lan_url = lan_ip
        .map(|ip| url_for_ip(ip, bound_port))
        .unwrap_or_else(|| format!("http://<LAN-IP>:{bound_port}"));
    let cors_enabled = cli.cors || !cli.no_cors;

    print_banner(&local_url, &lan_url, &root, cors_enabled);

    if cli.qr {
        let qr_url = lan_ip
            .map(|ip| url_for_ip(ip, bound_port))
            .unwrap_or_else(|| local_url.clone());
        println!("\n  Scan to open on another device:");
        if let Err(error) = qr2term::print_qr(&qr_url) {
            eprintln!("Could not render QR code: {error}");
        }
    }

    let app = server::build_app(server::AppState { root }, cors_enabled);
    println!("\n  Press Ctrl+C to stop.\n");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    Ok(())
}

async fn suggest_next_port(start: u16) -> Option<u16> {
    let first = start.checked_add(1)?;
    let last = start.saturating_add(20);

    for candidate in first..=last {
        if let Ok(listener) = TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], candidate))).await {
            drop(listener);
            return Some(candidate);
        }
    }

    None
}

fn url_for_ip(ip: IpAddr, port: u16) -> String {
    match ip {
        IpAddr::V4(address) => format!("http://{address}:{port}"),
        IpAddr::V6(address) => format!("http://[{address}]:{port}"),
    }
}

fn print_banner(local_url: &str, lan_url: &str, root: &std::path::Path, cors_enabled: bool) {
    println!("\n  \x1b[1;36mr-host\x1b[0m  \x1b[2mstatic file server\x1b[0m");
    println!("  ────────────────────────────────────────");
    println!("  Local     \x1b[1;32m{local_url}\x1b[0m");
    println!("  Network   \x1b[1;32m{lan_url}\x1b[0m");
    println!("  Directory \x1b[37m{}\x1b[0m", root.display());
    println!(
        "  CORS      {}",
        if cors_enabled { "\x1b[32menabled\x1b[0m" } else { "\x1b[90mdisabled\x1b[0m" }
    );
    println!("  ────────────────────────────────────────");
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};

        let ctrl_c = async {
            if let Err(error) = tokio::signal::ctrl_c().await {
                eprintln!("Failed to listen for Ctrl+C: {error}");
            }
        };

        let terminate = async {
            match signal(SignalKind::terminate()) {
                Ok(mut stream) => {
                    let _ = stream.recv().await;
                }
                Err(error) => eprintln!("Failed to install SIGTERM handler: {error}"),
            }
        };

        tokio::select! {
            _ = ctrl_c => {},
            _ = terminate => {},
        }
    }

    #[cfg(not(unix))]
    if let Err(error) = tokio::signal::ctrl_c().await {
        eprintln!("Failed to listen for Ctrl+C: {error}");
    }
}
