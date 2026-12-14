use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PasswordEntry {
    pub id: String,
    pub profile_id: String,
    pub site: String,
    pub username: String,
    /// Lưu dạng đã mã hóa XOR-stream theo khóa người dùng (hoặc khóa cục bộ nếu chưa đặt Master Password)
    pub password_enc: String,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct PasswordViewDto {
    pub id: String,
    pub site: String,
    pub username: String,
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PasswordStore {
    pub master_hash: Option<String>,
    pub entries: Vec<PasswordEntry>,
}

fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn store_path() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("litechrome").join("passwords.json")
}

/// Hàm băm FNV-1a 64-bit lặp vòng tạo keystream nhẹ không phụ thuộc thư viện ngoài
fn derive_bytes(key: &str, salt: &str, len: usize) -> Vec<u8> {
    let mut state: u64 = 0xcbf29ce484222325;
    for b in key.bytes().chain(salt.bytes()) {
        state ^= b as u64;
        state = state.wrapping_mul(0x100000001b3);
    }
    let mut out = Vec::with_capacity(len);
    for i in 0..len {
        state ^= (i as u64).wrapping_add(0x9e3779b97f4a7c15);
        state = state.wrapping_mul(0x100000001b3);
        out.push(((state >> 24) & 0xff) as u8);
    }
    out
}

pub fn hash_master(master: &str) -> String {
    let bytes = derive_bytes(master, "litechrome_master_v1", 16);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn encrypt_secret(plain: &str, key: &str, salt: &str) -> String {
    let ks = derive_bytes(key, salt, plain.len());
    plain
        .bytes()
        .zip(ks.iter())
        .map(|(p, k)| format!("{:02x}", p ^ k))
        .collect()
}

fn decrypt_secret(hex_enc: &str, key: &str, salt: &str) -> String {
    let mut raw = Vec::new();
    let chars: Vec<char> = hex_enc.chars().collect();
    for pair in chars.chunks(2) {
        if pair.len() == 2 {
            let s: String = pair.iter().collect();
            if let Ok(b) = u8::from_str_radix(&s, 16) {
                raw.push(b);
            }
        }
    }
    let ks = derive_bytes(key, salt, raw.len());
    let plain: Vec<u8> = raw.iter().zip(ks.iter()).map(|(c, k)| c ^ k).collect();
    String::from_utf8(plain).unwrap_or_default()
}

pub fn load_store() -> PasswordStore {
    let p = store_path();
    if let Ok(raw) = fs::read_to_string(p) {
        if let Ok(store) = serde_json::from_str::<PasswordStore>(&raw) {
            return store;
        }
    }
    PasswordStore::default()
}

pub fn save_store(store: &PasswordStore) {
    let p = store_path();
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(store) {
        let _ = fs::write(p, json);
    }
}

pub fn add_password(
    store: &mut PasswordStore,
    profile_id: &str,
    site: &str,
    username: &str,
    password: &str,
    master_key: Option<&str>,
) {
    let id = format!("pw_{}_{}", now_epoch(), store.entries.len() + 1);
    let effective_key = master_key.unwrap_or("litechrome_local_default_key");
    let enc = encrypt_secret(password, effective_key, &id);
    store.entries.push(PasswordEntry {
        id,
        profile_id: profile_id.to_string(),
        site: site.trim().to_string(),
        username: username.trim().to_string(),
        password_enc: enc,
        updated_at: now_epoch(),
    });
    save_store(store);
}

pub fn list_for_profile(
    store: &PasswordStore,
    profile_id: &str,
    master_key: Option<&str>,
) -> Vec<PasswordViewDto> {
    let effective_key = master_key.unwrap_or("litechrome_local_default_key");
    store
        .entries
        .iter()
        .filter(|e| e.profile_id == profile_id)
        .map(|e| PasswordViewDto {
            id: e.id.clone(),
            site: e.site.clone(),
            username: e.username.clone(),
            password: decrypt_secret(&e.password_enc, effective_key, &e.id),
        })
        .collect()
}

pub fn delete_password(store: &mut PasswordStore, id: &str) {
    store.entries.retain(|e| e.id != id);
    save_store(store);
}

pub fn generate_strong_password(len: usize) -> String {
    const CHARSET: &[u8] =
        b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!@#$%^&*-_";
    let seed = format!("{}", now_epoch());
    let bytes = derive_bytes(&seed, "pwgen", len);
    bytes
        .into_iter()
        .map(|b| CHARSET[(b as usize) % CHARSET.len()] as char)
        .collect()
}

pub fn import_chrome_csv(
    store: &mut PasswordStore,
    profile_id: &str,
    csv_path: &str,
    master_key: Option<&str>,
) -> Result<usize, String> {
    let raw = fs::read_to_string(csv_path.trim())
        .map_err(|e| format!("Không thể đọc tệp CSV: {e}"))?;
    let mut count = 0usize;
    for (idx, line) in raw.lines().enumerate() {
        if idx == 0 && line.to_lowercase().contains("username") {
            continue;
        }
        let cols: Vec<&str> = line.split(',').collect();
        if cols.len() >= 4 {
            let site = cols[1].trim().trim_matches('"');
            let user = cols[2].trim().trim_matches('"');
            let pass = cols[3].trim().trim_matches('"');
            if !site.is_empty() && !user.is_empty() && !pass.is_empty() {
                add_password(store, profile_id, site, user, pass, master_key);
                count += 1;
            }
        }
    }
    Ok(count)
}
