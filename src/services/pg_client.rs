use crate::models::db_tree::{ColumnInfo, DatabaseNode, IndexInfo, RoleInfo, SchemaNode, TableNode};
use crate::models::query::{CellValue, PendingEdits, QueryResult, ResultColumn};
use crate::models::server::{AuthMethod, ServerConfig, SslMode};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme};
use std::collections::HashSet;
use std::fs::File;
use std::io::BufReader;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio_postgres::{CancelToken, Client, NoTls, SimpleQueryMessage};
use tokio_postgres_rustls::MakeRustlsConnect;

#[derive(Debug)]
struct NoVerifyCert;

impl ServerCertVerifier for NoVerifyCert {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![
            SignatureScheme::RSA_PKCS1_SHA256,
            SignatureScheme::ECDSA_NISTP256_SHA256,
            SignatureScheme::RSA_PSS_SHA256,
            SignatureScheme::ED25519,
            SignatureScheme::RSA_PKCS1_SHA384,
            SignatureScheme::ECDSA_NISTP384_SHA384,
            SignatureScheme::RSA_PSS_SHA384,
            SignatureScheme::RSA_PKCS1_SHA512,
            SignatureScheme::RSA_PSS_SHA512,
        ]
    }
}

fn load_certs_from_file(path: &str) -> Result<Vec<CertificateDer<'static>>, String> {
    let file = File::open(path).map_err(|e| format!("Cannot open cert '{}': {e}", path))?;
    let mut reader = BufReader::new(file);
    rustls_pemfile::certs(&mut reader)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("Invalid PEM cert '{}': {e}", path))
}

fn load_private_key_from_file(path: &str) -> Result<PrivateKeyDer<'static>, String> {
    let file = File::open(path).map_err(|e| format!("Cannot open key '{}': {e}", path))?;
    let mut reader = BufReader::new(file);
    rustls_pemfile::private_key(&mut reader)
        .map_err(|e| format!("Invalid PEM key '{}': {e}", path))?
        .ok_or_else(|| format!("No private key found in '{}'", path))
}

fn build_tls_connector(server: &ServerConfig) -> Result<MakeRustlsConnect, String> {
    let verify_ca = matches!(server.ssl_mode, SslMode::VerifyCa | SslMode::VerifyFull);

    let builder = if verify_ca {
        let mut root_store = RootCertStore::empty();
        if !server.ssl_root_cert.trim().is_empty() {
            for cert in load_certs_from_file(server.ssl_root_cert.trim())? {
                root_store
                    .add(cert)
                    .map_err(|e| format!("Failed to add CA cert: {e}"))?;
            }
        } else {
            let native = rustls_native_certs::load_native_certs();
            for cert in native.certs {
                let _ = root_store.add(cert);
            }
        }
        ClientConfig::builder().with_root_certificates(root_store)
    } else {
        ClientConfig::builder()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(NoVerifyCert))
    };

    let config = if !server.ssl_cert.trim().is_empty() && !server.ssl_key.trim().is_empty() {
        let certs = load_certs_from_file(server.ssl_cert.trim())?;
        let key = load_private_key_from_file(server.ssl_key.trim())?;
        builder
            .with_client_auth_cert(certs, key)
            .map_err(|e| format!("Invalid client cert/key: {e}"))?
    } else {
        builder.with_no_client_auth()
    };

    Ok(MakeRustlsConnect::new(config))
}

