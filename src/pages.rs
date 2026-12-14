use crate::extensions::InstalledExtension;
use crate::passwords::PasswordViewDto;
use crate::storage::{Bookmark, DownloadEntry, HistoryEntry, UserProfile};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct InternalPageState {
    pub theme: String,
    pub home_url: String,
    pub search_engine_url: String,
    pub startup_mode: String,
    pub show_home_button: bool,
    pub show_bookmarks_bar: bool,
    pub dark_web_mode: bool,
    pub default_zoom: f64,
    pub auto_sleep_minutes: u64,
    pub do_not_track: bool,
    pub adblock_enabled: bool,
    pub launcher_disable_gpu: bool,
    pub launcher_disable_images: bool,
    pub launcher_renderer_limit: u8,
    pub launcher_cache_mb: u32,
    pub bookmarks: Vec<Bookmark>,
    pub history: Vec<HistoryEntry>,
    pub downloads: Vec<DownloadEntry>,
    pub extensions: Vec<InstalledExtension>,
    pub profiles: Vec<UserProfile>,
    pub active_profile_id: String,
    pub passwords: Vec<PasswordViewDto>,
    pub passwords_locked: bool,
    pub has_master_password: bool,
    pub generated_password: String,
    pub status_message: Option<String>,
}

pub fn page_title(page: &str) -> &'static str {
    match page {
        "settings" => "Cài đặt",
        "accounts" => "Tài khoản & Hồ sơ",
        "passwords" => "Quản lý mật khẩu",
        "extensions" => "Tiện ích mở rộng",
        "bookmarks" => "Dấu trang",
        "history" => "Lịch sử duyệt web",
        "downloads" => "Tệp đã tải xuống",
        _ => "LiteChrome",
    }
}

pub fn render_internal_page(page: &str, state: &InternalPageState) -> String {
    let tpl = include_str!("../ui/internal.html");
    let json = serde_json::to_string(state).unwrap_or_else(|_| "{}".to_string());
    tpl.replace("__PAGE__", page).replace("__INITIAL_STATE__", &json)
}
