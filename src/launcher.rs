use std::path::PathBuf;
use std::process::Command;

const LOW_END_FLAGS: &[&str] = &[
    "--enable-low-end-device-mode",
    "--process-per-site",
    "--disable-background-networking",
    "--disable-background-timer-throttling",
    "--disable-client-side-phishing-detection",
    "--disable-component-update",
    "--disable-default-apps",
    "--disable-domain-reliability",
    "--disable-features=Translate,OptimizationHints,MediaRouter,InterestFeedContentSuggestions",
    "--disable-sync",
    "--metrics-recording-only",
    "--no-first-run",
    "--no-default-browser-check",
];

fn candidate_binaries() -> Vec<&'static str> {
    #[cfg(target_os = "windows")]
    {
        vec![
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
            r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
            "chrome.exe",
            "msedge.exe",
        ]
    }
    #[cfg(target_os = "macos")]
    {
        vec![
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/Applications/Chromium.app/Contents/MacOS/Chromium",
            "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        ]
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        vec![
            "google-chrome",
            "google-chrome-stable",
            "chromium",
            "chromium-browser",
            "brave-browser",
            "microsoft-edge",
        ]
    }
}

fn find_browser_binary() -> Option<String> {
    for bin in candidate_binaries() {
        let p = PathBuf::from(bin);
        if p.is_absolute() {
            if p.exists() {
                return Some(bin.to_string());
            }
        } else if which_exists(bin) {
            return Some(bin.to_string());
        }
    }
    None
}

fn which_exists(cmd: &str) -> bool {
    #[cfg(target_os = "windows")]
    let checker = Command::new("where").arg(cmd).output();
    #[cfg(not(target_os = "windows"))]
    let checker = Command::new("which").arg(cmd).output();

    matches!(checker, Ok(out) if out.status.success())
}

pub fn launch_optimized_chrome_with_options(
    initial_url: Option<&str>,
    extension_paths: &[String],
    disable_gpu: bool,
    disable_images: bool,
    renderer_limit: u8,
    cache_mb: u32,
) -> Result<String, String> {
    let bin = find_browser_binary().ok_or_else(|| {
        "Không tìm thấy Chrome, Chromium, Edge hoặc Brave trên hệ thống.".to_string()
    })?;

    let profile_dir = dirs::cache_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("litechrome-chromium-profile");
    let _ = std::fs::create_dir_all(&profile_dir);

    let mut cmd = Command::new(&bin);
    cmd.args(LOW_END_FLAGS);
    cmd.arg(format!("--renderer-process-limit={}", renderer_limit.max(1)));
    cmd.arg(format!(
        "--disk-cache-size={}",
        (cache_mb.max(10) as u64) * 1024 * 1024
    ));
    if disable_gpu {
        cmd.arg("--disable-gpu");
    }
    if disable_images {
        cmd.arg("--blink-settings=imagesEnabled=false");
    }
    cmd.arg(format!("--user-data-dir={}", profile_dir.display()));

    if !extension_paths.is_empty() {
        cmd.arg(format!("--load-extension={}", extension_paths.join(",")));
    }

    cmd.arg(initial_url.unwrap_or("https://www.google.com"));

    cmd.spawn()
        .map_err(|e| format!("Không thể chạy tiến trình {bin}: {e}"))?;

    Ok(bin)
}

pub fn launch_optimized_chrome(initial_url: Option<&str>) -> Result<String, String> {
    launch_optimized_chrome_with_options(initial_url, &[], false, false, 2, 50)
}