pub async fn connect_postgres(
    server: &ServerConfig,
    db_password: &str,
    database_override: Option<&str>,
    tunnel_local_port: Option<u16>,
) -> Result<(Arc<Client>, CancelToken), String> {
    let mut pg_cfg = tokio_postgres::Config::new();
    let (host, port) = if let Some(local_port) = tunnel_local_port {
        ("127.0.0.1", local_port)
    } else {
        (server.host.trim(), server.port)
    };

    let db_name = database_override.unwrap_or_else(|| {
        if server.database.trim().is_empty() {
            "postgres"
        } else {
            server.database.trim()
        }
    });

    pg_cfg.host(host);
    pg_cfg.port(port);
    pg_cfg.user(server.username.trim());
    pg_cfg.dbname(db_name);
    pg_cfg.connect_timeout(Duration::from_secs(server.connect_timeout_secs.max(3)));

    if server.auth_method == AuthMethod::Password && !db_password.is_empty() {
        pg_cfg.password(db_password);
    }

    let timeout_dur = Duration::from_secs(server.connect_timeout_secs.max(3));
    let client = match server.ssl_mode {
        SslMode::Disable => {
            let (client, connection) = tokio::time::timeout(timeout_dur, pg_cfg.connect(NoTls))
                .await
                .map_err(|_| format!("PostgreSQL connection timed out after {}s", timeout_dur.as_secs()))?
                .map_err(|e| format!("PostgreSQL connection error: {e}"))?;
            tokio::spawn(async move {
                let _ = connection.await;
            });
            client
        }
        SslMode::Allow | SslMode::Prefer => {
            let tls = build_tls_connector(server)?;
            match tokio::time::timeout(timeout_dur, pg_cfg.connect(tls)).await {
                Ok(Ok((client, connection))) => {
                    tokio::spawn(async move {
                        let _ = connection.await;
                    });
                    client
                }
                Ok(Err(_)) | Err(_) => {
                    let (client, connection) =
                        tokio::time::timeout(timeout_dur, pg_cfg.connect(NoTls))
                            .await
                            .map_err(|_| {
                                format!(
                                    "PostgreSQL connection timed out after {}s",
                                    timeout_dur.as_secs()
                                )
                            })?
                            .map_err(|e| format!("PostgreSQL connection error: {e}"))?;
                    tokio::spawn(async move {
                        let _ = connection.await;
                    });
                    client
                }
            }
        }
        SslMode::Require | SslMode::VerifyCa | SslMode::VerifyFull => {
            let tls = build_tls_connector(server)?;
            let (client, connection) = tokio::time::timeout(timeout_dur, pg_cfg.connect(tls))
                .await
                .map_err(|_| {
                    format!(
                        "PostgreSQL SSL connection timed out after {}s",
                        timeout_dur.as_secs()
                    )
                })?
                .map_err(|e| format!("PostgreSQL SSL connection error: {e}"))?;
            tokio::spawn(async move {
                let _ = connection.await;
            });
            client
        }
    };

    let cancel_token = client.cancel_token();
    Ok((Arc::new(client), cancel_token))
}

#[derive(Debug, Clone, Default)]
pub struct RawServerStats {
    pub sessions_total: f32,
    pub sessions_active: f32,
    pub sessions_idle: f32,
    pub xact_commit: i64,
    pub xact_rollback: i64,
    pub tup_inserted: i64,
    pub tup_updated: i64,
    pub tup_deleted: i64,
    pub tup_fetched: i64,
    pub tup_returned: i64,
    pub blks_read: i64,
    pub blks_hit: i64,
}

