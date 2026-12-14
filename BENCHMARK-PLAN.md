# LiteChrome Hybrid 0.9.3 — Benchmark Plan

## User-supplied observations

| Workload | Approximate RAM |
|---|---:|
| One Google tab | 100–150 MB |
| One ordinary website | 100–200 MB |
| Five Google tabs | 200–400 MB |
| Ten Google tabs | 200–450 MB |
| Heavy website | 400–550 MB |
| Three YouTube 4K videos with audio | 500–800 MB |
| 30-minute session growth | +20–70 MB |

The user also observed 100–200 MB reduction when a tab is hibernated. The metric and test conditions are not yet confirmed. These numbers are reference observations, not formal benchmark results.

## Baseline targets

| Metric | RAM |
|---|---:|
| Historical baseline | 1,080 MB |
| 35% reduction target | <=702 MB |
| 50% reduction target | <=540 MB |

Do not require the heavy 3x4K video case to meet the same target if doing so requires disabling GPU, hardware decoding, image quality or page functionality. Report the trade-off transparently.

## Test conditions

Use the same Windows PC, WebView2 Runtime, display resolution, window size, power mode, browser profile, website set, cache state and wait duration. Close unrelated applications. Run each scenario at least three times and compare the median. Keep both Working Set and Private Bytes.

## Scenarios

1. Cold start, one new tab; wait 60 seconds.
2. One ordinary website; wait until network and CPU settle.
3. Five tabs with fixed pages; switch repeatedly through all tabs.
4. Ten tabs; switch once through all tabs, then wait 60 seconds.
5. One heavy SPA, scrolling and typing for 2 minutes.
6. Three YouTube 4K videos with sound; record playback stability and GPU/video decode state.
7. Switch repeatedly between the two most recently used tabs and between old/discarded tabs.
8. Sleep/hibernate tabs, wake them and record reload/wake latency.
9. Run a fixed workload for 30 minutes and check memory growth.
10. Keep AdBlock on/off and compare the same SPA workload to isolate the cost of the filter.
11. Right-click a tab, duplicate it, close it and close other tabs; verify the tab strip does not flicker or rebuild unnecessarily.
12. Rapidly switch between the two most recent tabs while scrolling/typing in a SPA; compare frame-time and input response.
13. Pin/unpin tabs, drag within each group, close the active tab and verify pinned grouping plus adjacent-tab selection.

## Capture

```powershell
.\scripts\measure-memory.ps1 -DurationSeconds 60 -CsvPath .\scenario-name.csv
```

Record:
- Median and peak total Working Set.
- Median and peak total Private Bytes.
- CPU usage/seconds and process count.
- Page-switch latency and whether a tab reloaded.
- Input delay and scroll smoothness (prefer frame-time capture/ETW for deeper diagnosis).
- Playback drops, video decode behavior and lost form/session state.

## Acceptance

The 35–50% target is measured per workload against the same baseline metric. Do not accept a lower RAM number if it causes unacceptable input/scroll jank, video stutter, reloads on every tab switch or broken website behavior. A run that is already warm and a cold-start run must not be mixed.


## 0.9.3-specific checks

- Confirm the right-click tab context menu stays within the toolbar window bounds at different window sizes.
- Verify tab context actions target the clicked tab, including duplicate and close-other-tabs.
- Compare AdBlock enabled/disabled while an SPA performs frequent DOM mutations; monitor renderer CPU and scroll frame-time.
- Verify that idle callback work does not accumulate an unbounded queue; the queue is capped and processed in small batches.
