use crate::adblock::{self, AdBlocker};
use crate::extensions;
use crate::launcher;
use crate::pages::{self, InternalPageState};
use crate::passwords::{self, PasswordStore};
use crate::storage::{self, Bookmark, BrowserData, DownloadEntry, HistoryEntry, UserProfile};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::{Fullscreen, Window, WindowBuilder};
use url::Url;
use wry::{PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder};
#[cfg(target_os = "windows")]
use wry::{MemoryUsageLevel, WebViewExtWindows};

const TOOLBAR_BASE_HEIGHT: f64 = 82.0;
const BOOKMARKS_BAR_HEIGHT: f64 = 28.0;
const FIND_BAR_HEIGHT: f64 = 38.0;
const SUGGESTIONS_HEIGHT: f64 = 152.0;
const MENU_WIDTH: f64 = 274.0;
const MENU_HEIGHT: f64 = 412.0;
const DEFAULT_MAX_ACTIVE_WEBVIEWS: usize = 4;

// Read Windows system memory pressure without adding a crate dependency.
// The browser only uses this signal to lower the number of background WebViews;
// it never changes page quality, JavaScript/JIT settings or image resolution.
#[cfg(target_os = "windows")]
#[repr(C)]
struct MemoryStatusEx {
    dw_length: u32,
    dw_memory_load: u32,
    ull_total_phys: u64,
    ull_avail_phys: u64,
    ull_total_page_file: u64,
    ull_avail_page_file: u64,
    ull_total_virtual: u64,
    ull_avail_virtual: u64,
    ull_avail_extended_virtual: u64,
}

#[cfg(target_os = "windows")]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalMemoryStatusEx(buffer: *mut MemoryStatusEx) -> i32;
}

#[cfg(target_os = "windows")]
fn system_memory_pressure() -> Option<(u32, u64, u64)> {
    let mut status = MemoryStatusEx {
        dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
        dw_memory_load: 0,
        ull_total_phys: 0,
        ull_avail_phys: 0,
        ull_total_page_file: 0,
        ull_avail_page_file: 0,
        ull_total_virtual: 0,
        ull_avail_virtual: 0,
        ull_avail_extended_virtual: 0,
    };
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    if ok == 0 {
        return None;
    }
    Some((
        status.dw_memory_load,
        status.ull_avail_phys / (1024 * 1024),
        status.ull_total_phys / (1024 * 1024),
    ))
}

#[cfg(not(target_os = "windows"))]
fn system_memory_pressure() -> Option<(u32, u64, u64)> {
    None
}

fn max_active_webviews_for_pressure(
    memory_load_percent: u32,
    available_mb: u64,
    total_mb: u64,
) -> usize {
    // Keep a small warm-tab set for responsive switching. Tighten the budget
    // only when Windows reports real memory pressure, not merely because the
    // machine has 8 GiB or less installed RAM.
    let by_load = match memory_load_percent {
        92..=u32::MAX => 1,
        85..=91 => 2,
        75..=84 => 3,
        _ => DEFAULT_MAX_ACTIVE_WEBVIEWS,
    };
    let by_available = match available_mb {
        0..=767 => 1,
        768..=1535 => 2,
        1536..=3071 => 3,
        _ => DEFAULT_MAX_ACTIVE_WEBVIEWS,
    };
    let by_physical_ram = match total_mb {
        0..=4096 => 2,
        4097..=8192 => 3,
        8193..=16384 => 4,
        _ => DEFAULT_MAX_ACTIVE_WEBVIEWS,
    };

    by_load.min(by_available).min(by_physical_ram).max(1)
}

fn current_active_webview_budget() -> usize {
    let measured = system_memory_pressure().map(|(load, available_mb, total_mb)| {
        max_active_webviews_for_pressure(load, available_mb, total_mb)
    });
    #[cfg(target_os = "windows")]
    { measured.unwrap_or(2) }
    #[cfg(not(target_os = "windows"))]
    { measured.unwrap_or(DEFAULT_MAX_ACTIVE_WEBVIEWS) }
}

#[cfg(test)]
mod memory_policy_tests {
    use super::max_active_webviews_for_pressure;

    #[test]
    fn keeps_three_views_on_a_healthy_8_gib_machine() {
        assert_eq!(max_active_webviews_for_pressure(40, 4096, 8192), 3);
        assert_eq!(max_active_webviews_for_pressure(40, 4096, 8000), 3);
    }

    #[test]
    fn reduces_budget_only_when_memory_pressure_rises() {
        assert_eq!(max_active_webviews_for_pressure(78, 4096, 32768), 3);
        assert_eq!(max_active_webviews_for_pressure(88, 4096, 32768), 2);
        assert_eq!(max_active_webviews_for_pressure(95, 4096, 32768), 1);
    }

    #[test]
    fn available_memory_caps_the_live_view_budget() {
        assert_eq!(max_active_webviews_for_pressure(40, 4096, 32768), 4);
        assert_eq!(max_active_webviews_for_pressure(40, 2048, 32768), 3);
        assert_eq!(max_active_webviews_for_pressure(40, 1200, 32768), 2);
        assert_eq!(max_active_webviews_for_pressure(40, 500, 32768), 1);
    }

    #[test]
    fn physical_memory_sets_a_soft_upper_bound() {
        assert_eq!(max_active_webviews_for_pressure(0, u64::MAX, 32768), 4);
        assert_eq!(max_active_webviews_for_pressure(0, u64::MAX, 16384), 3);
        assert_eq!(max_active_webviews_for_pressure(0, u64::MAX, 8192), 3);
        assert_eq!(max_active_webviews_for_pressure(0, u64::MAX, 4096), 2);
        assert_eq!(max_active_webviews_for_pressure(u32::MAX, 0, 16384), 1);
    }
}


const PAGE_SHORTCUT_BRIDGE_JS: &str = r#"(function(){
  if (window.__litechromeBridge) return;
  window.__litechromeBridge = true;
  const send = (obj) => { try { window.ipc.postMessage(JSON.stringify(obj)); } catch(_){} };

  // Theo dõi thay đổi URL trên SPA (YouTube, Facebook, v.v.)
  let lastHref = location.href;
  const notifyUrl = () => {
    const cur = location.href;
    if (cur && cur !== lastHref && !cur.startsWith('data:') && !cur.startsWith('about:')) {
      lastHref = cur;
      send({ type: 'spa_url_changed', tab_id: window.__litechromeTabId || 0, url: cur });
    }
  };
  const wrapHist = (fn) => function() {
    const res = fn.apply(this, arguments);
    setTimeout(notifyUrl, 50);
    return res;
  };
  if (history.pushState) history.pushState = wrapHist(history.pushState);
  if (history.replaceState) history.replaceState = wrapHist(history.replaceState);
  window.addEventListener('popstate', () => setTimeout(notifyUrl, 50));
  window.addEventListener('hashchange', () => setTimeout(notifyUrl, 50));
  window.addEventListener('yt-navigate-finish', () => setTimeout(notifyUrl, 80));

  // Theo dõi media theo sự kiện thay vì quét toàn DOM theo chu kỳ.
  // Cách này giảm CPU nền, đồng thời vẫn bảo vệ tab đang phát audio/video khỏi chế độ ngủ.
  let lastPlaying = null;
  const reportMediaState = () => {
    const media = document.querySelectorAll('video, audio');
    let playing = false;
    for (let i = 0; i < media.length; i++) {
      if (!media[i].paused && !media[i].ended) {
        playing = true;
        break;
      }
    }
    if (playing !== lastPlaying) {
      lastPlaying = playing;
      send({ type: 'media_state', tab_id: window.__litechromeTabId || 0, playing });
    }
  };
  ['play', 'pause', 'ended', 'emptied'].forEach((name) => {
    document.addEventListener(name, reportMediaState, true);
  });
  setTimeout(reportMediaState, 0);
  document.addEventListener('DOMContentLoaded', reportMediaState, { once: true });

  window.addEventListener('keydown', function(e) {
    const ctrl = e.ctrlKey || e.metaKey;
    const alt = e.altKey;
    const key = (e.key || '').toLowerCase();

    if (ctrl && !e.shiftKey && key === 't') { e.preventDefault(); send({type:'new_tab', url:null}); }
    else if (ctrl && e.shiftKey && key === 't') { e.preventDefault(); send({type:'reopen_closed'}); }
    else if ((ctrl && key === 'w') || (ctrl && e.key === 'F4')) { e.preventDefault(); send({type:'close_active_tab'}); }
    else if (ctrl && e.key === 'Tab') { e.preventDefault(); send({type:'cycle_tab', dir: e.shiftKey ? -1 : 1}); }
    else if (ctrl && e.key === 'PageDown') { e.preventDefault(); send({type:'cycle_tab', dir: 1}); }
    else if (ctrl && e.key === 'PageUp') { e.preventDefault(); send({type:'cycle_tab', dir: -1}); }
    else if (ctrl && !e.shiftKey && /^[1-8]$/.test(e.key)) { e.preventDefault(); send({type:'switch_tab_index', index: parseInt(e.key,10)-1}); }
    else if (ctrl && !e.shiftKey && e.key === '9') { e.preventDefault(); send({type:'switch_tab_index', index: -1}); }
    else if ((ctrl && !e.shiftKey && (key === 'l' || key === 'k' || key === 'e')) || (alt && key === 'd') || e.key === 'F6') { e.preventDefault(); send({type:'focus_url'}); }
    else if ((ctrl && e.shiftKey && key === 'r') || (e.shiftKey && e.key === 'F5')) { e.preventDefault(); location.reload(); }
    else if ((ctrl && key === 'r') || e.key === 'F5') { e.preventDefault(); location.reload(); }
    else if (e.key === 'Escape') { window.stop(); send({type:'escape_pressed'}); }
    else if (alt && e.key === 'ArrowLeft') { e.preventDefault(); history.back(); }
    else if (alt && e.key === 'ArrowRight') { e.preventDefault(); history.forward(); }
    else if (alt && e.key === 'Home') { e.preventDefault(); send({type:'home'}); }
    else if (ctrl && e.shiftKey && key === 'd') { e.preventDefault(); send({type:'bookmark_all_tabs'}); }
    else if (ctrl && !e.shiftKey && key === 'd') { e.preventDefault(); send({type:'toggle_bookmark'}); }
    else if (ctrl && e.shiftKey && key === 'b') { e.preventDefault(); send({type:'toggle_bookmarks_bar'}); }
    else if (ctrl && e.shiftKey && key === 'o') { e.preventDefault(); send({type:'open_internal', page:'bookmarks'}); }
    else if (ctrl && e.shiftKey && key === 'e') { e.preventDefault(); send({type:'open_internal', page:'extensions'}); }
    else if (ctrl && e.shiftKey && key === 'p') { e.preventDefault(); send({type:'open_internal', page:'passwords'}); }
    else if (ctrl && e.shiftKey && key === 'm') { e.preventDefault(); send({type:'open_internal', page:'accounts'}); }
    else if (ctrl && key === 'h') { e.preventDefault(); send({type:'open_internal', page:'history'}); }
    else if (ctrl && key === 'j') { e.preventDefault(); send({type:'open_internal', page:'downloads'}); }
    else if (ctrl && key === 'f') { e.preventDefault(); send({type:'toggle_find', open:true}); }
    else if ((ctrl && !e.shiftKey && key === 'g') || (!e.shiftKey && e.key === 'F3')) { e.preventDefault(); send({type:'find_next', backwards:false}); }
    else if ((ctrl && e.shiftKey && key === 'g') || (e.shiftKey && e.key === 'F3')) { e.preventDefault(); send({type:'find_next', backwards:true}); }
    else if (ctrl && (e.key === '=' || e.key === '+')) { e.preventDefault(); send({type:'zoom', delta:0.1}); }
    else if (ctrl && e.key === '-') { e.preventDefault(); send({type:'zoom', delta:-0.1}); }
    else if (ctrl && e.key === '0') { e.preventDefault(); send({type:'zoom', delta:0, reset:true}); }
    else if (ctrl && !e.shiftKey && key === 'p') { e.preventDefault(); send({type:'print_page'}); }
    else if (ctrl && !e.shiftKey && key === 's') { e.preventDefault(); send({type:'save_page'}); }
    else if (ctrl && key === 'u') { e.preventDefault(); send({type:'view_source'}); }
    else if (ctrl && e.shiftKey && key === 'p') { e.preventDefault(); send({type:'open_internal', page:'passwords'}); }
    else if (ctrl && e.shiftKey && key === 'e') { e.preventDefault(); send({type:'open_internal', page:'extensions'}); }
    else if (ctrl && e.shiftKey && key === 'm') { e.preventDefault(); send({type:'open_internal', page:'accounts'}); }
    else if ((ctrl && e.key === ',') || (alt && key === 'f')) { e.preventDefault(); send({type:'open_internal', page:'settings'}); }
    else if (ctrl && e.shiftKey && key === 'Delete') { e.preventDefault(); send({type:'clear_history'}); }
    else if (e.key === 'F11') { e.preventDefault(); send({type:'toggle_fullscreen'}); }
    else if (e.key === 'F12' || (ctrl && e.shiftKey && (key === 'i' || key === 'c'))) { e.preventDefault(); send({type:'open_devtools'}); }
  }, true);
})();"#;