pub async fn fetch_server_stats(client: &Client) -> Result<RawServerStats, String> {
    let act_row = client
        .query_one(
            "SELECT \
                COUNT(*)::float4, \
                COUNT(*) FILTER (WHERE state = 'active')::float4, \
                COUNT(*) FILTER (WHERE state = 'idle')::float4 \
             FROM pg_stat_activity",
            &[],
        )
        .await
        .map_err(|e| format!("pg_stat_activity error: {e}"))?;

    let db_row = client
        .query_one(
            "SELECT \
                COALESCE(SUM(xact_commit), 0)::bigint, \
                COALESCE(SUM(xact_rollback), 0)::bigint, \
                COALESCE(SUM(tup_inserted), 0)::bigint, \
                COALESCE(SUM(tup_updated), 0)::bigint, \
                COALESCE(SUM(tup_deleted), 0)::bigint, \
                COALESCE(SUM(tup_fetched), 0)::bigint, \
                COALESCE(SUM(tup_returned), 0)::bigint, \
                COALESCE(SUM(blks_read), 0)::bigint, \
                COALESCE(SUM(blks_hit), 0)::bigint \
             FROM pg_stat_database",
            &[],
        )
        .await
        .map_err(|e| format!("pg_stat_database error: {e}"))?;

    Ok(RawServerStats {
        sessions_total: act_row.get(0),
        sessions_active: act_row.get(1),
        sessions_idle: act_row.get(2),
        xact_commit: db_row.get(0),
        xact_rollback: db_row.get(1),
        tup_inserted: db_row.get(2),
        tup_updated: db_row.get(3),
        tup_deleted: db_row.get(4),
        tup_fetched: db_row.get(5),
        tup_returned: db_row.get(6),
        blks_read: db_row.get(7),
        blks_hit: db_row.get(8),
    })
}

pub async fn fetch_roles(client: &Client) -> Result<Vec<RoleInfo>, String> {
    let rows = client
        .query(
            "SELECT rolname, rolsuper, rolcanlogin \
             FROM pg_roles \
             WHERE rolname NOT LIKE 'pg_%' \
             ORDER BY rolcanlogin DESC, rolname",
            &[],
        )
        .await
        .map_err(|e| format!("Failed to list roles: {e}"))?;

    Ok(rows
        .into_iter()
        .map(|r| RoleInfo {
            name: r.get(0),
            is_superuser: r.get(1),
            can_login: r.get(2),
        })
        .collect())
}

pub async fn change_role_password(
    client: &Client,
    role_name: &str,
    new_password: &str,
) -> Result<String, String> {
    let escaped_role = role_name.replace('"', "\"\"");
    let escaped_pw = new_password.replace('\'', "''");
    let sql = if new_password.is_empty() {
        format!("ALTER ROLE \"{}\" WITH PASSWORD NULL;", escaped_role)
    } else {
        format!("ALTER ROLE \"{}\" WITH PASSWORD '{}';", escaped_role, escaped_pw)
    };
    client
        .batch_execute(&sql)
        .await
        .map_err(|e| format!("Failed to update password for '{}': {e}", role_name))?;
    Ok(format!("Password updated successfully for user '{}'.", role_name))
}

pub async fn create_role(
    client: &Client,
    role_name: &str,
    password: &str,
    is_superuser: bool,
) -> Result<String, String> {
    let escaped_role = role_name.replace('"', "\"\"");
    let escaped_pw = password.replace('\'', "''");
    let super_clause = if is_superuser { " SUPERUSER" } else { "" };
    let sql = if password.is_empty() {
        format!("CREATE ROLE \"{}\" WITH LOGIN{};", escaped_role, super_clause)
    } else {
        format!(
            "CREATE ROLE \"{}\" WITH LOGIN{} PASSWORD '{}';",
            escaped_role, super_clause, escaped_pw
        )
    };
    client
        .batch_execute(&sql)
        .await
        .map_err(|e| format!("Failed to create user '{}': {e}", role_name))?;
    Ok(format!("User '{}' created successfully.", role_name))
}

pub async fn fetch_version_and_databases(client: &Client) -> Result<(String, Vec<DatabaseNode>), String> {
    let version: String = client
        .query_one("SELECT version()", &[])
        .await
        .map(|r| r.get::<_, String>(0))
        .unwrap_or_else(|_| "PostgreSQL".to_string());

    let rows = client
        .query(
            "SELECT datname FROM pg_database WHERE datistemplate = false ORDER BY datname",
            &[],
        )
        .await
        .map_err(|e| format!("Failed to list databases: {e}"))?;

    let dbs = rows
        .into_iter()
        .map(|r| DatabaseNode {
            name: r.get::<_, String>(0),
            loaded: false,
            loading: false,
            schemas: Vec::new(),
        })
        .collect();

    Ok((version, dbs))
}

