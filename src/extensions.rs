use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use wry::WebView;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContentScriptRule {
    #[serde(default)]
    pub matches: Vec<String>,
    #[serde(default)]
    pub js: Vec<String>,
    #[serde(default)]
    pub css: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ExtensionManifest {
    pub name: String,
    #[serde(default = "default_version")]
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub content_scripts: Vec<ContentScriptRule>,
}

fn default_version() -> String {
    "1.0.0".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledExtension {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub enabled: bool,
    pub path: String,
    pub content_scripts: Vec<ContentScriptRule>,
}

pub fn extensions_root_dir() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("litechrome").join("extensions")
}

pub fn ensure_builtin_extensions() -> Vec<InstalledExtension> {
    let root = extensions_root_dir();
    let _ = fs::create_dir_all(&root);

    let focus_dir = root.join("google-clean-focus");
    if !focus_dir.exists() {
        let _ = fs::create_dir_all(&focus_dir);
        let manifest = r#"{
  "manifest_version": 3,
  "name": "Google Clean Focus",
  "version": "1.0.0",
  "description": "Ẩn bớt thành phần gây nhiễu trên Google Search & YouTube để giảm tải máy yếu",
  "content_scripts": [
    {
      "matches": ["*://*.google.com/*", "*://*.youtube.com/*"],
      "css": ["style.css"],
      "js": ["content.js"]
    }
  ]
}"#;
        let css = "/* Giảm hiệu ứng chuyển động nặng GPU */\n* { scroll-behavior: auto !important; }\n";
        let js = "console.debug('[LiteChrome Ext] Google Clean Focus active');\n";
        let _ = fs::write(focus_dir.join("manifest.json"), manifest);
        let _ = fs::write(focus_dir.join("style.css"), css);
        let _ = fs::write(focus_dir.join("content.js"), js);
    }

    let mut list = Vec::new();
    if let Ok(entries) = fs::read_dir(&root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() && path.join("manifest.json").exists() {
                if let Ok(ext) = load_extension_from_dir(&path) {
                    list.push(ext);
                }
            }
        }
    }
    list
}

pub fn load_extension_from_dir(dir: &Path) -> Result<InstalledExtension, String> {
    let manifest_path = dir.join("manifest.json");
    let raw = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("Không thể đọc manifest.json: {e}"))?;
    let manifest: ExtensionManifest = serde_json::from_str(&raw)
        .map_err(|e| format!("manifest.json không hợp lệ: {e}"))?;

    let id = dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("ext")
        .to_string();

    Ok(InstalledExtension {
        id,
        name: manifest.name,
        version: manifest.version,
        description: manifest.description,
        enabled: true,
        path: dir.display().to_string(),
        content_scripts: manifest.content_scripts,
    })
}

fn match_pattern(pattern: &str, url: &str) -> bool {
    if pattern == "<all_urls>" || pattern == "*" {
        return true;
    }
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return url == pattern;
    }
    let mut remainder = url;
    for (idx, part) in parts.iter().enumerate() {
        if part.is_empty() {
            continue;
        }
        if idx == 0 {
            if !remainder.starts_with(part) {
                return false;
            }
            remainder = &remainder[part.len()..];
        } else if let Some(pos) = remainder.find(part) {
            remainder = &remainder[pos + part.len()..];
        } else {
            return false;
        }
    }
    true
}

pub fn inject_extensions_for_url(wv: &WebView, url: &str, extensions: &[InstalledExtension]) {
    for ext in extensions.iter().filter(|e| e.enabled) {
        let base_dir = PathBuf::from(&ext.path);
        for rule in &ext.content_scripts {
            let matched = rule.matches.iter().any(|m| match_pattern(m, url));
            if !matched {
                continue;
            }

            for css_file in &rule.css {
                let p = base_dir.join(css_file);
                if let Ok(css) = fs::read_to_string(p) {
                    if let Ok(escaped) = serde_json::to_string(&css) {
                        let script = format!(
                            "(function(){{const s=document.createElement('style');s.textContent={escaped};(document.head||document.documentElement).appendChild(s);}})();"
                        );
                        let _ = wv.evaluate_script(&script);
                    }
                }
            }

            for js_file in &rule.js {
                let p = base_dir.join(js_file);
                if let Ok(js) = fs::read_to_string(p) {
                    let wrapped = format!("(function(){{ try {{ {js} }} catch(e) {{ console.error(e); }} }})();");
                    let _ = wv.evaluate_script(&wrapped);
                }
            }
        }
    }
}
