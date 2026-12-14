use crate::extensions::{self, InstalledExtension};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bookmark {
    pub title: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub title: String,
    pub url: String,
    pub timestamp: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadEntry {
    pub filename: String,
    pub url: String,
    pub path: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserProfile {
    pub id: String,
    pub display_name: String,
    pub google_email: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserData {
    pub home_url: String,
    pub search_engine_url: String,
    #[serde(default = "default_startup_mode")]
    pub startup_mode: String, // "restore" | "home"
    #[serde(default)]
    pub last_session_urls: Vec<String>,
    pub adblock_enabled: bool,
    pub show_bookmarks_bar: bool,
    #[serde(default = "default_true")]
    pub show_home_button: bool,
    pub dark_web_mode: bool,
    #[serde(default = "default_theme")]
    pub theme: String, // "dark" | "midnight" | "light"
    #[serde(default = "default_zoom")]
    pub default_zoom: f64,
    #[serde(default = "default_sleep_minutes")]
    pub auto_sleep_minutes: u64, // 0 = tắt
    #[serde(default = "default_true")]
    pub do_not_track: bool,
    #[serde(default)]
    pub launcher_disable_gpu: bool,
    #[serde(default)]
    pub launcher_disable_images: bool,
    #[serde(default = "default_renderer_limit")]
    pub launcher_renderer_limit: u8,
    #[serde(default = "default_cache_mb")]
    pub launcher_cache_mb: u32,
    pub active_profile_id: String,
    pub profiles: Vec<UserProfile>,
    pub extensions: Vec<InstalledExtension>,
    pub bookmarks: Vec<Bookmark>,
    pub history: Vec<HistoryEntry>,
}

fn default_startup_mode() -> String {
    "restore".to_string()
}
fn default_true() -> bool {
    true
}
fn default_theme() -> String {
    "dark".to_string()
}
fn default_zoom() -> f64 {
    1.0
}
fn default_sleep_minutes() -> u64 {
    10
}
fn default_renderer_limit() -> u8 {
    2
}
fn default_cache_mb() -> u32 {
    50
}

impl Default for BrowserData {
    fn default() -> Self {
        Self {
            home_url: "https://www.google.com".to_string(),
            search_engine_url: "https://www.google.com/search?q=".to_string(),
            startup_mode: "restore".to_string(),
            last_session_urls: Vec::new(),
            adblock_enabled: true,
            show_bookmarks_bar: true,
            show_home_button: true,
            dark_web_mode: false,
            theme: "dark".to_string(),
            default_zoom: 1.0,
            auto_sleep_minutes: 10,
            do_not_track: true,
            launcher_disable_gpu: false,
            launcher_disable_images: false,
            launcher_renderer_limit: 2,
            launcher_cache_mb: 50,
            active_profile_id: "default".to_string(),
            profiles: vec![UserProfile {
                id: "default".to_string(),
                display_name: "Tài khoản chính".to_string(),
                google_email: None,
            }],
            extensions: extensions::ensure_builtin_extensions(),
            bookmarks: vec![
                Bookmark {
                    title: "Google".to_string(),
                    url: "https://www.google.com".to_string(),
                },
                Bookmark {
                    title: "YouTube".to_string(),
                    url: "https://www.youtube.com".to_string(),
                },
                Bookmark {
                    title: "Gmail".to_string(),
                    url: "https://mail.google.com".to_string(),
                },
                Bookmark {
                    title: "Google Dịch".to_string(),
                    url: "https://translate.google.com".to_string(),
                },
            ],
            history: Vec::new(),
        }
    }
}

pub fn data_file_path() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("litechrome").join("data.json")
}

pub fn profile_data_dir(profile_id: &str) -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("litechrome").join("profiles").join(profile_id);
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn load_data() -> BrowserData {
    let path = data_file_path();
    if let Ok(content) = fs::read_to_string(&path) {
        if let Ok(mut data) = serde_json::from_str::<BrowserData>(&content) {
            if data.search_engine_url.is_empty() {
                data.search_engine_url = "https://www.google.com/search?q=".to_string();
            }
            if data.home_url.is_empty() {
                data.home_url = "https://www.google.com".to_string();
            }
            if data.launcher_renderer_limit == 0 {
                data.launcher_renderer_limit = 2;
            }
            if data.launcher_cache_mb == 0 {
                data.launcher_cache_mb = 50;
            }
            if data.default_zoom < 0.5 || data.default_zoom > 2.5 {
                data.default_zoom = 1.0;
            }
            if data.profiles.is_empty() {
                data.profiles.push(UserProfile {
                    id: "default".to_string(),
                    display_name: "Tài khoản chính".to_string(),
                    google_email: None,
                });
                data.active_profile_id = "default".to_string();
            }
            if data.extensions.is_empty() {
                data.extensions = extensions::ensure_builtin_extensions();
            }
            return data;
        }
    }
    BrowserData::default()
}

pub fn save_data(data: &BrowserData) {
    let path = data_file_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(data) {
        let _ = fs::write(path, json);
    }
}

pub fn export_backup_to_downloads(data: &BrowserData) -> Result<String, String> {
    let dl = dirs::download_dir().unwrap_or_else(|| PathBuf::from("."));
    let out = dl.join("litechrome-backup.json");
    let json = serde_json::to_string_pretty(data).map_err(|e| e.to_string())?;
    fs::write(&out, json).map_err(|e| e.to_string())?;
    Ok(out.display().to_string())
}

/// Nhập dấu trang từ Google Chrome có sẵn trên máy (nếu tồn tại)
pub fn import_chrome_bookmarks(existing: &mut Vec<Bookmark>) -> Result<usize, String> {
    let mut candidates = Vec::new();
    if let Some(local) = dirs::data_local_dir() {
        candidates.push(local.join("Google/Chrome/User Data/Default/Bookmarks"));
    }
    if let Some(cfg) = dirs::config_dir() {
        candidates.push(cfg.join("google-chrome/Default/Bookmarks"));
        candidates.push(cfg.join("chromium/Default/Bookmarks"));
        candidates.push(cfg.join("Google/Chrome/Default/Bookmarks"));
    }

    let found = candidates
        .into_iter()
        .find(|p| p.exists())
        .ok_or_else(|| "Không tìm thấy tệp Bookmarks của Chrome trên máy.".to_string())?;

    let raw = fs::read_to_string(found).map_err(|e| format!("Lỗi đọc Bookmarks: {e}"))?;
    let val: serde_json::Value =
        serde_json::from_str(&raw).map_err(|e| format!("Lỗi phân tích JSON: {e}"))?;

    let mut added = 0usize;
    fn collect_nodes(node: &serde_json::Value, out: &mut Vec<Bookmark>, added: &mut usize) {
        if let Some(obj) = node.as_object() {
            if obj.get("type").and_then(|v| v.as_str()) == Some("url") {
                if let (Some(name), Some(url)) = (
                    obj.get("name").and_then(|v| v.as_str()),
                    obj.get("url").and_then(|v| v.as_str()),
                ) {
                    if !out.iter().any(|b| b.url == url) {
                        out.push(Bookmark {
                            title: name.to_string(),
                            url: url.to_string(),
                        });
                        *added += 1;
                    }
                }
            }
            if let Some(children) = obj.get("children").and_then(|v| v.as_array()) {
                for child in children {
                    collect_nodes(child, out, added);
                }
            }
        }
    }

    if let Some(roots) = val.get("roots").and_then(|v| v.as_object()) {
        for root_node in roots.values() {
            collect_nodes(root_node, existing, &mut added);
        }
    }

    Ok(added)
}
