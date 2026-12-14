# LiteChrome Hybrid 0.9.3 — Optimization Notes

## Focus

Servo Lab build is paused. WebView2 remains the production rendering engine while the Rust browser core focuses on lifecycle, UI and resource policy.

## 0.9.2 changes

- Keep up to three content WebViews on a healthy 8 GiB machine (active + one MRU background tab at Normal + one at Low), reducing the budget only when system memory pressure rises.
- Use WebView2 `MemoryUsageLevel::Low` on the next-most-recent eligible background tab rather than all background tabs.
- Remove global AdBlock hooks on `document.createElement` and `Element.prototype.setAttribute`.
- Restrict AdBlock URL hooks to script, iframe and image prototypes. Process mutation bursts in bounded animation-frame batches with an indexed queue.
- Skip redundant toolbar state IPC/evaluate_script when the serialized state payload has not changed.
- Preserve toolbar tab/bookmark DOM if the corresponding data signature has not changed.
- Fix Ctrl+Shift+E shortcut precedence and tab reorder insertion semantics.
- Clarify auto-sleep timer semantics and hard-reload limitations.

## Quality constraints

- Do not disable GPU acceleration by default.
- Do not disable JS JIT.
- Do not lower image/video resolution or codec quality.
- Do not force all media/background work to stop.
- Optimize UI and resource lifecycle before replacing engine or allocator.

## Not yet verified

Static JS/TOML/ZIP checks can be performed in the packaging environment. Rust compilation, unit tests, PowerShell parsing, WebView2 runtime behavior and real frame-time/RAM measurements must still be run on Windows.


## 0.9.3 changes

- Replace full tab-strip rebuilds on active-tab changes with stable keyed DOM nodes and in-place active-class updates; move DOM nodes only when ordering actually changes.
- Add a native-feeling in-toolbar tab context menu for pin/unpin, duplicate, close and close-other-tabs.
- Add title/URL tooltip updates without forcing tab-strip re-render.
- Group pinned tabs at the beginning of the tab strip when pin state changes.
- Select the adjacent tab when closing the active tab.
- Use a Set and hostname suffix checks for faster AdBlock domain matching.
- Schedule AdBlock mutation-node inspection through bounded idle callbacks, with an 80 ms timer fallback, instead of occupying every animation frame.

These are targeted reductions in UI/AdBlock overhead. They are not a substitute for ETW/DevTools frame-time profiling on Windows. The toolbar itself is still hosted in a WebView; moving it to native Rust UI is a larger follow-up optimization, not included here.
