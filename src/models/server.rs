use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AuthMethod {
    #[default]
    Password,
    Trust,
    SslCert,
}

impl AuthMethod {
    pub fn label(&self) -> &'static str {
        match self {
            AuthMethod::Password => "Password",
            AuthMethod::Trust => "Trust / No Password",
            AuthMethod::SslCert => "SSL Certificate",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SslMode {
    Disable,
    Allow,
    #[default]
    Prefer,
    Require,
    VerifyCa,
    VerifyFull,
}

impl SslMode {
    pub fn label(&self) -> &'static str {
        match self {
            SslMode::Disable => "Disable",
            SslMode::Allow => "Allow",
            SslMode::Prefer => "Prefer",
            SslMode::Require => "Require",
            SslMode::VerifyCa => "Verify-CA",
            SslMode::VerifyFull => "Verify-Full",
        }
    }

    pub const ALL: [SslMode; 6] = [
        SslMode::Disable,
        SslMode::Allow,
        SslMode::Prefer,
        SslMode::Require,
        SslMode::VerifyCa,
        SslMode::VerifyFull,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SshAuthMethod {
    #[default]
    Password,
    IdentityFile,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SshConfig {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub auth_method: SshAuthMethod,
    pub identity_file: String,
    pub save_secret: bool,
    pub keep_alive_secs: u64,
}

impl Default for SshConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            host: String::new(),
            port: 22,
            username: String::new(),
            auth_method: SshAuthMethod::Password,
            identity_file: String::new(),
            save_secret: true,
            keep_alive_secs: 30,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    pub id: Uuid,
    pub name: String,
    pub group: String,
    pub color_tag: Option<[u8; 3]>,
    pub comments: String,

    pub host: String,
    pub port: u16,
    pub database: String,
    pub username: String,
    pub auth_method: AuthMethod,
    pub save_password: bool,

    pub ssl_mode: SslMode,
    pub ssl_root_cert: String,
    pub ssl_cert: String,
    pub ssl_key: String,

    pub ssh: SshConfig,

    pub connect_timeout_secs: u64,
    pub show_system_schemas: bool,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4(),
            name: String::new(),
            group: "Servers".to_string(),
            color_tag: None,
            comments: String::new(),
            host: "127.0.0.1".to_string(),
            port: 5432,
            database: "postgres".to_string(),
            username: "postgres".to_string(),
            auth_method: AuthMethod::Password,
            save_password: true,
            ssl_mode: SslMode::Prefer,
            ssl_root_cert: String::new(),
            ssl_cert: String::new(),
            ssl_key: String::new(),
            ssh: SshConfig::default(),
            connect_timeout_secs: 10,
            show_system_schemas: false,
        }
    }
}

/// Runtime-only secrets (kept in memory for the session, optionally persisted in macOS Keychain).
#[derive(Debug, Clone, Default)]
pub struct ServerSecrets {
    pub db_password: String,
    pub ssh_secret: String,
}
