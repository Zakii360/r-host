# r-host

A static file server for local development. It is a practical alternative to `python3 -m http.server`, with directory listings, LAN access, compression, byte-range streaming, request logs, an optional QR code, and a local port inspector.

## Install

Install the current checkout:

```sh
cargo install --path .
```

Install directly from GitHub:

```sh
cargo install --git https://github.com/Zakii360/r-host
```

Both commands require a stable Rust toolchain.

## Usage

```text
r-host [PORT] [--dir PATH] [--cors] [--no-cors] [--qr]
r-host ps
```

| Command or option | Description |
| --- | --- |
| `r-host` | Serve the current directory on port `8000` |
| `r-host 3000` | Serve on port `3000` |
| `--dir ./public` | Serve a different directory |
| `--cors` | Explicitly enable permissive CORS; enabled by default |
| `--no-cors` | Disable CORS |
| `--qr` | Print a terminal QR code for the LAN URL |
| `r-host ps` | List TCP listeners and bound UDP sockets with PID and process name |

The server binds to `0.0.0.0`, making it reachable from other devices on the same network. The startup output includes the loopback URL and a network URL discovered from the host interfaces. If the requested port is occupied, r-host reports a nearby port to try rather than silently switching ports.

## Features

- Multi-threaded Tokio runtime and Axum HTTP server.
- Automatically serves `index.html` when one is present.
- Generates a directory listing when a directory has no index file. Listings include folder and file icons, file sizes, and modification times.
- Streams single byte-range requests without reading the whole file into memory. Multiple ranges are served as a normal full response.
- Gzip and Brotli compression for eligible responses. Partial content responses are not compressed.
- CORS is enabled by default and can be disabled with `--no-cors`.
- Request logs include status, method, path, and elapsed time.
- `r-host ps` uses the `listeners` crate to report listening TCP sockets and bound UDP sockets with process IDs and names.

## Tests and load checks

Run the test suite:

```sh
cargo test
```

The tests cover static file retrieval, missing paths, directory listings, HEAD responses, and byte-range requests.

For a local throughput check, start the server and use `oha` or `hey` from another terminal:

```sh
oha -n 10000 -c 100 http://127.0.0.1:8000/
# or
hey -n 10000 -c 100 http://127.0.0.1:8000/hello.txt
```

To check streaming against a large file:

```sh
curl -H 'Range: bytes=0-1048575' -o /dev/null http://127.0.0.1:8000/video.mp4
```

## Network and security

The selected directory is made available to every device that can reach the host's network interface. Do not run r-host from a directory containing credentials, private keys, or files you do not intend to share. CORS is a browser cross-origin policy and does not provide authentication or access control.

## License

The package is licensed under either MIT or Apache-2.0, as declared in `Cargo.toml`. The MIT license text is included in `LICENSE-MIT`. The Apache-2.0 license text is available at [apache.org/licenses/LICENSE-2.0](https://www.apache.org/licenses/LICENSE-2.0).
