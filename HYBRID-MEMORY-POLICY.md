# LiteChrome Hybrid 0.9.3 — Memory and Smoothness Policy

## Baseline supplied by the user

- Historical baseline: approximately 1,080 MB.
- User measurements on the optimized WebView2 build: Google 1 tab 100–150 MB; ordinary site 100–200 MB; 5 Google tabs 200–400 MB; 10 Google tabs 200–450 MB; heavy site 400–550 MB; three 4K YouTube videos with audio 500–800 MB.
- User reported 100–200 MB reduction per discarded tab and 20–70 MB growth after 30 minutes.

The measurement metric (Working Set vs Private Bytes), exact Runtime, warm/cold cache and test conditions were not specified. Preserve these as user-reported observations, not directly comparable benchmark records. The 35–50% objective relative to 1,080 MB is 702–540 MB, but it should be evaluated separately by workload.

## Runtime policy

1. Active content WebView remains at `MemoryUsageLevel::Normal`.
2. On a healthy 8 GiB machine, retain the most recently used eligible background WebView at `Normal` and the next most recent at `Low`, in addition to the active tab.
3. On a 16 GiB-class machine with a four-view budget, retain up to two recent background views at `Normal` and one additional recent view at `Low`.
4. Under memory pressure, the live WebView budget is reduced and least-recently-used eligible tabs may be discarded.
5. `Low` is a WebView2 best-effort hint, not a hard memory cap. It may reduce cache residency or swap related pages and can add wake latency.
6. This implementation does not combine `MemoryUsageLevel` with `TrySuspendAsync`/`Resume`.
7. Do not disable GPU acceleration, JavaScript/JIT or image quality as a default memory policy.

## Live content WebView budget

The most restrictive of physical RAM, memory load and available physical RAM wins.

- Physical RAM: up to 4 GiB -> 2; over 4 to 8 GiB -> 3; over 8 to 16 GiB -> 4; above 16 GiB -> 4.
- Memory load: >=92% -> 1; 85–91% -> 2; 75–84% -> 3; otherwise -> 4.
- Available RAM: <=767 MB -> 1; 768–1,535 MB -> 2; 1,536–3,071 MB -> 3; >=3,072 MB -> 4.
- If Windows memory status cannot be queried, fallback is 2.

Protected active media and internal pages can make the actual count exceed the normal budget. The budget is an adaptive policy, not a strict process count or RAM ceiling.

## Tab transition policy

- Active tab: Normal.
- The most recently used eligible background tab on a healthy 8 GiB device: Normal; the next most recent eligible tab: Low.
- Older inactive tabs: WebView2 Low.
- If total live content WebViews exceed the budget, discard least-recently-used eligible views first.
- Media playback and internal pages are protected.
- Pinned tabs retain pinned position but are not exempt from memory policy.
- `auto_sleep_minutes = 0` disables only the age-based timer. The adaptive live-view budget remains active.

Discarding destroys the WebView and reloads the URL on next use. Unsaved form state, JS heap, app state, scroll position and some session state may be lost.

## Jank reduction

- Avoid global monkey-patches to common DOM hot-path methods.
- AdBlock keeps request hooks for fetch/XHR/beacon, but DOM URL hooks are limited to script/iframe/image prototypes instead of global DOM hot-path methods.
- DOM mutation inspection runs in bounded idle callbacks (with a timed fallback), rather than consuming a slice of every animation frame.
- Toolbar tab nodes are reused by stable tab ID; active-tab changes only toggle classes, while tab metadata changes update existing nodes instead of replacing the full tab strip.
- Rust skips redundant toolbar IPC/evaluate_script when the serialized DTO is unchanged.
- Keep the most recently used background page fully warm and one additional page at low-memory target to reduce reloads without retaining every tab at full priority.

These changes reduce likely sources of UI and page-thread contention but do not prove a frame-time improvement without Windows profiling.

## UI and Chrome-like behavior

- Right-clicking a tab opens a lightweight context menu with pin/unpin, duplicate, close and close-other-tabs actions.
- The menu does not create a new WebView; it is rendered inside the existing toolbar page.
- Tab hover tooltip shows title and URL.
- Pinning/unpinning keeps pinned tabs grouped at the start of the tab strip.
- Closing the active tab selects an adjacent tab rather than always jumping to the last tab.

## Known limitations

- `MemoryUsageLevel::Low` is best-effort and may not release much RAM for some pages.
- AdBlock is heuristic and not equivalent to a native network-level request filter.
- Profile switching and cross-profile session restoration require additional isolation validation; do not treat current profile metadata as a security boundary for sensitive data.
- Password manager still uses a custom XOR/FNV design in inherited code and is not suitable for real secrets.
- Ctrl+Shift+R currently performs normal reload because the public Wry API used here does not provide a reliable WebView2 HTTP cache-bypass reload.

## Measurement requirements

Measure the full LiteChrome process tree, including WebView2 child processes. Record both Working Set and Private Bytes, CPU, page-switch latency, FPS/frame time if available, WebView count and whether content was reloaded. Keep workload, Runtime, machine, power mode, resolution, cache state and measurement metric constant across comparisons.