pub async fn fetch_schemas(client: &Client, show_system: bool) -> Result<Vec<SchemaNode>, String> {
    let sql = if show_system {
        "SELECT schema_name FROM information_schema.schemata ORDER BY schema_name"
    } else {
        "SELECT schema_name FROM information_schema.schemata \
         WHERE schema_name NOT LIKE 'pg_%' AND schema_name <> 'information_schema' \
         ORDER BY schema_name"
    };

    let rows = client
        .query(sql, &[])
        .await
        .map_err(|e| format!("Failed to list schemas: {e}"))?;

    Ok(rows
        .into_iter()
        .map(|r| SchemaNode {
            name: r.get::<_, String>(0),
            loaded: false,
            loading: false,
            tables: Vec::new(),
            views: Vec::new(),
        })
        .collect())
}

pub async fn fetch_tables_and_views(
    client: &Client,
    schema: &str,
) -> Result<(Vec<TableNode>, Vec<String>), String> {
    let table_rows = client
        .query(
            "SELECT t.table_name, c.reltuples::bigint \
             FROM information_schema.tables t \
             LEFT JOIN pg_namespace n ON n.nspname = t.table_schema \
             LEFT JOIN pg_class c ON c.relnamespace = n.oid AND c.relname = t.table_name \
             WHERE t.table_schema = $1 AND t.table_type = 'BASE TABLE' \
             ORDER BY t.table_name",
            &[&schema],
        )
        .await
        .map_err(|e| format!("Failed to list tables: {e}"))?;

    let tables = table_rows
        .into_iter()
        .map(|r| TableNode {
            name: r.get::<_, String>(0),
            estimated_rows: r.get::<_, Option<i64>>(1),
            columns_loaded: false,
            columns: Vec::new(),
            indexes: Vec::new(),
        })
        .collect();

    let view_rows = client
        .query(
            "SELECT table_name FROM information_schema.tables \
             WHERE table_schema = $1 AND table_type = 'VIEW' \
             ORDER BY table_name",
            &[&schema],
        )
        .await
        .map_err(|e| format!("Failed to list views: {e}"))?;

    let views = view_rows
        .into_iter()
        .map(|r| r.get::<_, String>(0))
        .collect();

    Ok((tables, views))
}

pub async fn fetch_table_details(
    client: &Client,
    schema: &str,
    table: &str,
) -> Result<(Vec<ColumnInfo>, Vec<IndexInfo>), String> {
    let col_rows = client
        .query(
            "SELECT c.column_name, \
                    c.data_type, \
                    (c.is_nullable = 'YES') AS is_nullable, \
                    c.column_default, \
                    EXISTS ( \
                        SELECT 1 FROM information_schema.table_constraints tc \
                        JOIN information_schema.key_column_usage kcu \
                          ON tc.constraint_name = kcu.constraint_name \
                         AND tc.table_schema = kcu.table_schema \
                        WHERE tc.constraint_type = 'PRIMARY KEY' \
                          AND tc.table_schema = c.table_schema \
                          AND tc.table_name = c.table_name \
                          AND kcu.column_name = c.column_name \
                    ) AS is_pk \
             FROM information_schema.columns c \
             WHERE c.table_schema = $1 AND c.table_name = $2 \
             ORDER BY c.ordinal_position",
            &[&schema, &table],
        )
        .await
        .map_err(|e| format!("Failed to list columns: {e}"))?;

    let columns = col_rows
        .into_iter()
        .map(|r| ColumnInfo {
            name: r.get(0),
            data_type: r.get(1),
            is_nullable: r.get(2),
            default_value: r.get(3),
            is_primary_key: r.get(4),
        })
        .collect();

    let idx_rows = client
        .query(
            "SELECT i.relname AS index_name, \
                    ix.indisunique, \
                    ix.indisprimary, \
                    array_to_string(array_agg(a.attname ORDER BY k.ord), ', ') AS cols \
             FROM pg_class t \
             JOIN pg_namespace n ON n.oid = t.relnamespace \
             JOIN pg_index ix ON t.oid = ix.indrelid \
             JOIN pg_class i ON i.oid = ix.indexrelid \
             JOIN LATERAL unnest(ix.indkey) WITH ORDINALITY AS k(attnum, ord) ON true \
             JOIN pg_attribute a ON a.attrelid = t.oid AND a.attnum = k.attnum \
             WHERE n.nspname = $1 AND t.relname = $2 \
             GROUP BY i.relname, ix.indisunique, ix.indisprimary \
             ORDER BY ix.indisprimary DESC, i.relname",
            &[&schema, &table],
        )
        .await
        .unwrap_or_default();

    let indexes = idx_rows
        .into_iter()
        .map(|r| IndexInfo {
            name: r.get(0),
            is_unique: r.get(1),
            is_primary: r.get(2),
            columns: r.get(3),
        })
        .collect();

    Ok((columns, indexes))
}

