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
    long_about = "Serve a directory or a single file over HTTP. Usage: r-host [PATH] [PORT]. The defaults are the current directory and port 8000.",
    subcommand_precedence_over_arg = true
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,

    /// Directory or file to serve (defaults to the current directory)
    #[arg(value_name = "PATH")]
    path: Option<PathBuf>,

    /// TCP port to listen on (defaults to 8000)
    #[arg(value_name = "PORT")]
    port: Option<u16>,

    /// Directory or file to serve (legacy option; prefer the PATH argument)
    #[arg(long, value_name = "PATH", hide = true)]
    dir: Option<PathBuf>,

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

    let (selected_path, port) = resolve_path_and_port(cli.path, cli.port, cli.dir)
        .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?;

    let selected = tokio::fs::canonicalize(&selected_path).await.map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("cannot access path '{}': {error}", selected_path.display()),
        )
    })?;
    let metadata = tokio::fs::metadata(&selected).await?;

    let (root, file) = if metadata.is_dir() {
        (selected.clone(), None)
    } else if metadata.is_file() {
        let root = selected
            .parent()
            .map(PathBuf::from)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "file has no parent directory"))?;
        (root, Some(selected.clone()))
    } else {
        return Err(format!("'{}' is not a regular file or directory", selected.display()).into());
    };

    let listener = match TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], port))).await {
        Ok(listener) => listener,
        Err(error) if error.kind() == io::ErrorKind::AddrInUse => {
            if let Some(next_port) = suggest_next_port(port).await {
                eprintln!(
                    "\x1b[31m✗\x1b[0m Port {port} is already in use. Try: \x1b[1mr-host \"{}\" {next_port}\x1b[0m",
                    selected.display()
                );
            } else {
                eprintln!(
                    "\x1b[31m✗\x1b[0m Port {port} is already in use, and no nearby free port was found."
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

    print_banner(&local_url, &lan_url, &selected, cors_enabled);

    if cli.qr {
        let qr_url = lan_ip
            .map(|ip| url_for_ip(ip, bound_port))
            .unwrap_or_else(|| local_url.clone());
        println!("\n  Scan to open on another device:");
        if let Err(error) = qr2term::print_qr(&qr_url) {
            eprintln!("Could not render QR code: {error}");
        }
    }

    let app = server::build_app(server::AppState { root, file }, cors_enabled);
    println!("\n  Press Ctrl+C to stop.\n");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    Ok(())
}

fn resolve_path_and_port(
    path: Option<PathBuf>,
    port: Option<u16>,
    dir: Option<PathBuf>,
) -> Result<(PathBuf, u16), String> {
    if let Some(dir) = dir {
        if let Some(path) = path {
            if port.is_none() {
                if let Some(port) = path.to_str().and_then(|value| value.parse::<u16>().ok()) {
                    return Ok((dir, port));
                }
            }
            return Err("use either PATH or --dir, not both".to_owned());
        }
        return Ok((dir, port.unwrap_or(8000)));
    }

    match (path, port) {
        (Some(path), Some(port)) => Ok((path, port)),
        (Some(path), None) => {
            if let Some(port) = path.to_str().and_then(|value| value.parse::<u16>().ok()) {
                Ok((PathBuf::from("."), port))
            } else {
                Ok((path, 8000))
            }
        }
        (None, Some(port)) => Ok((PathBuf::from("."), port)),
        (None, None) => Ok((PathBuf::from("."), 8000)),
    }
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

fn print_banner(local_url: &str, lan_url: &str, path: &std::path::Path, cors_enabled: bool) {
    println!("\n  \x1b[1;36mr-host\x1b[0m  \x1b[2mstatic file server\x1b[0m");
    println!("  ────────────────────────────────────────");
    println!("  Local     \x1b[1;32m{local_url}\x1b[0m");
    println!("  Network   \x1b[1;32m{lan_url}\x1b[0m");
    println!("  Serving   \x1b[37m{}\x1b[0m", path.display());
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

#[cfg(test)]
mod cli_tests {
    use super::resolve_path_and_port;
    use std::path::PathBuf;

    #[test]
    fn defaults_to_current_directory_and_port_8000() {
        assert_eq!(
            resolve_path_and_port(None, None, None),
            Ok((PathBuf::from("."), 8000))
        );
    }

    #[test]
    fn accepts_path_then_port() {
        assert_eq!(
            resolve_path_and_port(Some(PathBuf::from("./public")), Some(3000), None),
            Ok((PathBuf::from("./public"), 3000))
        );
    }

    #[test]
    fn keeps_the_port_only_shortcut() {
        assert_eq!(
            resolve_path_and_port(Some(PathBuf::from("3000")), None, None),
            Ok((PathBuf::from("."), 3000))
        );
    }

    #[test]
    fn accepts_a_single_path_with_the_default_port() {
        assert_eq!(
            resolve_path_and_port(Some(PathBuf::from("./public")), None, None),
            Ok((PathBuf::from("./public"), 8000))
        );
    }

    #[test]
    fn keeps_the_legacy_dir_option_and_port_order() {
        assert_eq!(
            resolve_path_and_port(
                Some(PathBuf::from("3000")),
                None,
                Some(PathBuf::from("./public"))
            ),
            Ok((PathBuf::from("./public"), 3000))
        );
    }
}
