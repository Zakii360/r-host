# r-host

<p align="center"><img src="assets/r-host-logo.svg" alt="r-host logo" width="320"></p>

<p align="center">
  <a href="https://github.com/Zakii360/r-host/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/Zakii360/r-host/actions/workflows/ci.yml/badge.svg?branch=master"></a>
  <a href="https://github.com/Zakii360/r-host/releases"><img alt="Releases" src="https://img.shields.io/github/v/release/Zakii360/r-host?display_name=tag"></a>
  <a href="LICENSE-MIT"><img alt="License" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue"></a>
  <img alt="Windows, macOS, Linux" src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-647A8B">
</p>

**A native Rust alternative to `python3 -m http.server` for sharing local files.** r-host serves a folder or one file over HTTP, including directory listings, LAN access, compression, byte-range streaming, request logs, an optional QR code, and local port inspection.

It is a single native Rust executable. Once installed, run `r-host` from any project folder; no runtime or project dependencies are required.

## Install

### Windows

Install the latest Windows build and add it to your user PATH from PowerShell:

```powershell
irm https://raw.githubusercontent.com/Zakii360/r-host/master/install.ps1 | iex
```

Open a new terminal after installation. The installer downloads the latest published release; it does not compile the project. The first published release is created from a `v*` tag.

### Other platforms

Download the matching archive from [GitHub Releases](https://github.com/Zakii360/r-host/releases), extract the `r-host` executable, and place it in a directory on your PATH. Each release also includes `SHA256SUMS.txt` so the archive can be verified before use.

### Install from crates.io

After the package is published, install the latest version with:

```sh
cargo install r-host
```

This builds the executable once and installs it on your PATH. Future runs use the installed binary directly.

### Install with Rust

A stable Rust toolchain is required when installing from source:

```sh
cargo install --git https://github.com/Zakii360/r-host
```

Or, from a local checkout:

```sh
cargo install --path .
```

This compiles and installs the executable once. After that, run `r-host` directly. You do not need to run Cargo each time.

On Windows, after building with `cargo build --release`, the executable is at `target\release\r-host.exe`. To install that existing build without compiling again, run this from the repository root in PowerShell:

```powershell
New-Item -ItemType Directory -Force "$HOME\.cargo\bin" | Out-Null
Copy-Item .\target\release\r-host.exe "$HOME\.cargo\bin\r-host.exe"
```

The Rust installer normally adds this directory to PATH.

## Compare it on your machine

There are no published speed numbers yet. The commands below compare the same 1 MiB file on the same computer against Python's built-in HTTP server. Use the output from your own machine rather than relying on a fixed benchmark claim.

Create the test file:

```sh
mkdir -p benchmark-data
python3 -c "from pathlib import Path; Path('benchmark-data/sample.bin').write_bytes(b'x' * 1048576)"
```

Start both servers in separate terminals:

```sh
r-host ./benchmark-data 8001
python3 -m http.server 8002 --bind 127.0.0.1 --directory ./benchmark-data
```

Run the requests in a third terminal with [hyperfine](https://github.com/sharkdp/hyperfine) and curl:

```sh
hyperfine --warmup 3 --runs 30 \
  'curl --fail --silent --show-error -o /dev/null http://127.0.0.1:8001/sample.bin' \
  'curl --fail --silent --show-error -o /dev/null http://127.0.0.1:8002/sample.bin'
```

Keep the server versions, file, machine, and command the same when comparing results. Save the output alongside the OS and CPU details when sharing a result.

## Usage

```text
r-host [PATH] [PORT]
r-host ps
```

| Command | Description |
| --- | --- |
| `r-host` | Serve the current directory on port 8000 |
| `r-host ./public` | Serve a directory on port 8000 |
| `r-host ./public 3000` | Serve a directory on port 3000 |
| `r-host ./index.html 3000` | Serve one file on port 3000 |
| `r-host 3000` | Serve the current directory on port 3000 |
| `r-host ps` | List TCP listeners and bound UDP sockets with PID and process name |
| `--qr` | Print a terminal QR code for the LAN URL |
| `--no-cors` | Disable CORS headers |

A single-file target is available at both `/` and `/<filename>`. A directory target serves `index.html` automatically when present; otherwise, it displays a directory listing.

The server binds to `0.0.0.0`, making it reachable from other devices on the same network. Startup output includes the local URL and a network URL discovered from the host interfaces. If the requested port is occupied, r-host suggests another nearby port.

## Features

- Multi-threaded Tokio runtime and Axum HTTP server.
- Directory index detection and styled directory listings with file sizes and modification times.
- Single-file serving without exposing sibling files.
- Single byte-range streaming without reading the whole file into memory. Multiple ranges are served as a normal full response.
- Gzip and Brotli compression for eligible responses. Partial content responses are not compressed.
- CORS is enabled by default and can be disabled with `--no-cors`.
- Request logs include status, method, path, and elapsed time.
- `r-host ps` reports listening TCP sockets and bound UDP sockets.

## Tests

Run the automated test suite:

```sh
cargo test --all-targets
```

The tests cover static file retrieval, missing paths, directory listings, HEAD responses, byte ranges, and single-file mode.

A ready-to-serve sample site and repeatable manual smoke-test steps are in [tests/README.md](tests/README.md).

## Network and security

The selected directory is made available to every device that can reach the host's network interface. Do not run r-host from a directory containing credentials, private keys, or files you do not intend to share. Single-file mode serves only the selected file. CORS is a browser cross-origin policy and does not provide authentication or access control.

## License

Licensed under either the MIT License or Apache License, Version 2.0, at your option. See [LICENSE-MIT](LICENSE-MIT) and [LICENSE-APACHE](LICENSE-APACHE).
