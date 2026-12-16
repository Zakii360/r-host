# r-host

<p align="center"><img src="assets/r-host-logo.svg" alt="r-host logo" width="320"></p>

A fast static file server for local development. It is a practical alternative to `python3 -m http.server`, with directory listings, LAN access, compression, byte-range streaming, request logs, an optional QR code, and a local port inspector.

## Install

### Windows

Install the latest Windows build and add it to your user PATH from PowerShell:

```powershell
irm https://raw.githubusercontent.com/Zakii360/r-host/master/install.ps1 | iex
```

Open a new terminal after installation. The installer downloads the latest published release; it does not compile the project. The first published release is created from a `v*` tag.

### Other platforms

Download the matching archive from [GitHub Releases](https://github.com/Zakii360/r-host/releases), extract the `r-host` executable, and place it in a directory on your PATH.

### Install from crates.io

After the package is published, install the latest version with:

```sh
cargo install r-host
```

This builds the executable once and installs it on your PATH. Future runs use the installed binary directly.

### Publishing without a local terminal

The first crates.io release can be started from GitHub Actions. Create a crates.io API token, add it to the repository as an Actions secret named `CRATES_IO_TOKEN`, then open **Actions → Publish to crates.io → Run workflow**. Leave **Publish** unchecked to validate the package. Check it to publish the current version.

After the first version exists, configure **Trusted Publishing** in the crate's crates.io settings with:

- Provider: GitHub Actions
- Repository owner: `Zakii360`
- Repository: `r-host`
- Workflow file: `publish-crate.yml`

Future `v*` tags publish through GitHub Actions without a stored crates.io token. The initial API-token secret can then be removed. Publishing a crate version is permanent, so review the version and workflow output before confirming the first publish.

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
