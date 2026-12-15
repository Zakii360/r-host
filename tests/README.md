# Manual smoke test

This sample site exercises the main static-serving paths without requiring a separate project.

## Start the server

From the repository root:

```powershell
cargo run --release -- .\tests\fixtures\site 8080
```

After building, the executable can be run directly:

```powershell
.\target\release\r-host.exe .\tests\fixtures\site 8080
```

Or, after installing r-host on PATH:

```powershell
r-host .\tests\fixtures\site 8080
```

Open <http://127.0.0.1:8080> in a browser.

## Check these paths

| URL | Expected result |
| --- | --- |
| `/` | Loads the sample site's index page |
| `/hello.txt` | Displays a text file |
| `/docs/notes.txt` | Displays a nested file |
| `/assets/details.txt` | Displays another static asset |
| `/listing/` | Displays the generated directory listing |
| `/not-found.txt` | Returns HTTP 404 |

## Check byte ranges

Run this in a second terminal:

```powershell
curl.exe -i -H "Range: bytes=0-3" http://127.0.0.1:8080/assets/range.txt
```

A successful range response has status `206 Partial Content`, a `Content-Range: bytes 0-3/16` header, and the body `0123`.

## Stop the server

Press Ctrl+C in the terminal running r-host.
