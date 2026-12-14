# LiteChrome Hybrid 0.9.3 — Release Candidate Report

## Summary

Version 0.9.3 is a smoothness- and UI-correctness candidate built on the existing WebView2 renderer. Servo integration remains paused: the previous Servo Lab build consumed substantial disk space before a runtime benchmark was available, and there is no evidence yet that it improves the target machine's user-perceived performance.

The 0.9.3 changes focus on reducing avoidable work in the browser chrome and AdBlock script while keeping the existing WebView2 rendering quality, JavaScript/JIT and GPU acceleration unchanged.

## User-provided measurement baseline

The user reported the following results on the optimized WebView2 build:

| Workload | Reported RAM |
|---|---:|
| One Google tab | 100–150 MB |
| One ordinary website | 100–200 MB |
| Five Google tabs | 200–400 MB |
| Ten Google tabs | 200–450 MB |
| Heavy website | 400–550 MB |
| Three YouTube 4K videos with sound | 500–800 MB |
| 30-minute session growth | +20–70 MB |
| One discarded tab | 100–200 MB reduction |

The historical comparison baseline is approximately 1,080 MB. The 35% and 50% reduction targets are 702 MB and 540 MB respectively.

The RAM metric used in those observations was not specified. Working Set and Private Bytes are not interchangeable, so future comparisons must use the same metric and include both values. These are measurements reported by the user, not measurements generated for this candidate.

## Changes in 0.9.3

### Smoothness and AdBlock

- Replaced linear scans through the AdBlock domain list with a `Set` and hostname-suffix checks.
- Removed the old global monkey-patching of common DOM methods in earlier 0.9.x work; URL interception remains restricted to script, iframe and image elements.
- Moved cosmetic MutationObserver inspection into bounded idle callbacks, processing up to 48 queued nodes per task. A timed fallback is used when `requestIdleCallback` is unavailable.
- Kept the mutation queue bounded and cursor-based to avoid repeated array shifting.

### Toolbar and tabs

- Reused tab DOM nodes by stable tab ID and moved only the nodes whose order actually changes.
- Active-tab changes now toggle active classes in place rather than rebuilding the entire tab strip.
- Title and URL tooltips update without requiring a tab-strip rebuild.
- Added an in-toolbar tab context menu for pin/unpin, duplicate, close and close-other-tabs.
- Pinning/unpinning now moves the tab into or out of the pinned group at the left of the strip.
- Closing the active tab selects its adjacent neighbor instead of always selecting the final tab.
- Existing drag-and-drop tab reordering is retained.

### Resource behavior inherited from 0.9.2

- Active tab is restored to WebView2 `MemoryUsageLevel::Normal`.
- On a healthy 8 GiB system, the latest background tab remains Normal and the next eligible background tab uses Low; older views are discarded when the adaptive budget is exceeded.
- Lower memory availability and Windows memory pressure reduce the live WebView budget.
- Menu WebView is created lazily and dropped when the menu closes.
- GPU acceleration and JavaScript/JIT remain enabled.

WebView2's Low memory target is best-effort. Microsoft documents that it may swap related memory to disk and that applications should restore Normal when a WebView becomes active; this can affect wake latency. This implementation does not combine MemoryUsageLevel with TrySuspend/Resume.

## Why low RAM can still feel slow

The reported numbers are encouraging, but RAM usage alone does not measure smoothness. Potential causes include:

- Hidden WebViews moved to Low and then swapped back when selected.
- Too many tab-strip DOM replacements during active-tab changes.
- AdBlock work competing with page layout and scrolling.
- Excessive host-to-WebView IPC/evaluate-script calls.
- GPU driver, video decode, frame pacing or storage pressure unrelated to the browser process's headline RAM number.

Version 0.9.3 addresses the first four at the application/script level. It does not prove a frame-time improvement without Windows profiling.

## Important trade-offs and limitations

- On a healthy 8 GiB machine, the warm-tab policy retains the most recent background tab at Normal and the next one at Low. This can use more RAM than an aggressive discard policy, but should reduce reloads and some tab-switch delays.
- Low memory target can itself cause wake latency. Compare Normal vs Low on the same tab-switch workload.
- Active media and internal pages are protected; several simultaneous 4K videos can exceed the general RAM target. Do not force-disable GPU or hardware decoding just to reach a lower number.
- The toolbar is still a WebView. Moving it to native Rust UI may reduce the memory floor, but it is a larger UI rewrite and is not part of this candidate. The memory sampler also reports process-tree CPU usage averaged between samples, but it does not measure frame time or input latency.
- AdBlock remains heuristic, not a full browser-engine network request filter.
- Extension support remains limited to the implemented content-script CSS/JS subset, not full Chrome extension APIs.
- Password storage inherits an insecure custom XOR/FNV design. Do not use it for real passwords until replaced with authenticated encryption and a safe key-management design.
- Profile isolation and cross-profile session restoration still require further security validation.

## Build and disk-space policy

- No Servo dependencies were added.
- Cargo jobs default to one.
- Incremental artifacts and debug symbols are disabled to reduce build-time disk use.
- Release uses `opt-level=2` and avoids full LTO to limit linker memory and build time.
- `CARGO_TARGET_DIR` can be redirected to another local drive.
- Build scripts check available disk space before compiling.

## Validation performed in the packaging environment

Passed:

- Cargo.toml parsed with Python `tomllib`, package version 0.9.3.
- HTML parser completed for toolbar, menu and internal pages.
- Node.js syntax checks passed for all three inline UI scripts.
- Node.js syntax checks passed for AdBlock bootstrap and page shortcut bridge extracted from Rust raw strings.
- Source assertions passed for pin-group reordering and adjacent-tab selection; corresponding Rust unit tests are included but not executed here.
- Source-level assertions passed for keyed tab nodes, active-class updates, context-menu action wiring, idle AdBlock scheduling, Set-based domain matching and all `TabItem` initializers.
- ZIP archive integrity verified.

Not run:

- `cargo check` or `cargo test`, because Rust/Cargo is unavailable in the packaging environment.
- PowerShell parser or script execution, because PowerShell is unavailable here.
- Windows WebView2 Runtime validation.
- RAM, CPU, GPU, frame-time, input-latency, tab-wake-latency or 30-minute soak benchmarks of 0.9.3.

This is a candidate build for Windows testing, not a verified stable release. Do not infer that 0.9.3 has achieved the 35–50% RAM target until the exact same workloads and measurement metric are run against it.
