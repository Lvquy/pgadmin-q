use crate::models::server::{AuthMethod, ServerConfig, SslMode};
use std::path::PathBuf;
use std::process::Stdio;
use tokio::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupFormat {
    Custom,
    Plain,
    Tar,
}

impl BackupFormat {
    pub fn label(&self) -> &'static str {
        match self {
            BackupFormat::Custom => "Custom (.backup)",
            BackupFormat::Plain => "Plain SQL (.sql)",
            BackupFormat::Tar => "Tar (.tar)",
        }
    }

    pub fn extension(&self) -> &'static str {
        match self {
            BackupFormat::Custom => "backup",
            BackupFormat::Plain => "sql",
            BackupFormat::Tar => "tar",
        }
    }

    pub fn pg_dump_flag(&self) -> &'static str {
        match self {
            BackupFormat::Custom => "c",
            BackupFormat::Plain => "p",
            BackupFormat::Tar => "t",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DumpScope {
    Both,
    SchemaOnly,
    DataOnly,
}

#[derive(Debug, Clone)]
pub struct BackupOptions {
    pub database: String,
    pub file_path: String,
    pub format: BackupFormat,
    pub scope: DumpScope,
    pub clean: bool,
    pub no_owner: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreFormat {
    Auto,
    CustomOrTar,
    PlainSql,
}

impl RestoreFormat {
    pub fn label(&self) -> &'static str {
        match self {
            RestoreFormat::Auto => "Auto-detect (.backup/.tar/.sql)",
            RestoreFormat::CustomOrTar => "Custom / Tar (pg_restore)",
            RestoreFormat::PlainSql => "Plain SQL (psql)",
        }
    }
}

#[derive(Debug, Clone)]
pub struct RestoreOptions {
    pub database: String,
    pub create_new_db: bool,
    pub new_db_name: String,
    pub file_path: String,
    pub format: RestoreFormat,
    pub clean: bool,
    pub no_owner: bool,
    pub jobs: u8,
}

pub fn find_pg_binary(name: &str) -> Option<PathBuf> {
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    let static_dirs = [
        "/opt/homebrew/bin",
        "/opt/homebrew/opt/libpq/bin",
        "/usr/local/bin",
        "/Applications/pgAdmin 4.app/Contents/SharedSupport",
        "/Applications/Postgres.app/Contents/Versions/latest/bin",
    ];
    for dir in static_dirs {
        let candidate = PathBuf::from(dir).join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    // Scan /opt/homebrew/opt/postgresql*
    if let Ok(entries) = std::fs::read_dir("/opt/homebrew/opt") {
        let mut pg_dirs: Vec<PathBuf> = entries
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.starts_with("postgresql"))
                    .unwrap_or(false)
            })
            .collect();
        pg_dirs.sort();
        pg_dirs.reverse(); // Prefer newest version first
        for dir in pg_dirs {
            let candidate = dir.join("bin").join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    None
}

fn ssl_mode_env(mode: SslMode) -> &'static str {
    match mode {
        SslMode::Disable => "disable",
        SslMode::Allow => "allow",
        SslMode::Prefer => "prefer",
        SslMode::Require => "require",
        SslMode::VerifyCa => "verify-ca",
        SslMode::VerifyFull => "verify-full",
    }
}

pub async fn run_backup(
    server: &ServerConfig,
    db_password: &str,
    tunnel_local_port: Option<u16>,
    opts: &BackupOptions,
) -> Result<String, String> {
    let pg_dump = find_pg_binary("pg_dump").ok_or_else(|| {
        "Cannot find 'pg_dump' binary. Install PostgreSQL client tools (e.g. brew install postgresql@17).".to_string()
    })?;

    let (host, port) = if let Some(p) = tunnel_local_port {
        ("127.0.0.1".to_string(), p)
    } else {
        (server.host.trim().to_string(), server.port)
    };

    let mut cmd = Command::new(&pg_dump);
    cmd.arg("-h")
        .arg(&host)
        .arg("-p")
        .arg(port.to_string())
        .arg("-U")
        .arg(server.username.trim())
        .arg("-d")
        .arg(&opts.database)
        .arg("-F")
        .arg(opts.format.pg_dump_flag())
        .arg("-f")
        .arg(&opts.file_path)
        .arg("-v");

    match opts.scope {
        DumpScope::Both => {}
        DumpScope::SchemaOnly => {
            cmd.arg("--schema-only");
        }
        DumpScope::DataOnly => {
            cmd.arg("--data-only");
        }
    }

    if opts.clean && opts.format == BackupFormat::Plain {
        cmd.arg("--clean").arg("--if-exists");
    }
    if opts.no_owner {
        cmd.arg("--no-owner").arg("--no-privileges");
    }

    if server.auth_method == AuthMethod::Password && !db_password.is_empty() {
        cmd.env("PGPASSWORD", db_password);
    }
    cmd.env("PGSSLMODE", ssl_mode_env(server.ssl_mode));
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    let output = cmd
        .output()
        .await
        .map_err(|e| format!("Failed to launch pg_dump: {e}"))?;

    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    if output.status.success() {
        let size_info = std::fs::metadata(&opts.file_path)
            .map(|m| format!(" ({:.2} MB)", m.len() as f64 / (1024.0 * 1024.0)))
            .unwrap_or_default();
        Ok(format!(
            "Backup completed successfully!\nFile: {}{}\n\n{}",
            opts.file_path, size_info, stderr
        ))
    } else {
        Err(format!(
            "Backup failed (exit code {:?}):\n{}",
            output.status.code(),
            stderr
        ))
    }
}