pub fn parse_single_table_from_sql(sql: &str) -> Option<(String, String)> {
    // Simple parser for single-table SELECT ... FROM [schema.]table
    let clean = sql
        .lines()
        .filter(|l| !l.trim_start().starts_with("--"))
        .collect::<Vec<_>>()
        .join(" ");
    let lower = clean.to_lowercase();
    if lower.contains(" join ") || lower.contains(" union ") {
        return None;
    }
    let from_idx = lower.find(" from ")?;
    let after_from = clean[from_idx + 6..].trim_start();
    let token = after_from
        .split(|c: char| c.is_whitespace() || c == ';' || c == ',')
        .next()?
        .trim();
    if token.is_empty() || token.starts_with('(') {
        return None;
    }
    if let Some((s, t)) = token.split_once('.') {
        let schema = s.trim_matches('"').to_string();
        let table = t.trim_matches('"').to_string();
        if !schema.is_empty() && !table.is_empty() {
            return Some((schema, table));
        }
    } else {
        let table = token.trim_matches('"').to_string();
        if !table.is_empty() {
            return Some(("public".to_string(), table));
        }
    }
    None
}

async fn fetch_primary_keys(client: &Client, schema: &str, table: &str) -> HashSet<String> {
    let rows = client
        .query(
            "SELECT kcu.column_name \
             FROM information_schema.table_constraints tc \
             JOIN information_schema.key_column_usage kcu \
               ON tc.constraint_name = kcu.constraint_name \
              AND tc.table_schema = kcu.table_schema \
             WHERE tc.constraint_type = 'PRIMARY KEY' \
               AND tc.table_schema = $1 AND tc.table_name = $2",
            &[&schema, &table],
        )
        .await
        .unwrap_or_default();

    rows.into_iter().map(|r| r.get::<_, String>(0)).collect()
}

