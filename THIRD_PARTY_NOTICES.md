# Third-party notices

## ttyd web frontend

`frontend/index.html` is the gzip-compressed production `index_html` payload
from upstream ttyd, extracted without source changes:

- Project: <https://github.com/tsl0922/ttyd>
- Revision: `2922cb89f518bae4d0fcf4d757a7419638fc71fc`
  (2026-08-12)
- Upstream source artifact: `src/html.h`
- Extracted file size: 734,380 bytes
- SHA-256: `c879d97e5ac1697475a59dd7166818a560afec9fd3b18c27fe117d48da805aac`
- License: MIT; the complete upstream notice is preserved in
  [`frontend/LICENSE.ttyd.txt`](frontend/LICENSE.ttyd.txt).

The upstream frontend build bundles xterm.js, Preact, and their declared
addons as recorded by upstream `html/package.json` and `html/yarn.lock`.
Those packages are distributed under MIT-compatible licenses; their copyright
and license terms remain with their respective authors.

The Rust implementation in this repository was written independently against
the observable upstream CLI, HTTP, WebSocket, and PTY behavior documented in
[`docs/compatibility.md`](docs/compatibility.md). It does not copy upstream C
source.
