# LiteChrome Hybrid 0.9.3 — Static Test Results

## Passed in the packaging environment

- `Cargo.toml` parsed with Python `tomllib`; package version is 0.9.3.
- All eight Rust source files passed a delimiter-structure scan using the Rust lexer.
- Node.js syntax check passed for inline scripts in toolbar, menu and internal pages.
- Python HTML parser completed for toolbar, menu and internal pages.
- Node.js syntax check passed for updated AdBlock bootstrap after Set-based host matching and idle-time DOM scanning.
- Checked keyed tab-strip DOM update logic, tooltip updates and Chrome-like tab context menu wiring by source inspection.
- Checked that the context menu actions are wired to existing Rust IPC actions: pin, duplicate, close and close-other-tabs.
- Added Rust unit tests for pin-group insertion and adjacent-tab selection; execution is pending Windows/Rust toolchain.
- Updated process-tree sampler to report CPU percentage alongside Working Set and Private Bytes; PowerShell execution remains unverified in this environment.
- Node.js syntax check passed for `ADBLOCK_INIT_JS` and `PAGE_SHORTCUT_BRIDGE_JS` extracted from Rust raw strings.
- Confirmed all seven `TabItem` construction sites initialize `adblock_in_init`.
- Confirmed `sync_internal_tabs` only updates the active internal page.
- Confirmed `sync_toolbar` caches the last serialized payload and avoids duplicate `evaluate_script` calls.
- Confirmed AdBlock no longer replaces global `document.createElement` or `Element.prototype.setAttribute`.
- Confirmed Ctrl+Shift+E no longer falls through to Ctrl+E omnibox handling.
- Confirmed legacy `location.reload(true)` calls are removed.
- Confirmed reorder helper covers forward/backward insertion and missing/same-tab no-op cases in source-level tests.
- ZIP structure verified after packaging.

## Not run

- `cargo check` / `cargo test`: Rust/Cargo is not installed in the packaging environment.
- PowerShell parser and script execution: PowerShell is not installed.
- Windows WebView2 Runtime validation.
- Actual RAM, CPU, frame time, GPU usage, tab wake latency and 30-minute soak test.

## Important

Static checks do not prove Rust compilation. This update is a candidate build for Windows testing, not a verified stable release. The user's measured results are reported separately in `BENCHMARK-PLAN.md`; they are not claimed as measurements of 0.9.3.