pub async fn execute_sql(
    client: &Client,
    sql: &str,
    row_limit: Option<usize>,
) -> QueryResult {
    let source_table = parse_single_table_from_sql(sql);
    let pk_cols = if let Some((ref sc, ref tbl)) = source_table {
        fetch_primary_keys(client, sc, tbl).await
    } else {
        HashSet::new()
    };

    let prepared_types: Vec<String> = client
        .prepare(sql)
        .await
        .map(|stmt| stmt.columns().iter().map(|c| c.type_().name().to_string()).collect())
        .unwrap_or_default();

    let start = Instant::now();
    match client.simple_query(sql).await {
        Ok(messages) => {
            let elapsed_ms = start.elapsed().as_millis();
            let mut columns: Vec<ResultColumn> = Vec::new();
            let mut rows: Vec<Vec<CellValue>> = Vec::new();
            let mut command_msgs: Vec<String> = Vec::new();
            let mut total_affected: Option<u64> = None;
            let mut truncated = false;

            for msg in messages {
                match msg {
                    SimpleQueryMessage::Row(row) => {
                        if columns.is_empty() {
                            columns = row
                                .columns()
                                .iter()
                                .enumerate()
                                .map(|(i, c)| {
                                    let name = c.name().to_string();
                                    let is_pk = pk_cols.contains(&name);
                                    ResultColumn {
                                        name,
                                        type_name: prepared_types
                                            .get(i)
                                            .cloned()
                                            .unwrap_or_else(|| "text".to_string()),
                                        is_primary_key: is_pk,
                                    }
                                })
                                .collect();
                        }
                        if let Some(limit) = row_limit {
                            if rows.len() >= limit {
                                truncated = true;
                                continue;
                            }
                        }
                        let mut cell_row = Vec::with_capacity(columns.len());
                        for (idx, col) in columns.iter().enumerate() {
                            let val = match row.get(idx) {
                                None => CellValue::Null,
                                Some(s) => match col.type_name.as_str() {
                                    "bool" => CellValue::Bool(s == "t" || s == "true"),
                                    "int2" | "int4" | "int8" | "float4" | "float8" | "numeric"
                                    | "oid" => CellValue::Number(s.to_string()),
                                    _ => CellValue::Text(s.to_string()),
                                },
                            };
                            cell_row.push(val);
                        }
                        rows.push(cell_row);
                    }
                    SimpleQueryMessage::CommandComplete(n) => {
                        total_affected = Some(n);
                        command_msgs.push(format!("Query returned successfully ({n} rows affected)."));
                    }
                    _ => {}
                }
            }

            let message = if !rows.is_empty() {
                if truncated {
                    format!(
                        "Successfully executed in {elapsed_ms} ms. Showing first {} rows (limit reached).",
                        rows.len()
                    )
                } else {
                    format!(
                        "Successfully executed in {elapsed_ms} ms. Total rows: {}.",
                        rows.len()
                    )
                }
            } else if !command_msgs.is_empty() {
                format!("{}\nExecution time: {elapsed_ms} ms", command_msgs.join("\n"))
            } else {
                format!("Successfully executed in {elapsed_ms} ms. 0 rows returned.")
            };

            QueryResult {
                columns,
                rows,
                rows_affected: total_affected,
                elapsed_ms,
                message,
                is_error: false,
                truncated,
                source_table,
            }
        }
        Err(e) => {
            let elapsed_ms = start.elapsed().as_millis();
            let err_msg = if let Some(db_err) = e.as_db_error() {
                let mut msg = format!("ERROR: {}", db_err.message());
                if let Some(detail) = db_err.detail() {
                    msg.push_str(&format!("\nDETAIL: {detail}"));
                }
                if let Some(hint) = db_err.hint() {
                    msg.push_str(&format!("\nHINT: {hint}"));
                }
                if let Some(pos) = db_err.position() {
                    msg.push_str(&format!("\nPOSITION: {pos:?}"));
                }
                msg
            } else {
                format!("ERROR: {e}")
            };

            QueryResult {
                columns: Vec::new(),
                rows: Vec::new(),
                rows_affected: None,
                elapsed_ms,
                message: err_msg,
                is_error: true,
                truncated: false,
                source_table: None,
            }
        }
    }
}

fn sql_literal(val: Option<&str>) -> String {
    match val {
        None => "NULL".to_string(),
        Some(s) => format!("'{}'", s.replace('\'', "''")),
    }
}

fn cell_where_clause(
    columns: &[ResultColumn],
    row: &[CellValue],
    pk_indices: &[usize],
) -> String {
    pk_indices
        .iter()
        .map(|&idx| {
            let col_name = &columns[idx].name;
            match &row[idx] {
                CellValue::Null => format!("\"{}\" IS NULL", col_name),
                CellValue::Bool(b) => format!("\"{}\" = {}", col_name, b),
                CellValue::Number(n) => format!("\"{}\" = {}", col_name, n),
                CellValue::Text(s) => format!("\"{}\" = {}", col_name, sql_literal(Some(s))),
            }
        })
        .collect::<Vec<_>>()
        .join(" AND ")
}