pub async fn run_restore(
    server: &ServerConfig,
    db_password: &str,
    tunnel_local_port: Option<u16>,
    opts: &RestoreOptions,
) -> Result<String, String> {
    let (host, port) = if let Some(p) = tunnel_local_port {
        ("127.0.0.1".to_string(), p)
    } else {
        (server.host.trim().to_string(), server.port)
    };

    let target_db = if opts.create_new_db {
        opts.new_db_name.trim()
    } else {
        opts.database.trim()
    };
    if target_db.is_empty() {
        return Err("Target database name cannot be empty.".to_string());
    }

    let is_plain_sql = match opts.format {
        RestoreFormat::PlainSql => true,
        RestoreFormat::CustomOrTar => false,
        RestoreFormat::Auto => opts.file_path.to_lowercase().ends_with(".sql"),
    };

    let mut cmd = if is_plain_sql {
        let psql = find_pg_binary("psql").ok_or_else(|| {
            "Cannot find 'psql' binary to restore .sql file. Install PostgreSQL client tools.".to_string()
        })?;
        let mut c = Command::new(psql);
        c.arg("-h")
            .arg(&host)
            .arg("-p")
            .arg(port.to_string())
            .arg("-U")
            .arg(server.username.trim())
            .arg("-d")
            .arg(target_db)
            .arg("-v")
            .arg("ON_ERROR_STOP=0")
            .arg("-f")
            .arg(&opts.file_path);
        c
    } else {
        let pg_restore = find_pg_binary("pg_restore").ok_or_else(|| {
            "Cannot find 'pg_restore' binary. Install PostgreSQL client tools.".to_string()
        })?;
        let mut c = Command::new(pg_restore);
        c.arg("-h")
            .arg(&host)
            .arg("-p")
            .arg(port.to_string())
            .arg("-U")
            .arg(server.username.trim())
            .arg("-d")
            .arg(target_db)
            .arg("-v");

        if opts.clean {
            c.arg("--clean").arg("--if-exists");
        }
        if opts.no_owner {
            c.arg("--no-owner").arg("--no-privileges");
        }
        let is_tar = opts.file_path.to_lowercase().ends_with(".tar");
        if opts.jobs > 1 && !is_tar {
            c.arg("-j").arg(opts.jobs.to_string());
        }
        c.arg(&opts.file_path);
        c
    };

    if server.auth_method == AuthMethod::Password && !db_password.is_empty() {
        cmd.env("PGPASSWORD", db_password);
    }
    cmd.env("PGSSLMODE", ssl_mode_env(server.ssl_mode));
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    let output = cmd
        .output()
        .await
        .map_err(|e| format!("Failed to launch restore tool: {e}"))?;

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    let combined = if stdout.is_empty() {
        stderr.clone()
    } else {
        format!("{stdout}\n{stderr}")
    };

    if output.status.success() {
        Ok(format!(
            "Restore completed into database '{}'!\n\n{}",
            target_db, combined
        ))
    } else if !is_plain_sql && output.status.code() == Some(1) {
        Ok(format!(
            "Restore completed into database '{}' (with non-fatal warnings).\n\
             Note: 'transaction_timeout' warning is harmless when pg_dump 17 restores to PG <= 16.\n\n{}",
            target_db, combined
        ))
    } else {
        Err(format!(
            "Restore failed (exit code {:?}):\n{}",
            output.status.code(),
            combined
        ))
    }
}
