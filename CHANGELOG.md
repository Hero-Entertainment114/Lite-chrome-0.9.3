# Changelog

## 0.9.0 — Adaptive WebView2 Hybrid Core

- Pause Servo integration while its build footprint and runtime benefit remain unproven.
- Use Rust as the resource/orchestration layer and WebView2 as the rendering engine for this release line.
- Apply WebView2 `MemoryUsageLevel::Low` to hidden background tabs and restore `Normal` when active.
- Tighten the resident content-WebView budget to one on systems up to 8 GiB RAM, two on systems up to 16 GiB, and three above that, subject to global memory pressure.
- Enforce the tab budget immediately after switching to an already-resident tab.
- Allow pinned tabs to be discarded while preserving their pinned UI state.
- Protect active media playback and internal pages.
- Share a dedicated WebContext between toolbar and menu, and lazily create/drop the menu WebView.
- Improve media-state initialization so paused media sites are not permanently treated as active playback.
- Add a process-tree memory measurement script and benchmark plan.
- Keep Cargo build jobs at one, disable incremental artifacts/debug symbols and support an external target directory.

## 0.8.2 — Adaptive WebView2 experiment

- Initial system-memory-aware cap on resident content WebViews.
- Low-disk build scripts and target-directory relocation.

## 0.9.1 - Smoothness and feature correctness

- Raised the normal warm WebView budget to two on 4-8 GiB systems; severe system memory pressure still reduces it to one. This trades a bounded amount of RAM for fewer reloads during tab switching.
- Fixed fast tab switching so a successful switch always triggers the authoritative toolbar state sync.
- Reduced avoidable toolbar DOM rebuilds and debounced omnibox suggestion IPC/network requests.
- Batched AdBlock DOM mutation scanning per animation frame and removed the forced video mute in YouTube ad handling.
- Avoided injecting the full AdBlock bootstrap script again on every page-load completion.
- Limited internal-page state pushes to the active internal tab.
- Added drag-and-drop tab reordering within pinned/unpinned groups.
- Reset Settings now also reapplies live AdBlock/dark-mode/layout policy.
- Clarified unsupported Do Not Track and Chrome-extension capabilities in the UI.


## 0.9.2 - Smoothness and UI correctness
- Kept up to three live content WebViews on healthy 8 GB systems; reduced the budget only when available RAM or Windows memory pressure requires it.
- Kept the most recently used eligible background tabs at Normal memory priority; older background tabs use WebView2 Low.
- Removed global `document.createElement` and `Element.setAttribute` monkey-patching from AdBlock; intercept only script/iframe/image `src` setters and process mutation bursts in bounded animation-frame batches.
- Fixed Ctrl+Shift+E being captured by the generic Ctrl+E omnibox shortcut.
- Fixed tab reordering so a dragged tab is inserted immediately before its target tab.
- Clarified that auto-sleep time 0 disables only the timer, not the adaptive memory budget.
- Corrected the Ctrl+Shift+R behavior and UI wording: legacy `location.reload(true)` does not guarantee HTTP cache bypass in modern WebView2.
- Kept existing rendering quality, JavaScript JIT and GPU acceleration unchanged.


## 0.9.3 - UI smoothness and tab context menu
- Avoid rebuilding the entire tab strip when only the active tab changes; update active-state classes in place.
- Reuse tab DOM nodes by stable tab ID when title/state changes or tabs reorder.
- Replace right-click immediate pin/unpin with a Chrome-like tab context menu: pin/unpin, duplicate, close, close other tabs.
- Add tab title and URL tooltip.
- Optimize AdBlock host matching with a Set and hostname suffix checks.
- Move cosmetic DOM scanning from per-frame work to bounded idle callbacks, with a timed fallback.
