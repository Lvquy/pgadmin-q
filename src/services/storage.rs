use crate::models::query::QueryHistoryItem;
use crate::models::server::{ServerConfig, ServerSecrets};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use uuid::Uuid;

const MAX_HISTORY_ITEMS: usize = 200;
const OBFUSCATION_KEY: &[u8] = b"pgadmin-rs-local-secret-key-v1";

fn data_dir() -> PathBuf {
    if let Some(proj) = ProjectDirs::from("com", "pgadmin-rs", "pgadmin-rs") {
        let dir = proj.data_dir().to_path_buf();
        let _ = fs::create_dir_all(&dir);
        return dir;
    }
    let fallback = PathBuf::from(".");
    let _ = fs::create_dir_all(&fallback);
    fallback
}

fn servers_path() -> PathBuf {
    data_dir().join("servers.json")
}

fn history_path() -> PathBuf {
    data_dir().join("query_history.json")
}

fn secrets_path() -> PathBuf {
    data_dir().join("secrets.json")
}

pub fn load_servers() -> Vec<ServerConfig> {
    let path = servers_path();
    match fs::read_to_string(&path) {
        Ok(content) => serde_json::from_str(&content).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

pub fn save_servers(servers: &[ServerConfig]) -> Result<(), String> {
    let path = servers_path();
    let json = serde_json::to_string_pretty(servers).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())
}

pub fn load_history() -> Vec<QueryHistoryItem> {
    let path = history_path();
    match fs::read_to_string(&path) {
        Ok(content) => serde_json::from_str(&content).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

pub fn save_history(history: &[QueryHistoryItem]) -> Result<(), String> {
    let path = history_path();
    let trimmed = if history.len() > MAX_HISTORY_ITEMS {
        &history[..MAX_HISTORY_ITEMS]
    } else {
        history
    };
    let json = serde_json::to_string_pretty(trimmed).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct StoredSecretEntry {
    db_hex: String,
    ssh_hex: String,
}

fn xor_encode(plain: &str) -> String {
    if plain.is_empty() {
        return String::new();
    }
    let bytes = plain.as_bytes();
    let mut out = String::with_capacity(bytes.len() * 2);
    for (i, b) in bytes.iter().enumerate() {
        let enc = b ^ OBFUSCATION_KEY[i % OBFUSCATION_KEY.len()];
        out.push_str(&format!("{:02x}", enc));
    }
    out
}

fn xor_decode(hex_str: &str) -> String {
    if hex_str.is_empty() || !hex_str.len().is_multiple_of(2) {
        return String::new();
    }
    let mut bytes = Vec::with_capacity(hex_str.len() / 2);
    for i in (0..hex_str.len()).step_by(2) {
        let Ok(val) = u8::from_str_radix(&hex_str[i..i + 2], 16) else {
            return String::new();
        };
        let dec = val ^ OBFUSCATION_KEY[(i / 2) % OBFUSCATION_KEY.len()];
        bytes.push(dec);
    }
    String::from_utf8(bytes).unwrap_or_default()
}

fn read_all_secrets() -> HashMap<Uuid, StoredSecretEntry> {
    let path = secrets_path();
    match fs::read_to_string(&path) {
        Ok(content) => serde_json::from_str(&content).unwrap_or_default(),
        Err(_) => HashMap::new(),
    }
}

fn write_all_secrets(map: &HashMap<Uuid, StoredSecretEntry>) -> Result<(), String> {
    let path = secrets_path();
    let json = serde_json::to_string_pretty(map).map_err(|e| e.to_string())?;
    fs::write(&path, json).map_err(|e| e.to_string())?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

pub fn load_secrets(server_id: Uuid) -> ServerSecrets {
    let map = read_all_secrets();
    if let Some(entry) = map.get(&server_id) {
        ServerSecrets {
            db_password: xor_decode(&entry.db_hex),
            ssh_secret: xor_decode(&entry.ssh_hex),
        }
    } else {
        ServerSecrets::default()
    }
}

pub fn save_secrets(
    server_id: Uuid,
    save_db: bool,
    save_ssh: bool,
    secrets: &ServerSecrets,
) -> Result<(), String> {
    let mut map = read_all_secrets();
    let entry = StoredSecretEntry {
        db_hex: if save_db && !secrets.db_password.is_empty() {
            xor_encode(&secrets.db_password)
        } else {
            String::new()
        },
        ssh_hex: if save_ssh && !secrets.ssh_secret.is_empty() {
            xor_encode(&secrets.ssh_secret)
        } else {
            String::new()
        },
    };
    if entry.db_hex.is_empty() && entry.ssh_hex.is_empty() {
        map.remove(&server_id);
    } else {
        map.insert(server_id, entry);
    }
    write_all_secrets(&map)
}

pub fn delete_secrets(server_id: Uuid) {
    let mut map = read_all_secrets();
    if map.remove(&server_id).is_some() {
        let _ = write_all_secrets(&map);
    }
}