#[derive(Debug, Clone)]
pub enum UserEvent {
    ToolbarIpc(String),
    UrlChanged(usize, String),
    TitleChanged(usize, String),
    PageStarted(usize),
    PageLoaded(usize, String),
    OpenPopupInTab(String),
    DownloadStarted(String, String),
    DownloadCompleted(String, bool),
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
enum IpcAction {
    #[serde(rename = "ready")]
    Ready,
    #[serde(rename = "window_drag")]
    WindowDrag,
    #[serde(rename = "window_minimize")]
    WindowMinimize,
    #[serde(rename = "window_maximize")]
    WindowMaximize,
    #[serde(rename = "window_close")]
    WindowClose,
    #[serde(rename = "new_tab")]
    NewTab { url: Option<String>, incognito: Option<bool> },
    #[serde(rename = "open_internal")]
    OpenInternal { page: String },
    #[serde(rename = "set_internal_page")]
    SetInternalPage { page: String },
    #[serde(rename = "switch_tab")]
    SwitchTab { id: usize },
    #[serde(rename = "switch_tab_index")]
    SwitchTabIndex { index: isize },
    #[serde(rename = "cycle_tab")]
    CycleTab { dir: isize },
    #[serde(rename = "close_tab")]
    CloseTab { id: usize },
    #[serde(rename = "close_other_active")]
    CloseOtherActive,
    #[serde(rename = "close_active_tab")]
    CloseActiveTab,
    #[serde(rename = "reopen_closed")]
    ReopenClosed,
    #[serde(rename = "toggle_pin")]
    TogglePin { id: usize },
    #[serde(rename = "reorder_tabs")]
    ReorderTabs { from_id: usize, to_id: usize },
    #[serde(rename = "duplicate_tab")]
    DuplicateTab,
    #[serde(rename = "navigate")]
    Navigate { input: String },
    #[serde(rename = "toggle_suggestions")]
    ToggleSuggestions { open: bool },
    #[serde(rename = "spa_url_changed")]
    SpaUrlChanged { tab_id: usize, url: String },
    #[serde(rename = "media_state")]
    MediaState { tab_id: usize, playing: bool },
    #[serde(rename = "ad_blocked")]
    AdBlocked { count: usize },
    #[serde(rename = "home")]
    Home,
    #[serde(rename = "back")]
    Back,
    #[serde(rename = "forward")]
    Forward,
    #[serde(rename = "reload")]
    Reload,
    #[serde(rename = "hard_reload")]
    HardReload,
    #[serde(rename = "stop_loading")]
    StopLoading,
    #[serde(rename = "escape_pressed")]
    EscapePressed,
    #[serde(rename = "focus_url")]
    FocusUrl,
    #[serde(rename = "print_page")]
    PrintPage,
    #[serde(rename = "save_page")]
    SavePage,
    #[serde(rename = "view_source")]
    ViewSource,
    #[serde(rename = "toggle_fullscreen")]
    ToggleFullscreen,
    #[serde(rename = "zoom")]
    Zoom { delta: f64, reset: Option<bool> },
    #[serde(rename = "find")]
    Find { query: String, backwards: Option<bool> },
    #[serde(rename = "find_next")]
    FindNext { backwards: bool },
    #[serde(rename = "toggle_find")]
    ToggleFind { open: bool },
    #[serde(rename = "toggle_menu")]
    ToggleMenu { open: Option<bool> },
    #[serde(rename = "toggle_bookmark")]
    ToggleBookmark,
    #[serde(rename = "bookmark_all_tabs")]
    BookmarkAllTabs,
    #[serde(rename = "remove_bookmark")]
    RemoveBookmark { url: String },
    #[serde(rename = "toggle_bookmarks_bar")]
    ToggleBookmarksBar,
    #[serde(rename = "clear_history")]
    ClearHistory,
    #[serde(rename = "clear_all_data")]
    ClearAllData { clear_history: bool, clear_passwords: bool },
    #[serde(rename = "export_backup")]
    ExportBackup,
    #[serde(rename = "reset_settings")]
    ResetSettings,
    #[serde(rename = "toggle_adblock")]
    ToggleAdblock,
    #[serde(rename = "toggle_dark_web")]
    ToggleDarkWeb,
    #[serde(rename = "open_devtools")]
    OpenDevtools,
    #[serde(rename = "sleep_inactive")]
    SleepInactive,
    #[serde(rename = "launch_chrome")]
    LaunchChrome,
    #[serde(rename = "save_settings")]
    SaveSettings {
        home_url: String,
        search_engine_url: String,
        startup_mode: String,
        theme: String,
        show_home_button: bool,
        show_bookmarks_bar: bool,
        dark_web_mode: bool,
        default_zoom: f64,
        auto_sleep_minutes: u64,
        do_not_track: bool,
        adblock_enabled: bool,
        launcher_disable_gpu: bool,
        launcher_disable_images: bool,
        launcher_renderer_limit: u8,
        launcher_cache_mb: u32,
    },
    #[serde(rename = "toggle_extension")]
    ToggleExtension { id: String },
    #[serde(rename = "install_extension")]
    InstallExtension { path: String },
    #[serde(rename = "remove_extension")]
    RemoveExtension { id: String },
    #[serde(rename = "create_profile")]
    CreateProfile { name: String, email: Option<String> },
    #[serde(rename = "update_profile")]
    UpdateProfile { id: String, name: String, email: Option<String> },
    #[serde(rename = "delete_profile")]
    DeleteProfile { id: String },
    #[serde(rename = "switch_profile")]
    SwitchProfile { id: String },
    #[serde(rename = "google_signin")]
    GoogleSignin,
    #[serde(rename = "import_chrome_bookmarks")]
    ImportChromeBookmarks,
    #[serde(rename = "add_password")]
    AddPassword { site: String, username: String, password: String },
    #[serde(rename = "delete_password")]
    DeletePassword { id: String },
    #[serde(rename = "set_master_password")]
    SetMasterPassword { master: String },
    #[serde(rename = "unlock_passwords")]
    UnlockPasswords { master: String },
    #[serde(rename = "import_passwords_csv")]
    ImportPasswordsCsv { path: String },
}

#[derive(Debug, Serialize)]
struct TabStateDto {
    id: usize,
    title: String,
    url: String,
    sleeping: bool,
    pinned: bool,
    incognito: bool,
    zoom: f64,
}

#[derive(Debug, Serialize)]
struct ToolbarSyncDto {
    tabs: Vec<TabStateDto>,
    active_id: usize,
    is_bookmarked: bool,
    show_bookmarks_bar: bool,
    show_home_button: bool,
    theme: String,
    find_open: bool,
    suggestions_open: bool,
    bookmarks: Vec<Bookmark>,
    profiles: Vec<UserProfile>,
    active_profile_id: String,
}

struct TabItem {
    id: usize,
    title: String,
    url: String,
    pinned: bool,
    incognito: bool,
    is_playing_media: bool,
    media_state_known: bool,
    // Whether the WebView's immutable Wry initialization script installed AdBlock.
    // This avoids re-sending the full bootstrap script on every completed load.
    adblock_in_init: bool,
    zoom: f64,
    last_active_epoch: u64,
    webview: Option<WebView>,
}

struct ClosedTab {
    title: String,
    url: String,
    incognito: bool,
}

fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn safe_download_filename(uri: &str) -> String {
    let raw = uri
        .split('?')
        .next()
        .unwrap_or(uri)
        .split('#')
        .next()
        .unwrap_or(uri)
        .rsplit('/')
        .next()
        .unwrap_or("");
    let cleaned: String = raw
        .chars()
        .map(|ch| {
            if ch.is_control() || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                ch
            }
        })
        .collect();
    let cleaned = cleaned.trim_matches(|ch: char| ch == ' ' || ch == '.');
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "download.bin".to_string()
    } else {
        cleaned.to_string()
    }
}

fn url_encode_query(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn normalize_input(raw: &str, search_engine_url: &str, home_url: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return home_url.to_string();
    }
    if trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("litechrome://")
    {
        return trimmed.to_string();
    }
    if !trimmed.contains(' ') && trimmed.contains('.') {
        let candidate = format!("https://{trimmed}");
        if Url::parse(&candidate).is_ok() {
            return candidate;
        }
    }
    let base = if search_engine_url.is_empty() {
        "https://www.google.com/search?q="
    } else {
        search_engine_url
    };
    format!("{base}{}", url_encode_query(trimmed))
}

fn compute_toolbar_height(show_bookmarks: bool, find_open: bool, suggestions_open: bool) -> f64 {
    let mut h = TOOLBAR_BASE_HEIGHT;
    if show_bookmarks {
        h += BOOKMARKS_BAR_HEIGHT;
    }
    if find_open {
        h += FIND_BAR_HEIGHT;
    }
    if suggestions_open {
        h += SUGGESTIONS_HEIGHT;
    }
    h
}

fn content_rect(window: &Window, top_height: f64) -> Rect {
    let size = window.inner_size().to_logical::<f64>(window.scale_factor());
    Rect {
        position: LogicalPosition::new(0.0, top_height).into(),
        size: LogicalSize::new(size.width.max(360.0), (size.height - top_height).max(160.0)).into(),
    }
}

fn toolbar_rect(window: &Window, top_height: f64) -> Rect {
    let size = window.inner_size().to_logical::<f64>(window.scale_factor());
    Rect {
        position: LogicalPosition::new(0.0, 0.0).into(),
        size: LogicalSize::new(size.width.max(360.0), top_height).into(),
    }
}

fn apply_dark_web_script(wv: &WebView, enabled: bool) {
    let script = if enabled {
        r#"(function(){
            let s = document.getElementById('__litechrome_dark');
            if(!s){
                s = document.createElement('style');
                s.id = '__litechrome_dark';
                s.textContent = 'html{filter:invert(0.9) hue-rotate(180deg) !important;background:#111 !important;} img,video,picture,canvas{filter:invert(1) hue-rotate(180deg) !important;}';
                (document.head || document.documentElement).appendChild(s);
            }
        })();"#
    } else {
        r#"(function(){
            const s = document.getElementById('__litechrome_dark');
            if(s) s.remove();
        })();"#
    };
    let _ = wv.evaluate_script(script);
}

fn apply_adblock_script(wv: &WebView, enabled: bool, inject_if_missing: bool) {
    let script = if enabled && inject_if_missing {
        format!(
            "if (window.__litechromeSetAdblockEnabled) {{ window.__litechromeSetAdblockEnabled(true); }} else {{ {} }}",
            adblock::ADBLOCK_INIT_JS
        )
    } else if enabled {
        "if (window.__litechromeSetAdblockEnabled) window.__litechromeSetAdblockEnabled(true);".to_string()
    } else {
        "if (window.__litechromeSetAdblockEnabled) window.__litechromeSetAdblockEnabled(false);".to_string()
    };
    let _ = wv.evaluate_script(&script);
}

fn build_internal_state(
    data: &BrowserData,
    downloads: &[DownloadEntry],
    pw_store: &PasswordStore,
    unlocked_master: &Option<String>,
    status_message: &Option<String>,
) -> InternalPageState {
    let passwords_locked = pw_store.master_hash.is_some() && unlocked_master.is_none();
    let passwords = if passwords_locked {
        Vec::new()
    } else {
        passwords::list_for_profile(
            pw_store,
            &data.active_profile_id,
            unlocked_master.as_deref(),
        )
    };
    InternalPageState {
        theme: data.theme.clone(),
        home_url: data.home_url.clone(),
        search_engine_url: data.search_engine_url.clone(),
        startup_mode: data.startup_mode.clone(),
        show_home_button: data.show_home_button,
        show_bookmarks_bar: data.show_bookmarks_bar,
        dark_web_mode: data.dark_web_mode,
        default_zoom: data.default_zoom,
        auto_sleep_minutes: data.auto_sleep_minutes,
        do_not_track: data.do_not_track,
        adblock_enabled: data.adblock_enabled,
        launcher_disable_gpu: data.launcher_disable_gpu,
        launcher_disable_images: data.launcher_disable_images,
        launcher_renderer_limit: data.launcher_renderer_limit,
        launcher_cache_mb: data.launcher_cache_mb,
        bookmarks: data.bookmarks.clone(),
        history: data.history.iter().rev().take(120).cloned().collect(),
        downloads: downloads.iter().rev().take(50).cloned().collect(),
        extensions: data.extensions.clone(),
        profiles: data.profiles.clone(),
        active_profile_id: data.active_profile_id.clone(),
        passwords,
        passwords_locked,
        has_master_password: pw_store.master_hash.is_some(),
        generated_password: passwords::generate_strong_password(16),
        status_message: status_message.clone(),
    }
}