pub async fn apply_grid_changes(
    client: &Client,
    schema: &str,
    table: &str,
    columns: &[ResultColumn],
    original_rows: &[Vec<CellValue>],
    edits: &PendingEdits,
) -> Result<String, String> {
    let pk_indices: Vec<usize> = columns
        .iter()
        .enumerate()
        .filter(|(_, c)| c.is_primary_key)
        .map(|(i, _)| i)
        .collect();

    if pk_indices.is_empty() && (!edits.edited_cells.is_empty() || !edits.deleted_rows.is_empty()) {
        return Err("Cannot update/delete rows: no Primary Key column found in result.".to_string());
    }

    let full_table = format!("\"{}\".\"{}\"", schema, table);
    let mut statements: Vec<String> = Vec::new();

    // 1. UPDATE statements grouped by row_idx
    let mut rows_to_update: std::collections::BTreeMap<usize, Vec<(usize, Option<String>)>> =
        std::collections::BTreeMap::new();
    for (&(r_idx, c_idx), val) in &edits.edited_cells {
        if edits.deleted_rows.contains(&r_idx) {
            continue;
        }
        rows_to_update
            .entry(r_idx)
            .or_default()
            .push((c_idx, val.clone()));
    }

    for (r_idx, changes) in rows_to_update {
        let Some(orig_row) = original_rows.get(r_idx) else {
            continue;
        };
        let sets = changes
            .iter()
            .map(|(c_idx, val)| {
                let col_name = &columns[*c_idx].name;
                format!("\"{}\" = {}", col_name, sql_literal(val.as_deref()))
            })
            .collect::<Vec<_>>()
            .join(", ");
        let where_sql = cell_where_clause(columns, orig_row, &pk_indices);
        statements.push(format!("UPDATE {} SET {} WHERE {};", full_table, sets, where_sql));
    }

    // 2. DELETE statements
    let mut del_rows: Vec<usize> = edits.deleted_rows.iter().copied().collect();
    del_rows.sort_unstable();
    for r_idx in del_rows {
        let Some(orig_row) = original_rows.get(r_idx) else {
            continue;
        };
        let where_sql = cell_where_clause(columns, orig_row, &pk_indices);
        statements.push(format!("DELETE FROM {} WHERE {};", full_table, where_sql));
    }

    // 3. INSERT statements
    for new_row in &edits.inserted_rows {
        let mut col_names = Vec::new();
        let mut col_vals = Vec::new();
        for (c_idx, val_opt) in new_row.iter().enumerate() {
            if let Some(val) = val_opt {
                col_names.push(format!("\"{}\"", columns[c_idx].name));
                col_vals.push(sql_literal(Some(val)));
            }
        }
        if col_names.is_empty() {
            statements.push(format!("INSERT INTO {} DEFAULT VALUES;", full_table));
        } else {
            statements.push(format!(
                "INSERT INTO {} ({}) VALUES ({});",
                full_table,
                col_names.join(", "),
                col_vals.join(", ")
            ));
        }
    }

    if statements.is_empty() {
        return Ok("No changes to save.".to_string());
    }

    let script = format!("BEGIN;\n{}\nCOMMIT;", statements.join("\n"));
    client
        .batch_execute(&script)
        .await
        .map_err(|e| {
            if let Some(db_err) = e.as_db_error() {
                format!("Save failed: {}\nSQL:\n{}", db_err.message(), script)
            } else {
                format!("Save failed: {e}\nSQL:\n{script}")
            }
        })?;

    Ok(format!("Saved successfully! Executed SQL:\n{script}"))
}