fn is_allowed_page_ipc(raw: &str, expected_tab_id: usize) -> bool {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(raw) else {
        return false;
    };
    let Some(kind) = value.get("type").and_then(serde_json::Value::as_str) else {
        return false;
    };

    let belongs_to_tab = || {
        value.get("tab_id").and_then(serde_json::Value::as_u64)
            == Some(expected_tab_id as u64)
    };

    match kind {
        // Website không được tự chỉ định URL hoặc yêu cầu mở tab ẩn danh qua IPC.
        "new_tab" => {
            let url_is_empty = value.get("url").map(serde_json::Value::is_null).unwrap_or(true);
            let incognito_is_false = value
                .get("incognito")
                .map(|flag| flag.as_bool() == Some(false))
                .unwrap_or(true);
            url_is_empty && incognito_is_false
        }
        // Chỉ cho phép các lệnh giao diện mức thấp; lệnh quản lý dữ liệu/mật khẩu/
        // tiện ích/hồ sơ chỉ được nhận từ toolbar và trang nội bộ đáng tin cậy.
        "reopen_closed"
        | "close_active_tab"
        | "cycle_tab"
        | "switch_tab_index"
        | "focus_url"
        | "home"
        | "escape_pressed"
        | "toggle_bookmark"
        | "bookmark_all_tabs"
        | "toggle_bookmarks_bar"
        | "toggle_find"
        | "find_next"
        | "zoom"
        | "toggle_fullscreen" => true,
        "open_internal" => matches!(
            value.get("page").and_then(serde_json::Value::as_str),
            Some("settings" | "accounts" | "passwords" | "extensions" | "bookmarks" | "history" | "downloads")
        ),
        "spa_url_changed" | "media_state" => belongs_to_tab(),
        "ad_blocked" => {
            belongs_to_tab()
                && value.get("count").and_then(serde_json::Value::as_u64)
                    .map(|count| count <= 10_000)
                    .unwrap_or(false)
        }
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
fn create_tab_webview(
    window: &Window,
    tab_id: usize,
    url: &str,
    top_height: f64,
    incognito: bool,
    zoom: f64,
    adblock_enabled: bool,
    internal_html: Option<&str>,
    proxy: EventLoopProxy<UserEvent>,
    adblocker: Rc<RefCell<AdBlocker>>,
    profile_ctx: &mut WebContext,
    incognito_ctx: &mut WebContext,
) -> wry::Result<WebView> {
    let nav_proxy = proxy.clone();
    let title_proxy = proxy.clone();
    let load_proxy = proxy.clone();
    let ipc_proxy = proxy.clone();
    let popup_proxy = proxy.clone();
    let dl_start_proxy = proxy.clone();
    let dl_done_proxy = proxy;
    let popup_adblocker = Rc::clone(&adblocker);
    let rect = content_rect(window, top_height);
    let is_internal = internal_html.is_some();

    let builder = if incognito {
        WebViewBuilder::with_web_context(incognito_ctx)
    } else {
        WebViewBuilder::with_web_context(profile_ctx)
    };

    let tab_id_script = format!("window.__litechromeTabId = {tab_id};");
    let init_script = if adblock_enabled && !is_internal {
        format!("{tab_id_script}\n{PAGE_SHORTCUT_BRIDGE_JS}\n{}", adblock::ADBLOCK_INIT_JS)
    } else {
        format!("{tab_id_script}\n{PAGE_SHORTCUT_BRIDGE_JS}")
    };

    let builder = builder
        .with_bounds(rect)
        .with_initialization_script(&init_script);

    let builder = if let Some(html) = internal_html {
        builder.with_html(html)
    } else {
        builder.with_url(url)
    };

    let wv = builder
        .with_ipc_handler(move |req| {
            let body = req.body().to_string();
            if is_internal || is_allowed_page_ipc(&body, tab_id) {
                let _ = ipc_proxy.send_event(UserEvent::ToolbarIpc(body));
            }
        })
        .with_navigation_handler(move |target_url| {
            if target_url.starts_with("litechrome://") {
                return false;
            }
            if !is_internal && !target_url.starts_with("about:") && !target_url.starts_with("data:") {
                if adblocker.borrow_mut().should_block(&target_url) {
                    return false;
                }
                let _ = nav_proxy.send_event(UserEvent::UrlChanged(tab_id, target_url.to_string()));
            }
            true
        })
        .with_new_window_req_handler(move |popup_url| {
            if !popup_adblocker.borrow_mut().should_block(&popup_url) {
                let _ = popup_proxy.send_event(UserEvent::OpenPopupInTab(popup_url));
            }
            false
        })
        .with_on_page_load_handler(move |event, loaded_url| match event {
            PageLoadEvent::Started => {
                let _ = load_proxy.send_event(UserEvent::PageStarted(tab_id));
            }
            PageLoadEvent::Finished => {
                let _ = load_proxy.send_event(UserEvent::PageLoaded(tab_id, loaded_url));
            }
        })
        .with_document_title_changed_handler(move |title| {
            let _ = title_proxy.send_event(UserEvent::TitleChanged(tab_id, title));
        })
        .with_download_started_handler(move |uri, path| {
            let dl_dir = dirs::download_dir().unwrap_or_else(|| PathBuf::from("."));
            let filename = safe_download_filename(&uri);
            *path = dl_dir.join(&filename);
            let _ = dl_start_proxy.send_event(UserEvent::DownloadStarted(uri, path.display().to_string()));
            true
        })
        .with_download_completed_handler(move |uri, _path, success| {
            let _ = dl_done_proxy.send_event(UserEvent::DownloadCompleted(uri, success));
        })
        .build_as_child(window)?;

    if (zoom - 1.0).abs() > 0.01 {
        let _ = wv.zoom(zoom);
    }
    Ok(wv)
}

fn fast_sync_tab(
    toolbar: &WebView,
    active_id: usize,
    url: &str,
    zoom: f64,
    is_bookmarked: bool,
) {
    if let Ok(url_json) = serde_json::to_string(url) {
        let script = format!(
            "window.__fastSwitchTab && window.__fastSwitchTab({active_id}, {url_json}, {zoom}, {is_bookmarked});"
        );
        let _ = toolbar.evaluate_script(&script);
    }
}

#[inline]
fn set_webview_memory_low(webview: &WebView, low: bool) {
    #[cfg(target_os = "windows")]
    {
        let level = if low { MemoryUsageLevel::Low } else { MemoryUsageLevel::Normal };
        // Best-effort on WebView2 Runtime >= 114. Older runtimes safely return
        // an unsupported-interface error, which is intentionally non-fatal.
        let _ = webview.set_memory_usage_level(level);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (webview, low);
}

fn is_known_media_site(url: &str) -> bool {
    let u = url.to_ascii_lowercase();
    u.contains("youtube.com/watch")
        || u.contains("music.youtube.com")
        || u.contains("spotify.com")
        || u.contains("soundcloud.com")
        || u.contains("zingmp3.vn")
        || u.contains("nhaccuatui.com")
}

fn should_protect_background_tab(is_playing: bool, media_state_known: bool, url: &str) -> bool {
    // Pinning affects tab-strip placement, not whether a renderer must stay
    // resident. Real playback and internal pages stay protected. Known media
    // sites stay protected until the initial bridge report arrives.
    is_playing
        || url.starts_with("litechrome://")
        || (!media_state_known && is_known_media_site(url))
}

fn is_protected_media_tab(tab: &TabItem) -> bool {
    should_protect_background_tab(tab.is_playing_media, tab.media_state_known, &tab.url)
}

#[cfg(test)]
mod background_tab_policy_tests {
    use super::should_protect_background_tab;

    #[test]
    fn active_media_is_protected() {
        assert!(should_protect_background_tab(true, true, "https://example.com"));
    }

    #[test]
    fn paused_known_media_site_can_be_discarded_after_initial_report() {
        assert!(!should_protect_background_tab(false, true, "https://www.youtube.com/watch?v=x"));
    }

    #[test]
    fn unknown_media_site_is_temporarily_protected() {
        assert!(should_protect_background_tab(false, false, "https://open.spotify.com/"));
    }

    #[test]
    fn internal_pages_remain_protected() {
        assert!(should_protect_background_tab(false, true, "litechrome://settings"));
    }

    #[test]
    fn non_media_pages_are_discardable() {
        assert!(!should_protect_background_tab(false, true, "https://example.com"));
    }
}

fn hide_active_tab(tabs: &mut HashMap<usize, TabItem>, active_id: usize) {
    if let Some(tab) = tabs.get_mut(&active_id) {
        tab.last_active_epoch = now_epoch();
        if let Some(wv) = &tab.webview {
            let _ = wv.set_visible(false);
            if !is_protected_media_tab(tab) {
                set_webview_memory_low(wv, true);
            }
        }
    }
}

fn show_tab_view(tabs: &HashMap<usize, TabItem>, tab_id: usize) {
    if let Some(tab) = tabs.get(&tab_id) {
        if let Some(wv) = tab.webview.as_ref() {
            set_webview_memory_low(wv, false);
            let _ = wv.set_visible(true);
        }
    }
}

fn auto_sleep_background_tabs(
    tabs: &mut HashMap<usize, TabItem>,
    active_id: usize,
    auto_sleep_minutes: u64,
) -> bool {
    let before = tabs.values().filter(|tab| tab.webview.is_some()).count();
    let now = now_epoch();

    // Keep the active tab and a small MRU set of recently used background tabs
    // at Normal priority. Older tabs move to WebView2 Low, which trades some
    // memory for a faster return path when switching between recent tabs.
    let max_active_webviews = current_active_webview_budget();
    let protected_background_count = tabs
        .iter()
        .filter(|(&id, tab)| id != active_id && tab.webview.is_some() && is_protected_media_tab(tab))
        .count();
    let background_capacity = max_active_webviews
        .saturating_sub(1 + protected_background_count);
    // Reserve one background slot at Low priority when there is room for at
    // least two background views. This keeps a recent tab alive without making
    // every background renderer fully warm.
    let normal_background_slots = if background_capacity >= 2 {
        background_capacity - 1
    } else {
        background_capacity
    };
    let mut background_views: Vec<(usize, u64)> = tabs
        .iter()
        .filter(|(&id, tab)| id != active_id && tab.webview.is_some() && !is_protected_media_tab(tab))
        .map(|(&id, tab)| (id, tab.last_active_epoch))
        .collect();
    background_views.sort_by_key(|(_, epoch)| std::cmp::Reverse(*epoch));
    for (rank, (id, _)) in background_views.iter().enumerate() {
        if let Some(wv) = tabs.get(id).and_then(|tab| tab.webview.as_ref()) {
            set_webview_memory_low(wv, rank >= normal_background_slots);
        }
    }
    if let Some(active) = tabs.get(&active_id).and_then(|tab| tab.webview.as_ref()) {
        set_webview_memory_low(active, false);
    }

    if auto_sleep_minutes > 0 {
        let cutoff = auto_sleep_minutes.saturating_mul(60);
        for (&id, tab) in tabs.iter_mut() {
            if id != active_id
                && !is_protected_media_tab(tab)
                && tab.webview.is_some()
                && now.saturating_sub(tab.last_active_epoch) >= cutoff
            {
                tab.webview = None;
            }
        }
    }

    let mut active_wvs: Vec<(usize, u64)> = tabs
        .iter()
        .filter(|(&id, t)| id != active_id && !is_protected_media_tab(t) && t.webview.is_some())
        .map(|(&id, t)| (id, t.last_active_epoch))
        .collect();
    let total_open = tabs.values().filter(|t| t.webview.is_some()).count();
    if total_open > max_active_webviews {
        active_wvs.sort_by_key(|&(_, epoch)| epoch);
        let to_sleep = (total_open - max_active_webviews).min(active_wvs.len());
        for (id, _) in active_wvs.into_iter().take(to_sleep) {
            if let Some(t) = tabs.get_mut(&id) {
                t.webview = None;
            }
        }
    }

    let after = tabs.values().filter(|tab| tab.webview.is_some()).count();
    after < before
}


fn reorder_tab_before(tab_order: &mut Vec<usize>, from_id: usize, to_id: usize) -> bool {
    if from_id == to_id || !tab_order.iter().any(|id| *id == from_id) || !tab_order.iter().any(|id| *id == to_id) {
        return false;
    }
    let Some(from_pos) = tab_order.iter().position(|id| *id == from_id) else {
        return false;
    };
    let moved = tab_order.remove(from_pos);
    if let Some(insert_at) = tab_order.iter().position(|id| *id == to_id) {
        tab_order.insert(insert_at, moved);
        true
    } else {
        tab_order.push(moved);
        true
    }
}

fn neighboring_tab_after_close(tab_order: &[usize], closed_id: usize) -> Option<usize> {
    if tab_order.len() <= 1 {
        return None;
    }
    let position = tab_order.iter().position(|id| *id == closed_id)?;
    // Match familiar browser behavior: prefer the tab immediately to the left;
    // if the first tab closes, select the new first tab to its right.
    if position > 0 {
        tab_order.get(position - 1).copied()
    } else {
        tab_order.get(1).copied()
    }
}

fn reorder_tab_to_pin_group<F>(tab_order: &mut Vec<usize>, tab_id: usize, is_pinned: F) -> bool
where
    F: Fn(usize) -> bool,
{
    let Some(old_position) = tab_order.iter().position(|id| *id == tab_id) else {
        return false;
    };
    let moved = tab_order.remove(old_position);
    let insert_at = tab_order
        .iter()
        .take_while(|candidate| is_pinned(**candidate))
        .count();
    tab_order.insert(insert_at, moved);
    true
}

#[cfg(test)]
mod tab_order_tests {
    use super::{neighboring_tab_after_close, reorder_tab_before, reorder_tab_to_pin_group};
    use std::collections::HashSet;

    #[test]
    fn moving_forward_inserts_before_target() {
        let mut tabs = vec![1, 2, 3, 4];
        assert!(reorder_tab_before(&mut tabs, 1, 3));
        assert_eq!(tabs, vec![2, 1, 3, 4]);
    }

    #[test]
    fn moving_backward_inserts_before_target() {
        let mut tabs = vec![1, 2, 3, 4];
        assert!(reorder_tab_before(&mut tabs, 4, 2));
        assert_eq!(tabs, vec![1, 4, 2, 3]);
    }

    #[test]
    fn same_or_missing_tab_is_a_noop() {
        let mut tabs = vec![1, 2, 3];
        assert!(!reorder_tab_before(&mut tabs, 2, 2));
        assert!(!reorder_tab_before(&mut tabs, 8, 2));
        assert_eq!(tabs, vec![1, 2, 3]);
    }

    #[test]
    fn pinning_moves_tab_to_the_end_of_pinned_group() {
        let mut tabs = vec![2, 4, 1, 3];
        let pinned = HashSet::from([2usize, 4usize, 3usize]);
        assert!(reorder_tab_to_pin_group(&mut tabs, 3, |id| pinned.contains(&id)));
        assert_eq!(tabs, vec![2, 4, 3, 1]);
    }

    #[test]
    fn unpinning_moves_tab_after_remaining_pinned_tabs() {
        let mut tabs = vec![1, 3, 2, 4];
        let pinned = HashSet::from([3usize]);
        assert!(reorder_tab_to_pin_group(&mut tabs, 1, |id| pinned.contains(&id)));
        assert_eq!(tabs, vec![3, 1, 2, 4]);
    }

    #[test]
    fn closing_active_tab_selects_left_neighbor_or_first_right_neighbor() {
        assert_eq!(neighboring_tab_after_close(&[10, 20, 30], 20), Some(10));
        assert_eq!(neighboring_tab_after_close(&[10, 20, 30], 10), Some(20));
        assert_eq!(neighboring_tab_after_close(&[10], 10), None);
        assert_eq!(neighboring_tab_after_close(&[10, 20], 99), None);
    }
}

fn update_session_urls(data: &mut BrowserData, tab_order: &[usize], tabs: &HashMap<usize, TabItem>) {
    data.last_session_urls = tab_order
        .iter()
        .filter_map(|id| tabs.get(id))
        .filter(|t| !t.incognito && !t.url.starts_with("litechrome://"))
        .map(|t| t.url.clone())
        .collect();
}

pub fn run_browser() -> Result<(), Box<dyn std::error::Error>> {
    let mut data: BrowserData = storage::load_data();

    if std::env::var_os("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").is_none() {
        let cache_bytes = (data.launcher_cache_mb.clamp(20, 250) as u64) * 1024 * 1024;
        std::env::set_var(
            "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
            format!(
                "--enable-quic --enable-async-dns --enable-tcp-fast-open --disk-cache-size={cache_bytes} --disable-background-networking"
            ),
        );
    }

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let window = WindowBuilder::new()
        .with_title("LiteChrome")
        .with_decorations(false)
        .with_inner_size(LogicalSize::new(1280.0, 820.0))
        .build(&event_loop)?;
    let main_win_id = window.id();

    // Cửa sổ menu 3 chấm nổi độc lập (always_on_top), không bao giờ bị trang web che khuất
    let menu_window = WindowBuilder::new()
        .with_title("")
        .with_decorations(false)
        .with_always_on_top(true)
        .with_resizable(false)
        .with_inner_size(LogicalSize::new(MENU_WIDTH, MENU_HEIGHT))
        .build(&event_loop)?;
    menu_window.set_visible(false);
    let menu_win_id = menu_window.id();

    let mut pw_store: PasswordStore = passwords::load_store();
    let mut unlocked_master: Option<String> = None;

    let adblocker = Rc::new(RefCell::new(AdBlocker::new(data.adblock_enabled)));
    let mut incognito_ctx = WebContext::default();
    // Toolbar and menu are trusted app UI: share one isolated context so they
    // can reuse the same WebView2 environment/runtime without sharing cookies
    // with normal browsing profiles.
    let mut ui_context = WebContext::default();
    let mut profile_contexts: HashMap<String, WebContext> = HashMap::new();
    profile_contexts.insert(
        data.active_profile_id.clone(),
        WebContext::new(Some(storage::profile_data_dir(&data.active_profile_id))),
    );

    let mut downloads: Vec<DownloadEntry> = Vec::new();
    let mut closed_stack: Vec<ClosedTab> = Vec::new();
    let mut find_open = false;
    let mut menu_open = false;
    let mut suggestions_open = false;
    let mut last_find_query = String::new();
    let mut status_message: Option<String> = None;

    let mut current_top_h = compute_toolbar_height(data.show_bookmarks_bar, find_open, suggestions_open);

    let toolbar_proxy = proxy.clone();
    let toolbar_webview = WebViewBuilder::with_web_context(&mut ui_context)
        .with_bounds(toolbar_rect(&window, current_top_h))
        .with_html(include_str!("../ui/toolbar.html"))
        .with_ipc_handler(move |req| {
            let _ = toolbar_proxy.send_event(UserEvent::ToolbarIpc(req.body().to_string()));
        })
        .build_as_child(&window)?;

    // The menu window is cheap; its WebView is intentionally created only
    // while the menu is open and dropped when it closes. This removes an idle
    // app-owned renderer from the steady-state process tree.
    let mut menu_webview: Option<WebView> = None;

    let mut next_tab_id: usize = 1;
    let startup_urls = if data.startup_mode == "restore" && !data.last_session_urls.is_empty() {
        data.last_session_urls.clone()
    } else {
        vec![data.home_url.clone()]
    };

    let mut tabs: HashMap<usize, TabItem> = HashMap::new();
    let mut tab_order: Vec<usize> = Vec::new();
    let mut active_id = 1;

    let active_ctx = profile_contexts
        .get_mut(&data.active_profile_id)
        .expect("active profile context");

    for (idx, url) in startup_urls.iter().enumerate() {
        let is_first = idx == 0;
        let wv = if is_first {
            Some(create_tab_webview(
                &window,
                next_tab_id,
                url,
                current_top_h,
                false,
                data.default_zoom,
                data.adblock_enabled,
                None,
                proxy.clone(),
                Rc::clone(&adblocker),
                active_ctx,
                &mut incognito_ctx,
            )?)
        } else {
            None
        };
        tabs.insert(
            next_tab_id,
            TabItem {
                id: next_tab_id,
                title: if is_first {
                    "Google".to_string()
                } else {
                    url.clone()
                },
                url: url.clone(),
                pinned: false,
                incognito: false,
                is_playing_media: false,
                media_state_known: false,
                adblock_in_init: data.adblock_enabled,
                zoom: data.default_zoom,
                last_active_epoch: now_epoch(),
                webview: wv,
            },
        );
        tab_order.push(next_tab_id);
        if is_first {
            active_id = next_tab_id;
        }
        next_tab_id += 1;
    }

    let sync_layout = |window: &Window,
                       toolbar: &WebView,
                       tabs: &HashMap<usize, TabItem>,
                       top_h: f64| {
        let _ = toolbar.set_bounds(toolbar_rect(window, top_h));
        let rect = content_rect(window, top_h);
        for tab in tabs.values() {
            if let Some(wv) = &tab.webview {
                let _ = wv.set_bounds(rect);
            }
        }
    };

    let mut last_toolbar_payload: Option<String> = None;
    let mut sync_toolbar = |tabs: &HashMap<usize, TabItem>,
                        tab_order: &[usize],
                        active_id: usize,
                        data: &BrowserData,
                        find_open: bool,
                        suggestions_open: bool,
                        toolbar: &WebView| {
        let active_url = tabs
            .get(&active_id)
            .map(|t| t.url.as_str())
            .unwrap_or_default();
        let is_bookmarked = data.bookmarks.iter().any(|b| b.url == active_url);
        let dto = ToolbarSyncDto {
            tabs: tab_order
                .iter()
                .filter_map(|id| tabs.get(id))
                .map(|t| TabStateDto {
                    id: t.id,
                    title: t.title.clone(),
                    url: t.url.clone(),
                    sleeping: t.webview.is_none(),
                    pinned: t.pinned,
                    incognito: t.incognito,
                    zoom: t.zoom,
                })
                .collect(),
            active_id,
            is_bookmarked,
            show_bookmarks_bar: data.show_bookmarks_bar,
            show_home_button: data.show_home_button,
            theme: data.theme.clone(),
            find_open,
            suggestions_open,
            bookmarks: data.bookmarks.clone(),
            profiles: data.profiles.clone(),
            active_profile_id: data.active_profile_id.clone(),
        };

        if let Ok(json) = serde_json::to_string(&dto) {
            if last_toolbar_payload.as_deref() == Some(json.as_str()) {
                return;
            }
            last_toolbar_payload = Some(json.clone());
            let script = format!("window.__syncState && window.__syncState({json});");
            let _ = toolbar.evaluate_script(&script);
        }
    };

    let sync_internal_tabs = |tabs: &HashMap<usize, TabItem>,
                              active_id: usize,
                              data: &BrowserData,
                              downloads: &[DownloadEntry],
                              pw_store: &PasswordStore,
                              unlocked_master: &Option<String>,
                              status_message: &Option<String>| {
        // Hidden internal tabs do not need live UI updates. They are refreshed
        // when selected, avoiding redundant serialization and renderer work.
        let Some(tab) = tabs.get(&active_id) else { return; };
        if !tab.url.starts_with("litechrome://") {
            return;
        }
        let Some(wv) = tab.webview.as_ref() else { return; };
        let st = build_internal_state(data, downloads, pw_store, unlocked_master, status_message);
        if let Ok(json) = serde_json::to_string(&st) {
            let script = format!("window.__syncPage && window.__syncPage({json});");
            let _ = wv.evaluate_script(&script);
        }
    };

    // Tao chỉ đánh thức event loop khi có sự kiện. Đặt lịch kiểm tra định kỳ để
    // tính năng tự ngủ tab thực sự hoạt động cả khi người dùng không thao tác.
    let mut next_sleep_check = Instant::now() + Duration::from_secs(20);
    event_loop.run(move |event, _, control_flow| {
        // WebViews created from this shared context depend on its lifetime.
        let _keep_ui_context_alive = &ui_context;
        *control_flow = ControlFlow::WaitUntil(next_sleep_check);

        match event {
            Event::NewEvents(StartCause::ResumeTimeReached { .. }) => {
                if auto_sleep_background_tabs(&mut tabs, active_id, data.auto_sleep_minutes) {
                    sync_toolbar(
                        &tabs,
                        &tab_order,
                        active_id,
                        &data,
                        find_open,
                        suggestions_open,
                        &toolbar_webview,
                    );
                }
                next_sleep_check = Instant::now() + Duration::from_secs(20);
            }
            Event::WindowEvent {
                window_id,
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if window_id == main_win_id {
                    update_session_urls(&mut data, &tab_order, &tabs);
                    storage::save_data(&data);
                    passwords::save_store(&pw_store);
                    *control_flow = ControlFlow::Exit;
                } else if window_id == menu_win_id {
                    menu_open = false;
                    menu_window.set_visible(false);
                    menu_webview = None;
                }
            }
            Event::WindowEvent {
                window_id,
                event: WindowEvent::Focused(false),
                ..
            } => {
                if window_id == menu_win_id && menu_open {
                    menu_open = false;
                    menu_window.set_visible(false);
                    menu_webview = None;
                }
            }
            Event::WindowEvent {
                window_id,
                event: WindowEvent::Resized(_),
                ..
            } => {
                if window_id == main_win_id {
                    sync_layout(&window, &toolbar_webview, &tabs, current_top_h);
                }
            }
            Event::UserEvent(UserEvent::PageStarted(tab_id)) => {
                if let Some(tab) = tabs.get_mut(&tab_id) {
                    tab.is_playing_media = false;
                    tab.media_state_known = false;
                }
                if tab_id == active_id {
                    let _ = toolbar_webview
                        .evaluate_script("window.__setLoading && window.__setLoading(true);");
                }
            }
            Event::UserEvent(UserEvent::PageLoaded(tab_id, loaded_url)) => {
                if tab_id == active_id {
                    let _ = toolbar_webview
                        .evaluate_script("window.__setLoading && window.__setLoading(false);");
                }
                if let Some(tab) = tabs.get(&tab_id) {
                    if let Some(wv) = &tab.webview {
                        if !tab.url.starts_with("litechrome://") {
                            if data.dark_web_mode {
                                apply_dark_web_script(wv, true);
                            }
                            // If the WebView was created while AdBlock was off, its
                            // initialization script cannot be changed after creation.
                            // Inject once per document only for those older WebViews.
                            apply_adblock_script(wv, data.adblock_enabled, !tab.adblock_in_init);
                            extensions::inject_extensions_for_url(wv, &loaded_url, &data.extensions);
                        }
                    }
                }
            }
            Event::UserEvent(UserEvent::OpenPopupInTab(popup_url)) => {
                let profile_ctx = profile_contexts
                    .entry(data.active_profile_id.clone())
                    .or_insert_with(|| {
                        WebContext::new(Some(storage::profile_data_dir(&data.active_profile_id)))
                    });
                hide_active_tab(&mut tabs, active_id);
                if let Ok(wv) = create_tab_webview(
                    &window,
                    next_tab_id,
                    &popup_url,
                    current_top_h,
                    false,
                    data.default_zoom,
                    data.adblock_enabled,
                    None,
                    proxy.clone(),
                    Rc::clone(&adblocker),
                    profile_ctx,
                    &mut incognito_ctx,
                ) {
                    tabs.insert(
                        next_tab_id,
                        TabItem {
                            id: next_tab_id,
                            title: popup_url.clone(),
                            url: popup_url,
                            pinned: false,
                            incognito: false,
                            is_playing_media: false,
                            media_state_known: false,
                adblock_in_init: data.adblock_enabled,
                            zoom: data.default_zoom,
                            last_active_epoch: now_epoch(),
                            webview: Some(wv),
                        },
                    );
                    tab_order.push(next_tab_id);
                    active_id = next_tab_id;
                    next_tab_id += 1;
                    auto_sleep_background_tabs(&mut tabs, active_id, data.auto_sleep_minutes);
                    update_session_urls(&mut data, &tab_order, &tabs);
                    sync_toolbar(&tabs, &tab_order, active_id, &data, find_open, suggestions_open, &toolbar_webview);
                } else {
                    show_tab_view(&tabs, active_id);
                }
            }
            Event::UserEvent(UserEvent::DownloadStarted(url, path)) => {
                let filename = std::path::Path::new(&path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("file")
                    .to_string();
                downloads.push(DownloadEntry {
                    filename,
                    url,
                    path,
                    status: "Đang tải...".to_string(),
                });
                sync_internal_tabs(&tabs, active_id, &data, &downloads, &pw_store, &unlocked_master, &status_message);
            }
            Event::UserEvent(UserEvent::DownloadCompleted(url, success)) => {
                if let Some(item) = downloads.iter_mut().rev().find(|d| d.url == url) {
                    item.status = if success {
                        "Hoàn tất".to_string()
                    } else {
                        "Thất bại".to_string()
                    };
                }
                sync_internal_tabs(&tabs, active_id, &data, &downloads, &pw_store, &unlocked_master, &status_message);
            }
            Event::UserEvent(UserEvent::UrlChanged(tab_id, new_url)) => {
                let mut is_incognito = false;
                if let Some(tab) = tabs.get_mut(&tab_id) {
                    if tab.url.starts_with("litechrome://") {
                        return;
                    }
                    tab.url = new_url.clone();
                    is_incognito = tab.incognito;
                }
                if !is_incognito {
                    let title = tabs
                        .get(&tab_id)
                        .map(|t| t.title.clone())
                        .unwrap_or_else(|| new_url.clone());
                    data.history.push(HistoryEntry {
                        title,
                        url: new_url.clone(),
                        timestamp: now_epoch(),
                    });
                    if data.history.len() > 300 {
                        let excess = data.history.len() - 300;
                        data.history.drain(0..excess);
                    }
                    update_session_urls(&mut data, &tab_order, &tabs);
                }
                if tab_id == active_id {
                    let is_bm = data.bookmarks.iter().any(|b| b.url == new_url);
                    let zoom = tabs.get(&active_id).map(|t| t.zoom).unwrap_or(1.0);
                    fast_sync_tab(&toolbar_webview, active_id, &new_url, zoom, is_bm);
                }
            }
            Event::UserEvent(UserEvent::TitleChanged(tab_id, new_title)) => {
                if !new_title.trim().is_empty() {
                    if let Some(tab) = tabs.get_mut(&tab_id) {
                        if tab.url.starts_with("litechrome://") {
                            return;
                        }
                        tab.title = new_title.clone();
                    }
                    if let Ok(title_json) = serde_json::to_string(&new_title) {
                        let _ = toolbar_webview.evaluate_script(&format!(
                            "window.__fastTabTitle && window.__fastTabTitle({tab_id}, {title_json});"
                        ));
                    }
                }
            }
            Event::UserEvent(UserEvent::ToolbarIpc(raw)) => {
                let Ok(action) = serde_json::from_str::<IpcAction>(&raw) else {
                    return;
                };
                status_message = None;
                let profile_ctx = profile_contexts
                    .entry(data.active_profile_id.clone())
                    .or_insert_with(|| {
                        WebContext::new(Some(storage::profile_data_dir(&data.active_profile_id)))
                    });

                let close_menu = |menu_open: &mut bool, menu_webview: &mut Option<WebView>| {
                    if *menu_open {
                        *menu_open = false;
                        menu_window.set_visible(false);
                        // Drop the menu renderer completely instead of keeping
                        // an always-resident hidden WebView2 renderer.
                        *menu_webview = None;
                    }
                };

                let fast_switch_to = |target_id: usize,
                                      tabs: &mut HashMap<usize, TabItem>,
                                      active_id: &mut usize,
                                      profile_ctx: &mut WebContext,
                                      incognito_ctx: &mut WebContext,
                                      data: &BrowserData,
                                      downloads: &[DownloadEntry],
                                      pw_store: &PasswordStore,
                                      unlocked_master: &Option<String>,
                                      status_message: &Option<String>|
                 -> bool {
                    if target_id == *active_id || !tabs.contains_key(&target_id) {
                        return false;
                    }
                    let now = now_epoch();
                    let previous_id = *active_id;
                    if let Some(prev) = tabs.get_mut(&previous_id) {
                        prev.last_active_epoch = now;
                        if let Some(wv) = &prev.webview {
                            let _ = wv.set_visible(false);
                            if !is_protected_media_tab(prev) {
                                set_webview_memory_low(wv, true);
                            }
                        }
                    }
                    let needs_wake = tabs[&target_id].webview.is_none();
                    if needs_wake {
                        let url = tabs[&target_id].url.clone();
                        let incog = tabs[&target_id].incognito;
                        let zoom = tabs[&target_id].zoom;
                        let internal_html = url.strip_prefix("litechrome://").map(|p| {
                            let st = build_internal_state(data, downloads, pw_store, unlocked_master, status_message);
                            pages::render_internal_page(p, &st)
                        });
                        match create_tab_webview(
                            &window,
                            target_id,
                            &url,
                            current_top_h,
                            incog,
                            zoom,
                            data.adblock_enabled,
                            internal_html.as_deref(),
                            proxy.clone(),
                            Rc::clone(&adblocker),
                            profile_ctx,
                            incognito_ctx,
                        ) {
                            Ok(wv) => {
                                if let Some(tab) = tabs.get_mut(&target_id) {
                                    tab.webview = Some(wv);
                                    tab.last_active_epoch = now;
                                }
                                *active_id = target_id;
                                auto_sleep_background_tabs(tabs, *active_id, data.auto_sleep_minutes);
                                return true;
                            }
                            Err(_) => {
                                // Giữ nguyên trang đang xem nếu WebView của tab đích không tạo được.
                                *active_id = previous_id;
                                if let Some(prev) = tabs.get(&previous_id).and_then(|t| t.webview.as_ref()) {
                                    set_webview_memory_low(prev, false);
                                    let _ = prev.set_visible(true);
                                }
                                return false;
                            }
                        }
                    }
                    *active_id = target_id;
                    if let Some(curr) = tabs.get_mut(active_id) {
                        curr.last_active_epoch = now;
                        if let Some(wv) = &curr.webview {
                            set_webview_memory_low(wv, false);
                            let _ = wv.set_visible(true);
                        }
                        let is_bm = data.bookmarks.iter().any(|b| b.url == curr.url);
                        fast_sync_tab(&toolbar_webview, *active_id, &curr.url, curr.zoom, is_bm);
                    }
                    // Enforce the adaptive live-view budget immediately on an
                    // ordinary tab switch too; otherwise already-warm tabs can
                    // remain resident until the next 20-second timer tick.
                    auto_sleep_background_tabs(tabs, *active_id, data.auto_sleep_minutes);
                    true
                };

                match action {
                    IpcAction::Ready => {}
                    IpcAction::WindowDrag => {
                        let _ = window.drag_window();
                        return;
                    }
                    IpcAction::WindowMinimize => {
                        window.set_minimized(true);
                        return;
                    }
                    IpcAction::WindowMaximize => {
                        window.set_maximized(!window.is_maximized());
                        return;
                    }
                    IpcAction::WindowClose => {
                        update_session_urls(&mut data, &tab_order, &tabs);
                        storage::save_data(&data);
                        passwords::save_store(&pw_store);
                        *control_flow = ControlFlow::Exit;
                        return;
                    }
                    IpcAction::MediaState { tab_id, playing } => {
                        if let Some(tab) = tabs.get_mut(&tab_id) {
                            tab.is_playing_media = playing;
                            tab.media_state_known = true;
                            if playing {
                                if let Some(wv) = tab.webview.as_ref() {
                                    set_webview_memory_low(wv, false);
                                }
                            }
                        }
                        return;
                    }
                    IpcAction::AdBlocked { count } => {
                        if count > 0 {
                            let mut ab = adblocker.borrow_mut();
                            ab.blocked_count = ab.blocked_count.saturating_add(count);
                        }
                        return;
                    }
                    IpcAction::SpaUrlChanged { tab_id, url } => {
                        let mut changed_info: Option<(bool, String, f64)> = None;
                        if let Some(tab) = tabs.get_mut(&tab_id) {
                            if tab.url != url
                                && !tab.url.starts_with("litechrome://")
                                && !url.starts_with("litechrome://")
                            {
                                tab.url = url.clone();
                                changed_info = Some((tab.incognito, tab.title.clone(), tab.zoom));
                            }
                        }
                        if let Some((is_incog, title, zoom)) = changed_info {
                            if !is_incog {
                                data.history.push(HistoryEntry {
                                    title,
                                    url: url.clone(),
                                    timestamp: now_epoch(),
                                });
                                update_session_urls(&mut data, &tab_order, &tabs);
                            }
                            if tab_id == active_id {
                                let is_bm = data.bookmarks.iter().any(|b| b.url == url);
                                fast_sync_tab(&toolbar_webview, active_id, &url, zoom, is_bm);
                            }
                        }
                        return;
                    }
                    IpcAction::FocusUrl => {
                        close_menu(&mut menu_open, &mut menu_webview);
                        let _ = toolbar_webview.evaluate_script(
                            "const u=document.getElementById('urlInput');if(u){u.focus();u.select();}",
                        );
                        return;
                    }
                    IpcAction::ToggleSuggestions { open } => {
                        if suggestions_open != open {
                            suggestions_open = open;
                            if open {
                                close_menu(&mut menu_open, &mut menu_webview);
                            }
                            current_top_h = compute_toolbar_height(data.show_bookmarks_bar, find_open, suggestions_open);
                            sync_layout(&window, &toolbar_webview, &tabs, current_top_h);
                            if !open {
                                let _ = toolbar_webview.evaluate_script(
                                    "const s=document.getElementById('suggestionsWrap');if(s)s.classList.remove('show');",
                                );
                                return;
                            }
                        } else {
                            return;
                        }
                    }
                    IpcAction::ToggleMenu { open } => {
                        menu_open = open.unwrap_or(!menu_open);
                        if menu_open {
                            if suggestions_open {
                                suggestions_open = false;
                                current_top_h = compute_toolbar_height(data.show_bookmarks_bar, find_open, suggestions_open);
                                sync_layout(&window, &toolbar_webview, &tabs, current_top_h);
                            }
                            if menu_webview.is_none() {
                                let menu_proxy = proxy.clone();
                                match WebViewBuilder::with_web_context(&mut ui_context)
                                    .with_html(include_str!("../ui/menu.html"))
                                    .with_ipc_handler(move |req| {
                                        let _ = menu_proxy.send_event(UserEvent::ToolbarIpc(req.body().to_string()));
                                    })
                                    .build(&menu_window)
                                {
                                    Ok(view) => menu_webview = Some(view),
                                    Err(_) => {
                                        menu_open = false;
                                        menu_window.set_visible(false);
                                        return;
                                    }
                                }
                            }
                            let ab = adblocker.borrow();
                            if let (Some(menu_view), Ok(th)) = (menu_webview.as_ref(), serde_json::to_string(&data.theme)) {
                                let _ = menu_view.evaluate_script(&format!(
                                    "window.__syncMenu && window.__syncMenu({th}, {}, {});",
                                    ab.enabled, ab.blocked_count
                                ));
                            }
                            if let Ok(pos) = window.inner_position() {
                                let scale = window.scale_factor();
                                let lpos = pos.to_logical::<f64>(scale);
                                let lsize = window.inner_size().to_logical::<f64>(scale);
                                let mx = lpos.x + lsize.width - MENU_WIDTH - 10.0;
                                let my = lpos.y + TOOLBAR_BASE_HEIGHT + 2.0;
                                menu_window.set_outer_position(LogicalPosition::new(mx, my));
                            }
                            menu_window.set_visible(true);
                            menu_window.set_focus();
                        } else {
                            menu_window.set_visible(false);
                            menu_webview = None;
                        }
                        return;
                    }
                    IpcAction::EscapePressed => {
                        close_menu(&mut menu_open, &mut menu_webview);
                        if find_open || suggestions_open {
                            find_open = false;
                            suggestions_open = false;
                            current_top_h = compute_toolbar_height(data.show_bookmarks_bar, find_open, suggestions_open);
                            sync_layout(&window, &toolbar_webview, &tabs, current_top_h);
                        }
                    }
                    IpcAction::SetInternalPage { page } => {
                        if let Some(tab) = tabs.get_mut(&active_id) {
                            tab.url = format!("litechrome://{page}");
                            tab.title = pages::page_title(&page).to_string();
                        }
                    }
                    IpcAction::OpenInternal { page } => {
                        close_menu(&mut menu_open, &mut menu_webview);
                        suggestions_open = false;
                        current_top_h = compute_toolbar_height(data.show_bookmarks_bar, find_open, suggestions_open);
                        let target_url = format!("litechrome://{page}");
                        let page_title = pages::page_title(&page).to_string();

                        if let Some(&existing_id) = tab_order
                            .iter()
                            .find(|id| tabs.get(id).map(|t| t.url.starts_with("litechrome://")).unwrap_or(false))
                        {
                            if existing_id != active_id {
                                hide_active_tab(&mut tabs, active_id);
                                active_id = existing_id;
                            }
                            if let Some(tab) = tabs.get_mut(&active_id) {
                                tab.url = target_url.clone();
                                tab.title = page_title;
                                tab.last_active_epoch = now_epoch();
                                if tab.webview.is_none() {
                                    let st = build_internal_state(&data, &downloads, &pw_store, &unlocked_master, &status_message);
                                    let html = pages::render_internal_page(&page, &st);
                                    if let Ok(wv) = create_tab_webview(
                                        &window,
                                        active_id,
                                        &target_url,
                                        current_top_h,
                                        false,
                                        data.default_zoom,
                                        false,
                                        Some(&html),
                                        proxy.clone(),
                                        Rc::clone(&adblocker),
                                        profile_ctx,
                                        &mut incognito_ctx,
                                    ) {
                                        tab.webview = Some(wv);
                                    }
                                } else if let Some(wv) = &tab.webview {
                                    set_webview_memory_low(wv, false);
                                    let _ = wv.set_visible(true);
                                    let st = build_internal_state(&data, &downloads, &pw_store, &unlocked_master, &status_message);
                                    if let (Ok(pj), Ok(sj)) = (serde_json::to_string(&page), serde_json::to_string(&st)) {
                                        let _ = wv.evaluate_script(&format!(
                                            "if(typeof pageName!=='undefined'){{pageName={pj};}} window.__syncPage && window.__syncPage({sj});"
                                        ));
                                    }
                                }
                            }
                        } else {
                            hide_active_tab(&mut tabs, active_id);
                            let st = build_internal_state(&data, &downloads, &pw_store, &unlocked_master, &status_message);
                            let html = pages::render_internal_page(&page, &st);
                            if let Ok(wv) = create_tab_webview(
                                &window,
                                next_tab_id,
                                &target_url,
                                current_top_h,
                                false,
                                data.default_zoom,
                                false,
                                Some(&html),
                                proxy.clone(),
                                Rc::clone(&adblocker),
                                profile_ctx,
                                &mut incognito_ctx,
                            ) {
                                tabs.insert(
                                    next_tab_id,
                                    TabItem {
                                        id: next_tab_id,
                                        title: page_title,
                                        url: target_url,
                                        pinned: false,
                                        incognito: false,
                                        is_playing_media: false,
                                        media_state_known: false,
                adblock_in_init: false,
                                        zoom: data.default_zoom,
                                        last_active_epoch: now_epoch(),
                                        webview: Some(wv),
                                    },
                                );
                                tab_order.push(next_tab_id);
                                active_id = next_tab_id;
                                next_tab_id += 1;
                                auto_sleep_background_tabs(&mut tabs, active_id, data.auto_sleep_minutes);
                            } else {
                                show_tab_view(&tabs, active_id);
                            }
                        }
                        sync_layout(&window, &toolbar_webview, &tabs, current_top_h);
                    }
                    IpcAction::SwitchTab { id } => {
                        close_menu(&mut menu_open, &mut menu_webview);
                        if !fast_switch_to(
                            id,
                            &mut tabs,
                            &mut active_id,
                            profile_ctx,
                            &mut incognito_ctx,
                            &data,
                            &downloads,
                            &pw_store,
                            &unlocked_master,
                            &status_message,
                        ) {
                            return;
                        }
                    }
                    IpcAction::SwitchTabIndex { index } => {
                        close_menu(&mut menu_open, &mut menu_webview);
                        let target_id = if index < 0 {
                            tab_order.last().copied()
                        } else {
                            tab_order.get(index as usize).copied()
                        };
                        if let Some(id) = target_id {
                            if !fast_switch_to(
                                id,
                                &mut tabs,
                                &mut active_id,
                                profile_ctx,
                                &mut incognito_ctx,
                                &data,
                                &downloads,
                                &pw_store,
                                &unlocked_master,
                                &status_message,
                            ) {
                                return;
                            }
                        }
                    }
                    IpcAction::CycleTab { dir } => {
                        close_menu(&mut menu_open, &mut menu_webview);
                        if tab_order.len() > 1 {
                            if let Some(pos) = tab_order.iter().position(|&x| x == active_id) {
                                let len = tab_order.len() as isize;
                                let next_pos = ((pos as isize + dir).rem_euclid(len)) as usize;
                                let id = tab_order[next_pos];
                                if !fast_switch_to(
                                    id,
                                    &mut tabs,
                                    &mut active_id,
                                    profile_ctx,
                                    &mut incognito_ctx,
                                    &data,
                                    &downloads,
                                    &pw_store,
                                    &unlocked_master,
                                    &status_message,
                                ) {
                                    return;
                                }
                            }
                        }
                    }
                    IpcAction::NewTab { url, incognito } => {
                        close_menu(&mut menu_open, &mut menu_webview);
                        suggestions_open = false;
                        current_top_h = compute_toolbar_height(data.show_bookmarks_bar, find_open, suggestions_open);
                        hide_active_tab(&mut tabs, active_id);
                        let is_incog = incognito.unwrap_or(false);
                        let target = url
                            .map(|u| normalize_input(&u, &data.search_engine_url, &data.home_url))
                            .unwrap_or_else(|| data.home_url.clone());
                        if let Ok(wv) = create_tab_webview(
                            &window,
                            next_tab_id,
                            &target,
                            current_top_h,
                            is_incog,
                            data.default_zoom,
                            data.adblock_enabled,
                            None,
                            proxy.clone(),
                            Rc::clone(&adblocker),
                            profile_ctx,
                            &mut incognito_ctx,
                        ) {
                            tabs.insert(
                                next_tab_id,
                                TabItem {
                                    id: next_tab_id,
                                    title: if is_incog {
                                        "Ẩn danh".to_string()
                                    } else {
                                        "Tab mới".to_string()
                                    },
                                    url: target,
                                    pinned: false,
                                    incognito: is_incog,
                                    is_playing_media: false,
                                    media_state_known: false,
                adblock_in_init: data.adblock_enabled,
                                    zoom: data.default_zoom,
                                    last_active_epoch: now_epoch(),
                                    webview: Some(wv),
                                },
                            );
                            tab_order.push(next_tab_id);
                            active_id = next_tab_id;
                            next_tab_id += 1;
                            auto_sleep_background_tabs(&mut tabs, active_id, data.auto_sleep_minutes);
                            update_session_urls(&mut data, &tab_order, &tabs);
                            sync_layout(&window, &toolbar_webview, &tabs, current_top_h);
                        } else {
                            show_tab_view(&tabs, active_id);
                        }
                    }
                    IpcAction::CloseOtherActive => {
                        close_menu(&mut menu_open, &mut menu_webview);
                        let keep: Vec<usize> = tab_order
                            .iter()
                            .copied()
                            .filter(|&tid| tid == active_id || tabs.get(&tid).map(|t| t.pinned).unwrap_or(false))
                            .collect();
                        tabs.retain(|tid, _| keep.contains(tid));
                        tab_order = keep;
                        if let Some(curr) = tabs.get(&active_id).and_then(|t| t.webview.as_ref()) {
                            set_webview_memory_low(curr, false);
                            let _ = curr.set_visible(true);
                        }
                        update_session_urls(&mut data, &tab_order, &tabs);
                    }
                    IpcAction::CloseActiveTab => {
                        close_menu(&mut menu_open, &mut menu_webview);
                        let id = active_id;
                        if let Some(next_active_id) = neighboring_tab_after_close(&tab_order, id) {
                            if let Some(removed) = tabs.remove(&id) {
                                closed_stack.push(ClosedTab {
                                    title: removed.title,
                                    url: removed.url,
                                    incognito: removed.incognito,
                                });
                            }
                            tab_order.retain(|x| *x != id);
                            active_id = next_active_id;
                            if tabs[&active_id].webview.is_none() {
                                let url = tabs[&active_id].url.clone();
                                let incog = tabs[&active_id].incognito;
                                let zoom = tabs[&active_id].zoom;
                                let internal_html = url.strip_prefix("litechrome://").map(|p| {
                                    let st = build_internal_state(&data, &downloads, &pw_store, &unlocked_master, &status_message);
                                    pages::render_internal_page(p, &st)
                                });
                                if let Ok(wv) = create_tab_webview(
                                    &window,
                                    active_id,
                                    &url,
                                    current_top_h,
                                    incog,
                                    zoom,
                                    data.adblock_enabled,
                                    internal_html.as_deref(),
                                    proxy.clone(),
                                    Rc::clone(&adblocker),
                                    profile_ctx,
                                    &mut incognito_ctx,
                                ) {
                                    if let Some(tab) = tabs.get_mut(&active_id) {
                                        tab.webview = Some(wv);
                                    }
                                }
                            } else if let Some(curr) = tabs.get(&active_id).and_then(|t| t.webview.as_ref()) {
                                set_webview_memory_low(curr, false);
                                let _ = curr.set_visible(true);
                            }
                            update_session_urls(&mut data, &tab_order, &tabs);
                        }
                    }
                    IpcAction::CloseTab { id } => {
                        close_menu(&mut menu_open, &mut menu_webview);
                        if tab_order.len() <= 1 {
                            return;
                        }
                        let next_active_id = if active_id == id {
                            neighboring_tab_after_close(&tab_order, id)
                        } else {
                            None
                        };
                        if let Some(removed) = tabs.remove(&id) {
                            closed_stack.push(ClosedTab {
                                title: removed.title,
                                url: removed.url,
                                incognito: removed.incognito,
                            });
                        }
                        tab_order.retain(|x| *x != id);
                        if let Some(next_active_id) = next_active_id {
                            active_id = next_active_id;
                            if tabs[&active_id].webview.is_none() {
                                let url = tabs[&active_id].url.clone();
                                let incog = tabs[&active_id].incognito;
                                let zoom = tabs[&active_id].zoom;
                                let internal_html = url.strip_prefix("litechrome://").map(|p| {
                                    let st = build_internal_state(&data, &downloads, &pw_store, &unlocked_master, &status_message);
                                    pages::render_internal_page(p, &st)
                                });
                                if let Ok(wv) = create_tab_webview(
                                    &window,
                                    active_id,
                                    &url,
                                    current_top_h,
                                    incog,
                                    zoom,
                                    data.adblock_enabled,
                                    internal_html.as_deref(),
                                    proxy.clone(),
                                    Rc::clone(&adblocker),
                                    profile_ctx,
                                    &mut incognito_ctx,
                                ) {
                                    if let Some(tab) = tabs.get_mut(&active_id) {
                                        tab.webview = Some(wv);
                                    }
                                }
                            } else if let Some(curr) =
                                tabs.get(&active_id).and_then(|t| t.webview.as_ref())
                            {
                                set_webview_memory_low(curr, false);
                                let _ = curr.set_visible(true);
                            }
                        }
                        auto_sleep_background_tabs(&mut tabs, active_id, data.auto_sleep_minutes);
                        update_session_urls(&mut data, &tab_order, &tabs);
                    }
                    IpcAction::ReopenClosed => {
                        close_menu(&mut menu_open, &mut menu_webview);
                        if let Some(last) = closed_stack.pop() {
                            hide_active_tab(&mut tabs, active_id);
                            if let Ok(wv) = create_tab_webview(
                                &window,
                                next_tab_id,
                                &last.url,
                                current_top_h,
                                last.incognito,
                                data.default_zoom,
                                data.adblock_enabled,
                                None,
                                proxy.clone(),
                                Rc::clone(&adblocker),
                                profile_ctx,
                                &mut incognito_ctx,
                            ) {
                                tabs.insert(
                                    next_tab_id,
                                    TabItem {
                                        id: next_tab_id,
                                        title: last.title,
                                        url: last.url,
                                        pinned: false,
                                        incognito: last.incognito,
                                        is_playing_media: false,
                                        media_state_known: false,
                adblock_in_init: data.adblock_enabled,
                                        zoom: data.default_zoom,
                                        last_active_epoch: now_epoch(),
                                        webview: Some(wv),
                                    },
                                );
                                tab_order.push(next_tab_id);
                                active_id = next_tab_id;
                                next_tab_id += 1;
                                auto_sleep_background_tabs(&mut tabs, active_id, data.auto_sleep_minutes);
                                update_session_urls(&mut data, &tab_order, &tabs);
                            } else {
                                closed_stack.push(last);
                                show_tab_view(&tabs, active_id);
                            }
                        }
                    }
                    IpcAction::TogglePin { id } => {
                        if let Some(tab) = tabs.get_mut(&id) {
                            tab.pinned = !tab.pinned;
                        }
                        // Chrome-style pinned tabs stay grouped at the left of
                        // the strip; unpinning places the tab after that group.
                        let _ = reorder_tab_to_pin_group(&mut tab_order, id, |candidate| {
                            tabs.get(&candidate).map(|tab| tab.pinned).unwrap_or(false)
                        });
                    }
                    IpcAction::ReorderTabs { from_id, to_id } => {
                        if from_id != to_id {
                            let same_pin_group = match (tabs.get(&from_id), tabs.get(&to_id)) {
                                (Some(from), Some(to)) => from.pinned == to.pinned,
                                _ => false,
                            };
                            if same_pin_group {
                                let _ = reorder_tab_before(&mut tab_order, from_id, to_id);
                            }
                        }
                    }
                    IpcAction::DuplicateTab => {
                        close_menu(&mut menu_open, &mut menu_webview);
                        if let Some(curr) = tabs.get_mut(&active_id) {
                            curr.last_active_epoch = now_epoch();
                            let dup_url = curr.url.clone();
                            let dup_title = curr.title.clone();
                            let dup_incog = curr.incognito;
                            let dup_zoom = curr.zoom;
                            if let Some(wv_prev) = curr.webview.as_ref() {
                                let _ = wv_prev.set_visible(false);
                                if !is_protected_media_tab(curr) {
                                    set_webview_memory_low(wv_prev, true);
                                }
                            }
                            let internal_html = dup_url.strip_prefix("litechrome://").map(|p| {
                                let st = build_internal_state(&data, &downloads, &pw_store, &unlocked_master, &status_message);
                                pages::render_internal_page(p, &st)
                            });
                            if let Ok(wv) = create_tab_webview(
                                &window,
                                next_tab_id,
                                &dup_url,
                                current_top_h,
                                dup_incog,
                                dup_zoom,
                                data.adblock_enabled,
                                internal_html.as_deref(),
                                proxy.clone(),
                                Rc::clone(&adblocker),
                                profile_ctx,
                                &mut incognito_ctx,
                            ) {
                                tabs.insert(
                                    next_tab_id,
                                    TabItem {
                                        id: next_tab_id,
                                        title: dup_title,
                                        url: dup_url,
                                        pinned: false,
                                        incognito: dup_incog,
                                        is_playing_media: false,
                                        media_state_known: false,
                adblock_in_init: data.adblock_enabled,
                                        zoom: dup_zoom,
                                        last_active_epoch: now_epoch(),
                                        webview: Some(wv),
                                    },
                                );
                                tab_order.push(next_tab_id);
                                active_id = next_tab_id;
                                next_tab_id += 1;
                                auto_sleep_background_tabs(&mut tabs, active_id, data.auto_sleep_minutes);
                                update_session_urls(&mut data, &tab_order, &tabs);
                            } else {
                                show_tab_view(&tabs, active_id);
                            }
                        }
                    }
                    IpcAction::Navigate { input } => {
                        close_menu(&mut menu_open, &mut menu_webview);
                        suggestions_open = false;
                        current_top_h = compute_toolbar_height(data.show_bookmarks_bar, find_open, suggestions_open);
                        sync_layout(&window, &toolbar_webview, &tabs, current_top_h);
                        let target = normalize_input(&input, &data.search_engine_url, &data.home_url);
                        if let Some(tab) = tabs.get_mut(&active_id) {
                            if tab.url.starts_with("litechrome://") {
                                if let Ok(wv) = create_tab_webview(
                                    &window,
                                    active_id,
                                    &target,
                                    current_top_h,
                                    tab.incognito,
                                    tab.zoom,
                                    data.adblock_enabled,
                                    None,
                                    proxy.clone(),
                                    Rc::clone(&adblocker),
                                    profile_ctx,
                                    &mut incognito_ctx,
                                ) {
                                    tab.url = target;
                                    tab.webview = Some(wv);
                                }
                            } else {
                                tab.url = target.clone();
                                if let Some(wv) = &tab.webview {
                                    let _ = wv.load_url(&target);
                                }
                            }
                        }
                        update_session_urls(&mut data, &tab_order, &tabs);
                    }
                    IpcAction::Home => {
                        close_menu(&mut menu_open, &mut menu_webview);
                        let target = data.home_url.clone();
                        if let Some(tab) = tabs.get_mut(&active_id) {
                            if tab.url.starts_with("litechrome://") {
                                if let Ok(wv) = create_tab_webview(
                                    &window,
                                    active_id,
                                    &target,
                                    current_top_h,
                                    tab.incognito,
                                    tab.zoom,
                                    data.adblock_enabled,
                                    None,
                                    proxy.clone(),
                                    Rc::clone(&adblocker),
                                    profile_ctx,
                                    &mut incognito_ctx,
                                ) {
                                    tab.url = target;
                                    tab.webview = Some(wv);
                                }
                            } else {
                                tab.url = target.clone();
                                if let Some(wv) = &tab.webview {
                                    let _ = wv.load_url(&target);
                                }
                            }
                        }
                    }
                    IpcAction::Back => {
                        if let Some(wv) = tabs.get(&active_id).and_then(|t| t.webview.as_ref()) {
                            let _ = wv.evaluate_script("history.back();");
                        }
                    }
                    IpcAction::Forward => {
                        if let Some(wv) = tabs.get(&active_id).and_then(|t| t.webview.as_ref()) {
                            let _ = wv.evaluate_script("history.forward();");
                        }
                    }
                    IpcAction::Reload => {
                        if let Some(wv) = tabs.get(&active_id).and_then(|t| t.webview.as_ref()) {
                            let _ = wv.evaluate_script("location.reload();");
                        }
                    }
                    IpcAction::HardReload => {
                        // Wry's public WebView API does not expose a reliable
                        // WebView2 cache-bypass reload. Do not pretend the legacy
                        // reload(true) flag bypasses HTTP cache; use a normal reload.
                        if let Some(wv) = tabs.get(&active_id).and_then(|t| t.webview.as_ref()) {
                            let _ = wv.evaluate_script("location.reload();");
                        }
                    }
                    IpcAction::StopLoading => {
                        if let Some(wv) = tabs.get(&active_id).and_then(|t| t.webview.as_ref()) {
                            let _ = wv.evaluate_script("window.stop();");
                        }
                    }
                    IpcAction::PrintPage => {
                        close_menu(&mut menu_open, &mut menu_webview);
                        if let Some(wv) = tabs.get(&active_id).and_then(|t| t.webview.as_ref()) {
                            let _ = wv.evaluate_script("window.print();");
                        }
                    }
                    IpcAction::SavePage => {
                        close_menu(&mut menu_open, &mut menu_webview);
                        if let Some(wv) = tabs.get(&active_id).and_then(|t| t.webview.as_ref()) {
                            let _ = wv.evaluate_script(
                                "(function(){const a=document.createElement('a');a.href='data:text/html;charset=utf-8,'+encodeURIComponent(document.documentElement.outerHTML);a.download=(document.title||'page')+'.html';a.click();})();",
                            );
                        }
                    }
                    IpcAction::ViewSource => {
                        close_menu(&mut menu_open, &mut menu_webview);
                        if let Some(wv) = tabs.get(&active_id).and_then(|t| t.webview.as_ref()) {
                            let _ = wv.evaluate_script(
                                "window.open('data:text/plain;charset=utf-8,' + encodeURIComponent(document.documentElement.outerHTML));",
                            );
                        }
                    }
                    IpcAction::ToggleFullscreen => {
                        close_menu(&mut menu_open, &mut menu_webview);
                        if window.fullscreen().is_some() {
                            window.set_fullscreen(None);
                        } else {
                            window.set_fullscreen(Some(Fullscreen::Borderless(None)));
                        }
                    }
                    IpcAction::Zoom { delta, reset } => {
                        if let Some(tab) = tabs.get_mut(&active_id) {
                            if reset.unwrap_or(false) {
                                tab.zoom = data.default_zoom;
                            } else {
                                tab.zoom = (tab.zoom + delta).clamp(0.5, 2.5);
                            }
                            if let Some(wv) = &tab.webview {
                                let _ = wv.zoom(tab.zoom);
                            }
                        }
                    }
                    IpcAction::Find { query, backwards } => {
                        last_find_query = query.clone();
                        if let Some(wv) = tabs.get(&active_id).and_then(|t| t.webview.as_ref()) {
                            if let Ok(escaped) = serde_json::to_string(&query) {
                                let back = backwards.unwrap_or(false);
                                let _ = wv.evaluate_script(&format!(
                                    "window.find({escaped}, false, {back}, true);"
                                ));
                            }
                        }
                    }
                    IpcAction::FindNext { backwards } => {
                        if !last_find_query.is_empty() {
                            if let Some(wv) = tabs.get(&active_id).and_then(|t| t.webview.as_ref()) {
                                if let Ok(escaped) = serde_json::to_string(&last_find_query) {
                                    let _ = wv.evaluate_script(&format!(
                                        "window.find({escaped}, false, {backwards}, true);"
                                    ));
                                }
                            }
                        }
                    }
                    IpcAction::ToggleFind { open } => {
                        close_menu(&mut menu_open, &mut menu_webview);
                        suggestions_open = false;
                        find_open = open;
                        current_top_h = compute_toolbar_height(data.show_bookmarks_bar, find_open, suggestions_open);
                        sync_layout(&window, &toolbar_webview, &tabs, current_top_h);
                    }
                    IpcAction::ToggleBookmark => {
                        if let Some(tab) = tabs.get(&active_id) {
                            if !tab.url.starts_with("litechrome://") {
                                if let Some(pos) = data.bookmarks.iter().position(|b| b.url == tab.url) {
                                    data.bookmarks.remove(pos);
                                } else {
                                    data.bookmarks.push(Bookmark {
                                        title: tab.title.clone(),
                                        url: tab.url.clone(),
                                    });
                                }
                                storage::save_data(&data);
                            }
                        }
                    }
                    IpcAction::BookmarkAllTabs => {
                        close_menu(&mut menu_open, &mut menu_webview);
                        let mut added = 0;
                        for id in &tab_order {
                            if let Some(tab) = tabs.get(id) {
                                if !tab.url.starts_with("litechrome://")
                                    && !data.bookmarks.iter().any(|b| b.url == tab.url)
                                {
                                    data.bookmarks.push(Bookmark {
                                        title: tab.title.clone(),
                                        url: tab.url.clone(),
                                    });
                                    added += 1;
                                }
                            }
                        }
                        storage::save_data(&data);
                        status_message = Some(format!("Đã lưu {added} tab đang mở vào dấu trang."));
                    }
                    IpcAction::RemoveBookmark { url } => {
                        data.bookmarks.retain(|b| b.url != url);
                        storage::save_data(&data);
                    }
                    IpcAction::ToggleBookmarksBar => {
                        close_menu(&mut menu_open, &mut menu_webview);
                        data.show_bookmarks_bar = !data.show_bookmarks_bar;
                        storage::save_data(&data);
                        current_top_h = compute_toolbar_height(data.show_bookmarks_bar, find_open, suggestions_open);
                        sync_layout(&window, &toolbar_webview, &tabs, current_top_h);
                    }
                    IpcAction::ClearHistory => {
                        data.history.clear();
                        storage::save_data(&data);
                        status_message = Some("Đã xóa toàn bộ lịch sử duyệt web.".to_string());
                    }
                    IpcAction::ClearAllData {
                        clear_history,
                        clear_passwords,
                    } => {
                        if clear_history {
                            data.history.clear();
                        }
                        if clear_passwords {
                            pw_store.entries.clear();
                            passwords::save_store(&pw_store);
                        }
                        storage::save_data(&data);
                        status_message = Some("Đã xóa dữ liệu duyệt web đã chọn.".to_string());
                    }
                    IpcAction::ExportBackup => {
                        match storage::export_backup_to_downloads(&data) {
                            Ok(path) => status_message = Some(format!("Đã xuất sao lưu tới: {path}")),
                            Err(err) => status_message = Some(err),
                        }
                    }
                    IpcAction::ResetSettings => {
                        let keep_profiles = data.profiles.clone();
                        let keep_bookmarks = data.bookmarks.clone();
                        let keep_profile_id = data.active_profile_id.clone();
                        data = BrowserData::default();
                        data.profiles = keep_profiles;
                        data.bookmarks = keep_bookmarks;
                        if data.profiles.iter().any(|p| p.id == keep_profile_id) {
                            data.active_profile_id = keep_profile_id;
                        }
                        adblocker.borrow_mut().enabled = data.adblock_enabled;
                        for tab in tabs.values() {
                            if !tab.url.starts_with("litechrome://") {
                                if let Some(wv) = &tab.webview {
                                    apply_dark_web_script(wv, data.dark_web_mode);
                                    apply_adblock_script(wv, data.adblock_enabled, true);
                                }
                            }
                        }
                        current_top_h = compute_toolbar_height(data.show_bookmarks_bar, find_open, suggestions_open);
                        sync_layout(&window, &toolbar_webview, &tabs, current_top_h);
                        storage::save_data(&data);
                        status_message = Some("Đã khôi phục cài đặt mặc định.".to_string());
                    }
                    IpcAction::ToggleAdblock => {
                        close_menu(&mut menu_open, &mut menu_webview);
                        let enabled = {
                            let mut ab = adblocker.borrow_mut();
                            ab.enabled = !ab.enabled;
                            ab.enabled
                        };
                        data.adblock_enabled = enabled;
                        for tab in tabs.values() {
                            if !tab.url.starts_with("litechrome://") {
                                if let Some(wv) = &tab.webview {
                                    apply_adblock_script(wv, enabled, true);
                                }
                            }
                        }
                        storage::save_data(&data);
                    }
                    IpcAction::ToggleDarkWeb => {
                        data.dark_web_mode = !data.dark_web_mode;
                        storage::save_data(&data);
                        for tab in tabs.values() {
                            if !tab.url.starts_with("litechrome://") {
                                if let Some(wv) = &tab.webview {
                                    apply_dark_web_script(wv, data.dark_web_mode);
                                }
                            }
                        }
                    }
                    IpcAction::OpenDevtools => {
                        close_menu(&mut menu_open, &mut menu_webview);
                        if let Some(wv) = tabs.get(&active_id).and_then(|t| t.webview.as_ref()) {
                            wv.open_devtools();
                        }
                    }
                    IpcAction::SleepInactive => {
                        close_menu(&mut menu_open, &mut menu_webview);
                        for (&id, tab) in tabs.iter_mut() {
                            if id != active_id && !is_protected_media_tab(tab) {
                                tab.webview = None;
                            }
                        }
                    }
                    IpcAction::LaunchChrome => {
                        close_menu(&mut menu_open, &mut menu_webview);
                        let active_url = tabs.get(&active_id).map(|t| t.url.as_str());
                        let ext_paths: Vec<String> = data
                            .extensions
                            .iter()
                            .filter(|e| e.enabled)
                            .map(|e| e.path.clone())
                            .collect();
                        if let Err(err) = launcher::launch_optimized_chrome_with_options(
                            active_url,
                            &ext_paths,
                            data.launcher_disable_gpu,
                            data.launcher_disable_images,
                            data.launcher_renderer_limit,
                            data.launcher_cache_mb,
                        ) {
                            status_message = Some(err);
                        }
                    }
                    IpcAction::SaveSettings {
                        home_url,
                        search_engine_url,
                        startup_mode,
                        theme,
                        show_home_button,
                        show_bookmarks_bar,
                        dark_web_mode,
                        default_zoom,
                        auto_sleep_minutes,
                        do_not_track,
                        adblock_enabled,
                        launcher_disable_gpu,
                        launcher_disable_images,
                        launcher_renderer_limit,
                        launcher_cache_mb,
                    } => {
                        if !home_url.trim().is_empty() {
                            data.home_url = home_url.trim().to_string();
                        }
                        if !search_engine_url.trim().is_empty() {
                            data.search_engine_url = search_engine_url.trim().to_string();
                        }
                        data.startup_mode = startup_mode;
                        data.theme = theme;
                        data.show_home_button = show_home_button;
                        data.show_bookmarks_bar = show_bookmarks_bar;
                        data.dark_web_mode = dark_web_mode;
                        data.default_zoom = default_zoom.clamp(0.5, 2.5);
                        data.auto_sleep_minutes = auto_sleep_minutes.min(120);
                        data.do_not_track = do_not_track;
                        data.adblock_enabled = adblock_enabled;
                        adblocker.borrow_mut().enabled = adblock_enabled;
                        data.launcher_disable_gpu = launcher_disable_gpu;
                        data.launcher_disable_images = launcher_disable_images;
                        data.launcher_renderer_limit = launcher_renderer_limit.clamp(1, 8);
                        data.launcher_cache_mb = launcher_cache_mb.clamp(10, 500);
                        storage::save_data(&data);
                        for tab in tabs.values() {
                            if !tab.url.starts_with("litechrome://") {
                                if let Some(wv) = &tab.webview {
                                    apply_dark_web_script(wv, data.dark_web_mode);
                                    apply_adblock_script(wv, data.adblock_enabled, true);
                                }
                            }
                        }
                        current_top_h = compute_toolbar_height(data.show_bookmarks_bar, find_open, suggestions_open);
                        sync_layout(&window, &toolbar_webview, &tabs, current_top_h);
                        status_message = Some("Đã lưu cài đặt.".to_string());
                    }
                    IpcAction::ToggleExtension { id } => {
                        if let Some(ext) = data.extensions.iter_mut().find(|e| e.id == id) {
                            ext.enabled = !ext.enabled;
                        }
                        storage::save_data(&data);
                    }
                    IpcAction::InstallExtension { path } => {
                        let dir = PathBuf::from(path.trim());
                        match extensions::load_extension_from_dir(&dir) {
                            Ok(ext) => {
                                data.extensions.retain(|e| e.id != ext.id);
                                status_message = Some(format!("Đã cài tiện ích: {}", ext.name));
                                data.extensions.push(ext);
                                storage::save_data(&data);
                            }
                            Err(err) => status_message = Some(err),
                        }
                    }
                    IpcAction::RemoveExtension { id } => {
                        data.extensions.retain(|e| e.id != id);
                        storage::save_data(&data);
                    }
                    IpcAction::CreateProfile { name, email } => {
                        let trimmed = name.trim();
                        if !trimmed.is_empty() {
                            let id = format!("profile_{}", now_epoch());
                            data.profiles.push(UserProfile {
                                id: id.clone(),
                                display_name: trimmed.to_string(),
                                google_email: email.filter(|e| !e.trim().is_empty()),
                            });
                            data.active_profile_id = id;
                            storage::save_data(&data);
                            status_message = Some(format!("Đã chuyển sang tài khoản: {trimmed}"));
                        }
                    }
                    IpcAction::UpdateProfile { id, name, email } => {
                        if let Some(p) = data.profiles.iter_mut().find(|p| p.id == id) {
                            if !name.trim().is_empty() {
                                p.display_name = name.trim().to_string();
                            }
                            p.google_email = email.filter(|e| !e.trim().is_empty());
                            storage::save_data(&data);
                            status_message = Some("Đã cập nhật thông tin tài khoản.".to_string());
                        }
                    }
                    IpcAction::DeleteProfile { id } => {
                        if data.profiles.len() > 1 {
                            data.profiles.retain(|p| p.id != id);
                            if data.active_profile_id == id {
                                data.active_profile_id = data.profiles[0].id.clone();
                            }
                            storage::save_data(&data);
                            status_message = Some("Đã xóa hồ sơ tài khoản.".to_string());
                        }
                    }
                    IpcAction::SwitchProfile { id } => {
                        if data.profiles.iter().any(|p| p.id == id) {
                            data.active_profile_id = id;
                            storage::save_data(&data);
                            status_message = Some("Đã chuyển tài khoản.".to_string());
                        }
                    }
                    IpcAction::GoogleSignin => {
                        close_menu(&mut menu_open, &mut menu_webview);
                        let url = "https://accounts.google.com".to_string();
                        hide_active_tab(&mut tabs, active_id);
                        if let Ok(wv) = create_tab_webview(
                            &window,
                            next_tab_id,
                            &url,
                            current_top_h,
                            false,
                            data.default_zoom,
                            data.adblock_enabled,
                            None,
                            proxy.clone(),
                            Rc::clone(&adblocker),
                            profile_ctx,
                            &mut incognito_ctx,
                        ) {
                            tabs.insert(
                                next_tab_id,
                                TabItem {
                                    id: next_tab_id,
                                    title: "Đăng nhập Google".to_string(),
                                    url,
                                    pinned: false,
                                    incognito: false,
                                    is_playing_media: false,
                                    media_state_known: false,
                adblock_in_init: data.adblock_enabled,
                                    zoom: data.default_zoom,
                                    last_active_epoch: now_epoch(),
                                    webview: Some(wv),
                                },
                            );
                            tab_order.push(next_tab_id);
                            active_id = next_tab_id;
                            next_tab_id += 1;
                            auto_sleep_background_tabs(&mut tabs, active_id, data.auto_sleep_minutes);
                        } else {
                            show_tab_view(&tabs, active_id);
                        }
                    }
                    IpcAction::ImportChromeBookmarks => {
                        match storage::import_chrome_bookmarks(&mut data.bookmarks) {
                            Ok(count) => {
                                storage::save_data(&data);
                                status_message =
                                    Some(format!("Đã nhập {count} dấu trang từ Google Chrome."));
                            }
                            Err(err) => status_message = Some(err),
                        }
                    }
                    IpcAction::AddPassword {
                        site,
                        username,
                        password,
                    } => {
                        if !site.trim().is_empty() && !username.trim().is_empty() {
                            passwords::add_password(
                                &mut pw_store,
                                &data.active_profile_id,
                                &site,
                                &username,
                                &password,
                                unlocked_master.as_deref(),
                            );
                            status_message = Some("Đã lưu mật khẩu.".to_string());
                        }
                    }
                    IpcAction::DeletePassword { id } => {
                        passwords::delete_password(&mut pw_store, &id);
                    }
                    IpcAction::SetMasterPassword { master } => {
                        let m = master.trim();
                        if !m.is_empty() {
                            pw_store.master_hash = Some(passwords::hash_master(m));
                            unlocked_master = Some(m.to_string());
                            passwords::save_store(&pw_store);
                            status_message = Some("Đã thiết lập Master Password.".to_string());
                        }
                    }
                    IpcAction::UnlockPasswords { master } => {
                        let h = passwords::hash_master(master.trim());
                        if pw_store.master_hash.as_deref() == Some(h.as_str()) {
                            unlocked_master = Some(master.trim().to_string());
                            status_message = Some("Đã mở khóa trình quản lý mật khẩu.".to_string());
                        } else {
                            status_message = Some("Mật khẩu chính không đúng.".to_string());
                        }
                    }
                    IpcAction::ImportPasswordsCsv { path } => {
                        match passwords::import_chrome_csv(
                            &mut pw_store,
                            &data.active_profile_id,
                            &path,
                            unlocked_master.as_deref(),
                        ) {
                            Ok(n) => status_message = Some(format!("Đã nhập {n} mật khẩu từ CSV Chrome.")),
                            Err(err) => status_message = Some(err),
                        }
                    }
                }
                sync_toolbar(&tabs, &tab_order, active_id, &data, find_open, suggestions_open, &toolbar_webview);
                sync_internal_tabs(&tabs, active_id, &data, &downloads, &pw_store, &unlocked_master, &status_message);
            }
            _ => {}
        }
    });
}
