use crate::models::db_tree::{
    ColumnInfo, ConnectionState, DatabaseNode, IndexInfo, RoleInfo, SchemaNode, SelectedNode,
    ServerRuntime, TableNode,
};
use crate::models::query::{OutputSubTab, QueryHistoryItem, QueryResult, QueryTabState};
use crate::models::server::{AuthMethod, ServerConfig, ServerSecrets, SshAuthMethod};
use crate::services::{backup_restore, pg_client, ssh_tunnel, storage};
use crate::ui::backup_restore_modal::{
    render_backup_restore_modal, BackupRestoreAction, BackupRestoreModalState, JobStatus,
};
use crate::ui::dashboard::{
    render_dashboard, DashboardAction, ServerMetricsHistory,
};
use crate::ui::icons::{icon_button, ToolbarIcon};
use crate::ui::object_explorer::{render_object_explorer, ExplorerAction};
use crate::ui::query_tool::{render_query_tool, AutocompleteSchemaContext, QueryToolAction};
use crate::ui::role_modal::{
    render_role_modal, RoleModalAction, RoleModalState, RoleModalStatus,
};
use crate::ui::server_modal::{
    render_server_modal, ServerModalAction, ServerModalState, TestConnectionState,
};
use crate::ui::theme::{apply_theme, palette, pgadmin_tab, AppTheme};
use chrono::Local;
use eframe::egui::{self, Color32, RichText, TextureHandle};
use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use tokio::runtime::Runtime;
use tokio::task::JoinHandle;
use tokio_postgres::{CancelToken, Client, NoTls};
use uuid::Uuid;

pub const ICON_BYTES: &[u8] = include_bytes!("../icon.png");

#[derive(Debug, Clone, PartialEq, Eq)]
enum WorkspaceTab {
    Dashboard,
    Query(Uuid),
}

enum BackendEvent {
    TestConnectionDone(Result<String, String>),
    ServerConnected {
        server_id: Uuid,
        result: Result<(String, Vec<DatabaseNode>, Option<u16>, Arc<Client>), String>,
        tunnel: Option<ssh_tunnel::SshTunnelHandle>,
    },
    SchemasLoaded {
        server_id: Uuid,
        database: String,
        result: Result<(Vec<SchemaNode>, Arc<Client>), String>,
    },
    SchemaObjectsLoaded {
        server_id: Uuid,
        database: String,
        schema: String,
        result: Result<(Vec<TableNode>, Vec<String>), String>,
    },
    TableDetailsLoaded {
        server_id: Uuid,
        database: String,
        schema: String,
        table: String,
        result: Result<(Vec<ColumnInfo>, Vec<IndexInfo>), String>,
    },
    QueryExecuted {
        tab_id: Uuid,
        sql: String,
        result: QueryResult,
    },
    GridChangesSaved {
        tab_id: Uuid,
        result: Result<String, String>,
    },
    BackupRestoreDone {
        is_restore: bool,
        created_new_db: bool,
        server_id: Uuid,
        database: String,
        result: Result<String, String>,
    },
    ServerStatsLoaded {
        server_id: Uuid,
        result: Result<pg_client::RawServerStats, String>,
    },
    RolesLoaded {
        server_id: Uuid,
        result: Result<Vec<RoleInfo>, String>,
    },
    RoleActionDone {
        server_id: Uuid,
        updated_role: Option<(String, String, bool)>,
        result: Result<String, String>,
    },
}

struct PasswordPromptState {
    server_id: Uuid,
    server_name: String,
    need_db_pw: bool,
    need_ssh_pw: bool,
    db_pw: String,
    ssh_pw: String,
}

pub struct PgAdminApp {
    rt: Runtime,
    tx: Sender<BackendEvent>,
    rx: Receiver<BackendEvent>,

    theme: AppTheme,
    editor_font_size: f32,
    show_explorer: bool,
    show_settings: bool,

    servers: Vec<ServerConfig>,
    secrets: HashMap<Uuid, ServerSecrets>,
    runtimes: HashMap<Uuid, ServerRuntime>,
    metrics: HashMap<Uuid, ServerMetricsHistory>,
    clients: Arc<Mutex<HashMap<(Uuid, String), Arc<Client>>>>,
    tunnels: HashMap<Uuid, ssh_tunnel::SshTunnelHandle>,
    connect_tasks: HashMap<Uuid, JoinHandle<()>>,
    test_task: Option<JoinHandle<()>>,
    cancel_tokens: Arc<Mutex<HashMap<Uuid, CancelToken>>>,

    selected_node: SelectedNode,
    explorer_filter: String,
    show_explorer_filter: bool,

    open_query_tabs: Vec<QueryTabState>,
    active_workspace_tab: WorkspaceTab,
    history: Vec<QueryHistoryItem>,

    server_modal: Option<ServerModalState>,
    backup_restore_modal: Option<BackupRestoreModalState>,
    role_modal: Option<RoleModalState>,
    backup_restore_task: Option<JoinHandle<()>>,
    password_prompt: Option<PasswordPromptState>,
    logo_tex: Option<TextureHandle>,
}

impl PgAdminApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let rt = Runtime::new().expect("Failed to create Tokio runtime");
        let (tx, rx) = mpsc::channel();

        let servers = storage::load_servers();
        let mut secrets = HashMap::new();
        let mut runtimes = HashMap::new();
        for srv in &servers {
            secrets.insert(srv.id, storage::load_secrets(srv.id));
            runtimes.insert(srv.id, ServerRuntime::new(srv.id));
        }

        let history = storage::load_history();

        let logo_tex = load_logo_texture(&cc.egui_ctx);
        apply_theme(&cc.egui_ctx, AppTheme::Light);

        Self {
            rt,
            tx,
            rx,
            theme: AppTheme::Light,
            editor_font_size: 13.5,
            show_explorer: true,
            show_settings: false,
            servers,
            secrets,
            runtimes,
            metrics: HashMap::new(),
            clients: Arc::new(Mutex::new(HashMap::new())),
            tunnels: HashMap::new(),
            connect_tasks: HashMap::new(),
            test_task: None,
            cancel_tokens: Arc::new(Mutex::new(HashMap::new())),
            selected_node: SelectedNode::ServersRoot,
            explorer_filter: String::new(),
            show_explorer_filter: false,
            open_query_tabs: Vec::new(),
            active_workspace_tab: WorkspaceTab::Dashboard,
            history,
            server_modal: None,
            backup_restore_modal: None,
            role_modal: None,
            backup_restore_task: None,
            password_prompt: None,
            logo_tex,
        }
    }

    fn poll_backend_events(&mut self, ctx: &egui::Context) {
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                BackendEvent::TestConnectionDone(res) => {
                    self.test_task = None;
                    if let Some(modal) = &mut self.server_modal {
                        if matches!(modal.test_state, TestConnectionState::Testing) {
                            modal.test_state = match res {
                                Ok(ver) => TestConnectionState::Success(format!("Connected! {ver}")),
                                Err(e) => TestConnectionState::Error(e),
                            };
                        }
                    }
                }
                BackendEvent::ServerConnected {
                    server_id,
                    result,
                    tunnel,
                } => {
                    self.connect_tasks.remove(&server_id);
                    let still_connecting = self
                        .runtimes
                        .get(&server_id)
                        .map(|r| matches!(r.state, ConnectionState::Connecting))
                        .unwrap_or(false);
                    if !still_connecting {
                        if let Some(t) = tunnel {
                            self.rt.spawn(async move {
                                t.close().await;
                            });
                        }
                        continue;
                    }
                    if let Some(t) = tunnel {
                        self.tunnels.insert(server_id, t);
                    }
                    let rt_entry = self
                        .runtimes
                        .entry(server_id)
                        .or_insert_with(|| ServerRuntime::new(server_id));
                    match result {
                        Ok((ver, dbs, tunnel_port, client)) => {
                            let db_name = self
                                .servers
                                .iter()
                                .find(|s| s.id == server_id)
                                .map(|s| s.database.clone())
                                .unwrap_or_else(|| "postgres".to_string());
                            if let Ok(mut map) = self.clients.lock() {
                                map.insert((server_id, db_name), client);
                            }
                            rt_entry.state = ConnectionState::Connected;
                            rt_entry.pg_version = Some(ver);
                            rt_entry.tunnel_local_port = tunnel_port;
                            rt_entry.databases = dbs;
                            rt_entry.databases_loaded = true;
                        }
                        Err(err) => {
                            rt_entry.state = ConnectionState::Error(err);
                            self.tunnels.remove(&server_id);
                        }
                    }
                }
                BackendEvent::SchemasLoaded {
                    server_id,
                    database,
                    result,
                } => {
                    let mut auto_load_public = false;
                    if let Some(rt_entry) = self.runtimes.get_mut(&server_id) {
                        if let Some(db) = rt_entry.databases.iter_mut().find(|d| d.name == database) {
                            db.loading = false;
                            if let Ok((schemas, client)) = result {
                                if let Ok(mut map) = self.clients.lock() {
                                    map.insert((server_id, database.clone()), client);
                                }
                                auto_load_public = schemas.iter().any(|s| s.name == "public");
                                db.schemas = schemas;
                                db.loaded = true;
                            }
                        }
                    }
                    if auto_load_public {
                        self.load_schema_objects(ctx, server_id, database, "public".to_string());
                    }
                }
                BackendEvent::SchemaObjectsLoaded {
                    server_id,
                    database,
                    schema,
                    result,
                } => {
                    if let Some(rt_entry) = self.runtimes.get_mut(&server_id) {
                        if let Some(db) = rt_entry.databases.iter_mut().find(|d| d.name == database) {
                            if let Some(sc) = db.schemas.iter_mut().find(|s| s.name == schema) {
                                sc.loading = false;
                                if let Ok((tables, views)) = result {
                                    sc.tables = tables;
                                    sc.views = views;
                                    sc.loaded = true;
                                }
                            }
                        }
                    }
                }
                BackendEvent::TableDetailsLoaded {
                    server_id,
                    database,
                    schema,
                    table,
                    result,
                } => {
                    if let Some(rt_entry) = self.runtimes.get_mut(&server_id) {
                        if let Some(db) = rt_entry.databases.iter_mut().find(|d| d.name == database) {
                            if let Some(sc) = db.schemas.iter_mut().find(|s| s.name == schema) {
                                if let Some(tbl) = sc.tables.iter_mut().find(|t| t.name == table) {
                                    if let Ok((cols, idxs)) = result {
                                        tbl.columns = cols;
                                        tbl.indexes = idxs;
                                        tbl.columns_loaded = true;
                                    }
                                }
                            }
                        }
                    }
                }
                BackendEvent::QueryExecuted {
                    tab_id,
                    sql,
                    result,
                } => {
                    if let Ok(mut tokens) = self.cancel_tokens.lock() {
                        tokens.remove(&tab_id);
                    }
                    if let Some(tab) = self.open_query_tabs.iter_mut().find(|t| t.id == tab_id) {
                        tab.running = false;
                        tab.current_page = 1;
                        tab.pending_edits.clear();
                        let success = !result.is_error;
                        let row_count = result.rows.len();
                        let elapsed_ms = result.elapsed_ms;
                        tab.active_output_tab = if result.is_error || result.columns.is_empty() {
                            OutputSubTab::Messages
                        } else {
                            OutputSubTab::DataOutput
                        };
                        tab.result = Some(result);

                        self.history.insert(
                            0,
                            QueryHistoryItem {
                                timestamp: Local::now(),
                                server_name: tab.server_name.clone(),
                                database: tab.database.clone(),
                                sql,
                                elapsed_ms,
                                success,
                                row_count,
                            },
                        );
                        if self.history.len() > 200 {
                            self.history.truncate(200);
                        }
                        let _ = storage::save_history(&self.history);
                    }
                }
                BackendEvent::GridChangesSaved { tab_id, result } => {
                    let mut rerun_sql = None;
                    if let Some(tab) = self.open_query_tabs.iter_mut().find(|t| t.id == tab_id) {
                        tab.pending_edits.saving = false;
                        match result {
                            Ok(msg) => {
                                tab.pending_edits.clear();
                                if let Some(res) = &mut tab.result {
                                    res.message = msg;
                                    res.is_error = false;
                                }
                                rerun_sql = Some(tab.sql_text.clone());
                            }
                            Err(err) => {
                                if let Some(res) = &mut tab.result {
                                    res.message = err;
                                    res.is_error = true;
                                }
                                tab.active_output_tab = OutputSubTab::Messages;
                            }
                        }
                    }
                    if let Some(sql) = rerun_sql {
                        if !sql.trim().is_empty() {
                            self.execute_query(ctx, tab_id, sql);
                        }
                    }
                }
                BackendEvent::BackupRestoreDone {
                    is_restore,
                    created_new_db,
                    server_id,
                    database,
                    result,
                } => {
                    self.backup_restore_task = None;
                    if let Some(modal) = &mut self.backup_restore_modal {
                        modal.status = match &result {
                            Ok(msg) => JobStatus::Done(msg.clone()),
                            Err(err) => JobStatus::Error(err.clone()),
                        };
                    }
                    if is_restore && result.is_ok() {
                        if created_new_db {
                            self.disconnect_server(server_id);
                            self.connect_server(ctx, server_id);
                        } else {
                            self.load_schemas(ctx, server_id, database);
                        }
                    }
                }
                BackendEvent::ServerStatsLoaded { server_id, result } => {
                    let hist = self.metrics.entry(server_id).or_default();
                    hist.polling = false;
                    if let Ok(raw) = result {
                        hist.push_raw(raw);
                    }
                }
                BackendEvent::RolesLoaded { server_id, result } => {
                    if let Some(rt_entry) = self.runtimes.get_mut(&server_id) {
                        rt_entry.roles_loading = false;
                        if let Ok(roles) = result {
                            rt_entry.roles = roles;
                            rt_entry.roles_loaded = true;
                        }
                    }
                }
                BackendEvent::RoleActionDone {
                    server_id,
                    updated_role,
                    result,
                } => {
                    if let Some(modal) = &mut self.role_modal {
                        modal.status = match &result {
                            Ok(msg) => RoleModalStatus::Success(msg.clone()),
                            Err(err) => RoleModalStatus::Error(err.clone()),
                        };
                    }
                    if result.is_ok() {
                        if let Some((role_name, new_pw, sync_conn)) = updated_role {
                            if sync_conn {
                                if let Some(cfg) = self.servers.iter().find(|s| s.id == server_id) {
                                    if cfg.username == role_name {
                                        let sec = self.secrets.entry(server_id).or_default();
                                        sec.db_password = new_pw;
                                        let _ = storage::save_secrets(
                                            server_id,
                                            cfg.save_password,
                                            cfg.ssh.save_secret,
                                            sec,
                                        );
                                    }
                                }
                            }
                        }
                        self.load_roles(ctx, server_id);
                    }
                }
            }
        }
    }

    fn spawn_test_connection(
        &mut self,
        ctx: &egui::Context,
        cfg: ServerConfig,
        sec: ServerSecrets,
    ) {
        self.cancel_test_connection();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let handle = self.rt.spawn(async move {
            let mut tunnel_handle = None;
            let local_port = if cfg.ssh.enabled {
                match ssh_tunnel::open_ssh_tunnel(
                    &cfg.ssh,
                    &sec.ssh_secret,
                    &cfg.host,
                    cfg.port,
                    cfg.connect_timeout_secs,
                )
                .await
                {
                    Ok(h) => {
                        let p = h.local_port;
                        tunnel_handle = Some(h);
                        Some(p)
                    }
                    Err(e) => {
                        let _ = tx.send(BackendEvent::TestConnectionDone(Err(e)));
                        ctx.request_repaint();
                        return;
                    }
                }
            } else {
                None
            };

            let res = match pg_client::connect_postgres(&cfg, &sec.db_password, None, local_port)
                .await
            {
                Ok((client, _)) => match client.query_one("SELECT version()", &[]).await {
                    Ok(row) => {
                        let ver: String = row.get(0);
                        let short = ver.split(',').next().unwrap_or(&ver).to_string();
                        Ok(short)
                    }
                    Err(e) => Err(format!("Query failed: {e}")),
                },
                Err(e) => Err(e),
            };

            if let Some(t) = tunnel_handle {
                t.close().await;
            }
            let _ = tx.send(BackendEvent::TestConnectionDone(res));
            ctx.request_repaint();
        });
        self.test_task = Some(handle);
    }

    fn cancel_test_connection(&mut self) {
        if let Some(h) = self.test_task.take() {
            h.abort();
        }
    }

    fn connect_server(&mut self, ctx: &egui::Context, server_id: Uuid) {
        let Some(cfg) = self.servers.iter().find(|s| s.id == server_id).cloned() else {
            return;
        };
        let sec = self.secrets.get(&server_id).cloned().unwrap_or_default();

        // Check if password is needed but missing
        let need_db = cfg.auth_method == AuthMethod::Password
            && !cfg.save_password
            && sec.db_password.is_empty();
        let need_ssh = cfg.ssh.enabled
            && cfg.ssh.auth_method == SshAuthMethod::Password
            && !cfg.ssh.save_secret
            && sec.ssh_secret.is_empty();

        if need_db || need_ssh {
            self.password_prompt = Some(PasswordPromptState {
                server_id,
                server_name: cfg.name.clone(),
                need_db_pw: need_db,
                need_ssh_pw: need_ssh,
                db_pw: sec.db_password.clone(),
                ssh_pw: sec.ssh_secret.clone(),
            });
            return;
        }

        self.start_connect_task(ctx, cfg, sec);
    }

    fn start_connect_task(
        &mut self,
        ctx: &egui::Context,
        cfg: ServerConfig,
        sec: ServerSecrets,
    ) {
        let server_id = cfg.id;
        if let Some(old) = self.connect_tasks.remove(&server_id) {
            old.abort();
        }
        let rt_entry = self
            .runtimes
            .entry(server_id)
            .or_insert_with(|| ServerRuntime::new(server_id));
        rt_entry.state = ConnectionState::Connecting;

        let tx = self.tx.clone();
        let ctx = ctx.clone();

        let handle = self.rt.spawn(async move {
            let mut tunnel_handle = None;
            let local_port = if cfg.ssh.enabled {
                match ssh_tunnel::open_ssh_tunnel(
                    &cfg.ssh,
                    &sec.ssh_secret,
                    &cfg.host,
                    cfg.port,
                    cfg.connect_timeout_secs,
                )
                .await
                {
                    Ok(h) => {
                        let p = h.local_port;
                        tunnel_handle = Some(h);
                        Some(p)
                    }
                    Err(e) => {
                        let _ = tx.send(BackendEvent::ServerConnected {
                            server_id,
                            result: Err(e),
                            tunnel: None,
                        });
                        ctx.request_repaint();
                        return;
                    }
                }
            } else {
                None
            };

            let res = match pg_client::connect_postgres(&cfg, &sec.db_password, None, local_port)
                .await
            {
                Ok((client, _)) => match pg_client::fetch_version_and_databases(&client).await {
                    Ok((ver, dbs)) => Ok((ver, dbs, local_port, client)),
                    Err(e) => Err(e),
                },
                Err(e) => Err(e),
            };

            let _ = tx.send(BackendEvent::ServerConnected {
                server_id,
                result: res,
                tunnel: tunnel_handle,
            });
            ctx.request_repaint();
        });
        self.connect_tasks.insert(server_id, handle);
    }

    fn cancel_connect(&mut self, server_id: Uuid) {
        if let Some(handle) = self.connect_tasks.remove(&server_id) {
            handle.abort();
        }
        if let Some(rt_entry) = self.runtimes.get_mut(&server_id) {
            rt_entry.state = ConnectionState::Disconnected;
        }
    }

    fn disconnect_server(&mut self, server_id: Uuid) {
        if let Some(handle) = self.connect_tasks.remove(&server_id) {
            handle.abort();
        }
        if let Some(tunnel) = self.tunnels.remove(&server_id) {
            self.rt.spawn(async move {
                tunnel.close().await;
            });
        }
        if let Ok(mut map) = self.clients.lock() {
            map.retain(|(sid, _), _| *sid != server_id);
        }
        if let Some(rt_entry) = self.runtimes.get_mut(&server_id) {
            rt_entry.state = ConnectionState::Disconnected;
            rt_entry.databases.clear();
            rt_entry.databases_loaded = false;
            rt_entry.tunnel_local_port = None;
        }
    }

    fn get_or_connect_db_client_task(
        &self,
        server_id: Uuid,
        database: String,
    ) -> Option<(
        ServerConfig,
        ServerSecrets,
        Option<u16>,
        Option<Arc<Client>>,
    )> {
        let cfg = self.servers.iter().find(|s| s.id == server_id)?.clone();
        let sec = self.secrets.get(&server_id).cloned().unwrap_or_default();
        let tunnel_port = self
            .runtimes
            .get(&server_id)
            .and_then(|r| r.tunnel_local_port);
        let cached = self
            .clients
            .lock()
            .ok()
            .and_then(|m| m.get(&(server_id, database)).cloned());
        Some((cfg, sec, tunnel_port, cached))
    }

    fn load_schemas(&mut self, ctx: &egui::Context, server_id: Uuid, database: String) {
        let Some((cfg, sec, tunnel_port, cached)) =
            self.get_or_connect_db_client_task(server_id, database.clone())
        else {
            return;
        };

        if let Some(rt_entry) = self.runtimes.get_mut(&server_id) {
            if let Some(db) = rt_entry.databases.iter_mut().find(|d| d.name == database) {
                db.loading = true;
            }
        }

        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let show_sys = cfg.show_system_schemas;

        self.rt.spawn(async move {
            let client_res = if let Some(c) = cached {
                Ok(c)
            } else {
                pg_client::connect_postgres(&cfg, &sec.db_password, Some(&database), tunnel_port)
                    .await
                    .map(|(c, _)| c)
            };

            let result = match client_res {
                Ok(client) => match pg_client::fetch_schemas(&client, show_sys).await {
                    Ok(schemas) => Ok((schemas, client)),
                    Err(e) => Err(e),
                },
                Err(e) => Err(e),
            };

            let _ = tx.send(BackendEvent::SchemasLoaded {
                server_id,
                database,
                result,
            });
            ctx.request_repaint();
        });
    }

    fn load_schema_objects(
        &mut self,
        ctx: &egui::Context,
        server_id: Uuid,
        database: String,
        schema: String,
    ) {
        let Some((cfg, sec, tunnel_port, cached)) =
            self.get_or_connect_db_client_task(server_id, database.clone())
        else {
            return;
        };

        if let Some(rt_entry) = self.runtimes.get_mut(&server_id) {
            if let Some(db) = rt_entry.databases.iter_mut().find(|d| d.name == database) {
                if let Some(sc) = db.schemas.iter_mut().find(|s| s.name == schema) {
                    sc.loading = true;
                }
            }
        }

        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let clients_map = Arc::clone(&self.clients);

        self.rt.spawn(async move {
            let client_res = if let Some(c) = cached {
                Ok(c)
            } else {
                pg_client::connect_postgres(&cfg, &sec.db_password, Some(&database), tunnel_port)
                    .await
                    .map(|(c, _)| {
                        if let Ok(mut m) = clients_map.lock() {
                            m.insert((server_id, database.clone()), Arc::clone(&c));
                        }
                        c
                    })
            };

            let result = match client_res {
                Ok(client) => pg_client::fetch_tables_and_views(&client, &schema).await,
                Err(e) => Err(e),
            };

            let _ = tx.send(BackendEvent::SchemaObjectsLoaded {
                server_id,
                database,
                schema,
                result,
            });
            ctx.request_repaint();
        });
    }

    fn load_table_details(
        &mut self,
        ctx: &egui::Context,
        server_id: Uuid,
        database: String,
        schema: String,
        table: String,
    ) {
        let Some((cfg, sec, tunnel_port, cached)) =
            self.get_or_connect_db_client_task(server_id, database.clone())
        else {
            return;
        };

        let tx = self.tx.clone();
        let ctx = ctx.clone();

        self.rt.spawn(async move {
            let client_res = if let Some(c) = cached {
                Ok(c)
            } else {
                pg_client::connect_postgres(&cfg, &sec.db_password, Some(&database), tunnel_port)
                    .await
                    .map(|(c, _)| c)
            };

            let result = match client_res {
                Ok(client) => pg_client::fetch_table_details(&client, &schema, &table).await,
                Err(e) => Err(e),
            };

            let _ = tx.send(BackendEvent::TableDetailsLoaded {
                server_id,
                database,
                schema,
                table,
                result,
            });
            ctx.request_repaint();
        });
    }

    fn open_query_tool(
        &mut self,
        ctx: &egui::Context,
        server_id: Uuid,
        database: String,
        initial_sql: Option<String>,
    ) {
        let Some(cfg) = self.servers.iter().find(|s| s.id == server_id) else {
            return;
        };
        let auto_run = initial_sql.is_some();
        let tab = QueryTabState::new(
            server_id,
            cfg.name.clone(),
            database.clone(),
            cfg.username.clone(),
            initial_sql.unwrap_or_default(),
        );
        let tab_id = tab.id;
        let sql_to_run = tab.sql_text.clone();
        self.open_query_tabs.push(tab);
        self.active_workspace_tab = WorkspaceTab::Query(tab_id);

        // Ensure schemas & public tables are loaded for SQL autocomplete
        let need_schemas = self
            .runtimes
            .get(&server_id)
            .and_then(|r| r.databases.iter().find(|d| d.name == database))
            .map(|d| !d.loaded && !d.loading)
            .unwrap_or(false);
        if need_schemas {
            self.load_schemas(ctx, server_id, database);
        }

        if auto_run {
            self.execute_query(ctx, tab_id, sql_to_run);
        }
    }

    fn execute_query(&mut self, ctx: &egui::Context, tab_id: Uuid, sql: String) {
        let (server_id, database, row_limit) = {
            let Some(tab) = self.open_query_tabs.iter().find(|t| t.id == tab_id) else {
                return;
            };
            (tab.server_id, tab.database.clone(), tab.row_limit)
        };

        let Some((cfg, sec, tunnel_port, cached)) =
            self.get_or_connect_db_client_task(server_id, database.clone())
        else {
            return;
        };

        if let Some(tab) = self.open_query_tabs.iter_mut().find(|t| t.id == tab_id) {
            tab.running = true;
        }

        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let clients_map = Arc::clone(&self.clients);
        let cancel_map = Arc::clone(&self.cancel_tokens);

        self.rt.spawn(async move {
            let client_res = if let Some(c) = cached {
                Ok(c)
            } else {
                pg_client::connect_postgres(&cfg, &sec.db_password, Some(&database), tunnel_port)
                    .await
                    .map(|(c, _)| {
                        if let Ok(mut m) = clients_map.lock() {
                            m.insert((server_id, database.clone()), Arc::clone(&c));
                        }
                        c
                    })
            };

            let result = match client_res {
                Ok(client) => {
                    if let Ok(mut tokens) = cancel_map.lock() {
                        tokens.insert(tab_id, client.cancel_token());
                    }
                    pg_client::execute_sql(&client, &sql, row_limit).await
                }
                Err(e) => QueryResult {
                    columns: Vec::new(),
                    rows: Vec::new(),
                    rows_affected: None,
                    elapsed_ms: 0,
                    message: e,
                    is_error: true,
                    truncated: false,
                    source_table: None,
                },
            };

            let _ = tx.send(BackendEvent::QueryExecuted {
                tab_id,
                sql,
                result,
            });
            ctx.request_repaint();
        });
    }

    fn save_grid_changes(&mut self, ctx: &egui::Context, tab_id: Uuid) {
        let (server_id, database, res_opt, edits) = {
            let Some(tab) = self.open_query_tabs.iter_mut().find(|t| t.id == tab_id) else {
                return;
            };
            tab.pending_edits.saving = true;
            (
                tab.server_id,
                tab.database.clone(),
                tab.result.clone(),
                tab.pending_edits.clone(),
            )
        };

        let Some(res) = res_opt else {
            return;
        };
        let Some((schema, table)) = res.source_table else {
            return;
        };

        let Some((cfg, sec, tunnel_port, cached)) =
            self.get_or_connect_db_client_task(server_id, database.clone())
        else {
            return;
        };

        let tx = self.tx.clone();
        let ctx = ctx.clone();

        self.rt.spawn(async move {
            let client_res = if let Some(c) = cached {
                Ok(c)
            } else {
                pg_client::connect_postgres(&cfg, &sec.db_password, Some(&database), tunnel_port)
                    .await
                    .map(|(c, _)| c)
            };

            let result = match client_res {
                Ok(client) => {
                    pg_client::apply_grid_changes(
                        &client,
                        &schema,
                        &table,
                        &res.columns,
                        &res.rows,
                        &edits,
                    )
                    .await
                }
                Err(e) => Err(e),
            };

            let _ = tx.send(BackendEvent::GridChangesSaved { tab_id, result });
            ctx.request_repaint();
        });
    }

    fn start_backup(
        &mut self,
        ctx: &egui::Context,
        server_id: Uuid,
        opts: backup_restore::BackupOptions,
    ) {
        if let Some(h) = self.backup_restore_task.take() {
            h.abort();
        }
        let Some(cfg) = self.servers.iter().find(|s| s.id == server_id).cloned() else {
            return;
        };
        let sec = self.secrets.get(&server_id).cloned().unwrap_or_default();
        let tunnel_port = self
            .runtimes
            .get(&server_id)
            .and_then(|r| r.tunnel_local_port);

        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let db_name = opts.database.clone();

        let handle = self.rt.spawn(async move {
            let result =
                backup_restore::run_backup(&cfg, &sec.db_password, tunnel_port, &opts).await;
            let _ = tx.send(BackendEvent::BackupRestoreDone {
                is_restore: false,
                created_new_db: false,
                server_id,
                database: db_name,
                result,
            });
            ctx.request_repaint();
        });
        self.backup_restore_task = Some(handle);
    }

    fn start_restore(
        &mut self,
        ctx: &egui::Context,
        server_id: Uuid,
        opts: backup_restore::RestoreOptions,
    ) {
        if let Some(h) = self.backup_restore_task.take() {
            h.abort();
        }
        let Some(cfg) = self.servers.iter().find(|s| s.id == server_id).cloned() else {
            return;
        };
        let sec = self.secrets.get(&server_id).cloned().unwrap_or_default();
        let tunnel_port = self
            .runtimes
            .get(&server_id)
            .and_then(|r| r.tunnel_local_port);

        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let created_new = opts.create_new_db;
        let db_name = if created_new {
            opts.new_db_name.trim().to_string()
        } else {
            opts.database.clone()
        };

        let handle = self.rt.spawn(async move {
            let result = if created_new {
                let escaped_db = db_name.replace('"', "\"\"");
                match pg_client::connect_postgres(&cfg, &sec.db_password, None, tunnel_port).await
                {
                    Ok((client, _)) => {
                        let exists = client
                            .query_opt("SELECT 1 FROM pg_database WHERE datname = $1", &[&db_name])
                            .await
                            .ok()
                            .flatten()
                            .is_some();
                        let create_res = if exists {
                            Ok(())
                        } else {
                            let create_sql = format!("CREATE DATABASE \"{}\";", escaped_db);
                            client.batch_execute(&create_sql).await
                        };
                        match create_res {
                            Ok(_) => {
                                backup_restore::run_restore(
                                    &cfg,
                                    &sec.db_password,
                                    tunnel_port,
                                    &opts,
                                )
                                .await
                            }
                            Err(e) => Err(format!("Failed to create database '{}': {e}", db_name)),
                        }
                    }
                    Err(e) => Err(e),
                }
            } else {
                backup_restore::run_restore(&cfg, &sec.db_password, tunnel_port, &opts).await
            };

            let _ = tx.send(BackendEvent::BackupRestoreDone {
                is_restore: true,
                created_new_db: created_new,
                server_id,
                database: db_name,
                result,
            });
            ctx.request_repaint();
        });
        self.backup_restore_task = Some(handle);
    }

    fn maybe_poll_dashboard_metrics(&mut self, ctx: &egui::Context) {
        if self.active_workspace_tab != WorkspaceTab::Dashboard {
            return;
        }
        let target_sid = match &self.selected_node {
            SelectedNode::Server(sid)
            | SelectedNode::Database(sid, _)
            | SelectedNode::Schema(sid, _, _)
            | SelectedNode::Table(sid, _, _, _)
            | SelectedNode::View(sid, _, _, _) => Some(*sid),
            SelectedNode::ServersRoot => None,
        }
        .filter(|sid| {
            self.runtimes
                .get(sid)
                .map(|r| matches!(r.state, ConnectionState::Connected))
                .unwrap_or(false)
        })
        .or_else(|| {
            self.servers.iter().find_map(|s| {
                self.runtimes
                    .get(&s.id)
                    .filter(|r| matches!(r.state, ConnectionState::Connected))
                    .map(|_| s.id)
            })
        });

        let Some(server_id) = target_sid else {
            return;
        };

        let hist = self.metrics.entry(server_id).or_default();
        if hist.polling {
            return;
        }
        let due = hist
            .last_poll
            .map(|t| t.elapsed().as_secs_f32() >= 2.0)
            .unwrap_or(true);
        if !due {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
            return;
        }

        let Some(cfg) = self.servers.iter().find(|s| s.id == server_id) else {
            return;
        };
        let cached = self
            .clients
            .lock()
            .ok()
            .and_then(|m| m.get(&(server_id, cfg.database.clone())).cloned());
        let Some(client) = cached else {
            return;
        };

        hist.polling = true;
        hist.last_poll = Some(std::time::Instant::now());
        let tx = self.tx.clone();
        let ctx = ctx.clone();

        self.rt.spawn(async move {
            let result = pg_client::fetch_server_stats(&client).await;
            let _ = tx.send(BackendEvent::ServerStatsLoaded { server_id, result });
            ctx.request_repaint();
        });
    }

    fn load_roles(&mut self, ctx: &egui::Context, server_id: Uuid) {
        let Some(cfg) = self.servers.iter().find(|s| s.id == server_id).cloned() else {
            return;
        };
        let Some((_, sec, tunnel_port, cached)) =
            self.get_or_connect_db_client_task(server_id, cfg.database.clone())
        else {
            return;
        };
        if let Some(rt_entry) = self.runtimes.get_mut(&server_id) {
            rt_entry.roles_loading = true;
        }
        let tx = self.tx.clone();
        let ctx = ctx.clone();

        self.rt.spawn(async move {
            let client_res = if let Some(c) = cached {
                Ok(c)
            } else {
                pg_client::connect_postgres(&cfg, &sec.db_password, None, tunnel_port)
                    .await
                    .map(|(c, _)| c)
            };
            let result = match client_res {
                Ok(c) => pg_client::fetch_roles(&c).await,
                Err(e) => Err(e),
            };
            let _ = tx.send(BackendEvent::RolesLoaded { server_id, result });
            ctx.request_repaint();
        });
    }

    fn submit_change_password(
        &mut self,
        ctx: &egui::Context,
        server_id: Uuid,
        role_name: String,
        new_password: String,
        update_saved_conn_pw: bool,
    ) {
        let Some(cfg) = self.servers.iter().find(|s| s.id == server_id).cloned() else {
            return;
        };
        let Some((_, sec, tunnel_port, cached)) =
            self.get_or_connect_db_client_task(server_id, cfg.database.clone())
        else {
            return;
        };
        let tx = self.tx.clone();
        let ctx = ctx.clone();

        self.rt.spawn(async move {
            let client_res = if let Some(c) = cached {
                Ok(c)
            } else {
                pg_client::connect_postgres(&cfg, &sec.db_password, None, tunnel_port)
                    .await
                    .map(|(c, _)| c)
            };
            let result = match client_res {
                Ok(c) => pg_client::change_role_password(&c, &role_name, &new_password).await,
                Err(e) => Err(e),
            };
            let _ = tx.send(BackendEvent::RoleActionDone {
                server_id,
                updated_role: Some((role_name, new_password, update_saved_conn_pw)),
                result,
            });
            ctx.request_repaint();
        });
    }

    fn submit_create_role(
        &mut self,
        ctx: &egui::Context,
        server_id: Uuid,
        role_name: String,
        password: String,
        is_superuser: bool,
    ) {
        let Some(cfg) = self.servers.iter().find(|s| s.id == server_id).cloned() else {
            return;
        };
        let Some((_, sec, tunnel_port, cached)) =
            self.get_or_connect_db_client_task(server_id, cfg.database.clone())
        else {
            return;
        };
        let tx = self.tx.clone();
        let ctx = ctx.clone();

        self.rt.spawn(async move {
            let client_res = if let Some(c) = cached {
                Ok(c)
            } else {
                pg_client::connect_postgres(&cfg, &sec.db_password, None, tunnel_port)
                    .await
                    .map(|(c, _)| c)
            };
            let result = match client_res {
                Ok(c) => pg_client::create_role(&c, &role_name, &password, is_superuser).await,
                Err(e) => Err(e),
            };
            let _ = tx.send(BackendEvent::RoleActionDone {
                server_id,
                updated_role: None,
                result,
            });
            ctx.request_repaint();
        });
    }

    fn cancel_query(&self, tab_id: Uuid) {
        let token = self
            .cancel_tokens
            .lock()
            .ok()
            .and_then(|m| m.get(&tab_id).cloned());
        if let Some(t) = token {
            self.rt.spawn(async move {
                let _ = t.cancel_query(NoTls).await;
            });
        }
    }

    fn breadcrumb_text(&self) -> String {
        match &self.selected_node {
            SelectedNode::ServersRoot => "Servers".to_string(),
            SelectedNode::Server(sid) => {
                let name = self
                    .servers
                    .iter()
                    .find(|s| s.id == *sid)
                    .map(|s| s.name.as_str())
                    .unwrap_or("Server");
                format!("Servers > {name}")
            }
            SelectedNode::Database(sid, db) => {
                let name = self
                    .servers
                    .iter()
                    .find(|s| s.id == *sid)
                    .map(|s| s.name.as_str())
                    .unwrap_or("Server");
                format!("Servers > {name} > {db}")
            }
            SelectedNode::Schema(sid, db, sc) => {
                let name = self
                    .servers
                    .iter()
                    .find(|s| s.id == *sid)
                    .map(|s| s.name.as_str())
                    .unwrap_or("Server");
                format!("Servers > {name} > {db} > {sc}")
            }
            SelectedNode::Table(sid, db, sc, tbl) => {
                let name = self
                    .servers
                    .iter()
                    .find(|s| s.id == *sid)
                    .map(|s| s.name.as_str())
                    .unwrap_or("Server");
                format!("Servers > {name} > {db} > {sc} > {tbl}")
            }
            SelectedNode::View(sid, db, sc, view) => {
                let name = self
                    .servers
                    .iter()
                    .find(|s| s.id == *sid)
                    .map(|s| s.name.as_str())
                    .unwrap_or("Server");
                format!("Servers > {name} > {db} > {sc} > {view}")
            }
        }
    }
}

impl eframe::App for PgAdminApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_backend_events(ctx);
        self.maybe_poll_dashboard_metrics(ctx);
        let pal = palette(self.theme);

        // 1. Bottom Status Bar
        egui::TopBottomPanel::bottom("status_bar")
            .exact_height(24.0)
            .frame(egui::Frame::NONE.fill(pal.status_bar_bg).inner_margin(egui::Margin::symmetric(10, 4)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(self.breadcrumb_text())
                            .size(11.5)
                            .color(pal.status_bar_fg),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let WorkspaceTab::Query(qid) = self.active_workspace_tab {
                            if let Some(tab) = self.open_query_tabs.iter().find(|t| t.id == qid) {
                                if let Some(res) = &tab.result {
                                    ui.label(
                                        RichText::new(format!(
                                            "Total rows: {}  |  {} ms",
                                            res.rows.len(),
                                            res.elapsed_ms
                                        ))
                                        .size(11.5)
                                        .color(pal.status_bar_fg),
                                    );
                                }
                            }
                        }
                    });
                });
            });

        // 2. Far-left Activity Bar (clean vector icons)
        egui::SidePanel::left("activity_bar")
            .exact_width(42.0)
            .resizable(false)
            .frame(
                egui::Frame::NONE
                    .fill(pal.bg_activity_bar)
                    .stroke(egui::Stroke::new(1.0_f32, pal.border))
                    .inner_margin(egui::Margin::symmetric(6, 10)),
            )
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    if icon_button(
                        ui,
                        ToolbarIcon::Explorer,
                        true,
                        if self.show_explorer {
                            pal.accent
                        } else {
                            pal.text_muted
                        },
                        if self.show_explorer {
                            Some(pal.bg_selected)
                        } else {
                            None
                        },
                        "Toggle Object Explorer",
                    )
                    .clicked()
                    {
                        self.show_explorer = !self.show_explorer;
                    }
                    ui.add_space(6.0);
                    if icon_button(
                        ui,
                        ToolbarIcon::Plus,
                        true,
                        pal.text_primary,
                        None,
                        "Add New Server",
                    )
                    .clicked()
                    {
                        self.server_modal = Some(ServerModalState::new_server());
                    }
                    ui.add_space(6.0);
                    if icon_button(
                        ui,
                        ToolbarIcon::QuerySql,
                        true,
                        pal.accent,
                        None,
                        "New Query Tool",
                    )
                    .clicked()
                    {
                        if let Some((sid, db)) = match &self.selected_node {
                            SelectedNode::Database(sid, db)
                            | SelectedNode::Schema(sid, db, _)
                            | SelectedNode::Table(sid, db, _, _)
                            | SelectedNode::View(sid, db, _, _) => Some((*sid, db.clone())),
                            SelectedNode::Server(sid) => self
                                .servers
                                .iter()
                                .find(|s| s.id == *sid)
                                .map(|s| (*sid, s.database.clone())),
                            SelectedNode::ServersRoot => None,
                        } {
                            self.open_query_tool(ctx, sid, db, None);
                        }
                    }

                    ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                        if icon_button(
                            ui,
                            ToolbarIcon::Settings,
                            true,
                            pal.text_muted,
                            None,
                            "Settings",
                        )
                        .clicked()
                        {
                            self.show_settings = !self.show_settings;
                        }
                    });
                });
            });

        // 3. Left Object Explorer Panel
        if self.show_explorer {
            egui::SidePanel::left("object_explorer_panel")
                .default_width(270.0)
                .min_width(190.0)
                .max_width(480.0)
                .frame(
                    egui::Frame::NONE
                        .fill(pal.bg_sidebar)
                        .stroke(egui::Stroke::new(1.0_f32, pal.border))
                        .inner_margin(egui::Margin::same(8)),
                )
                .show(ctx, |ui| {
                    let actions = render_object_explorer(
                        ui,
                        &pal,
                        &self.servers,
                        &self.runtimes,
                        &self.selected_node,
                        &mut self.explorer_filter,
                        &mut self.show_explorer_filter,
                    );
                    for act in actions {
                        match act {
                            ExplorerAction::AddServer => {
                                self.server_modal = Some(ServerModalState::new_server());
                            }
                            ExplorerAction::EditServer(sid) => {
                                if let Some(cfg) = self.servers.iter().find(|s| s.id == sid).cloned() {
                                    let sec = self.secrets.get(&sid).cloned().unwrap_or_default();
                                    self.server_modal = Some(ServerModalState::edit_server(cfg, sec));
                                }
                            }
                            ExplorerAction::DeleteServer(sid) => {
                                self.disconnect_server(sid);
                                self.servers.retain(|s| s.id != sid);
                                self.secrets.remove(&sid);
                                self.runtimes.remove(&sid);
                                storage::delete_secrets(sid);
                                let _ = storage::save_servers(&self.servers);
                                if matches!(self.selected_node, SelectedNode::Server(id) if id == sid)
                                {
                                    self.selected_node = SelectedNode::ServersRoot;
                                }
                            }
                            ExplorerAction::ConnectServer(sid) => {
                                self.connect_server(ctx, sid);
                            }
                            ExplorerAction::CancelConnect(sid) => {
                                self.cancel_connect(sid);
                            }
                            ExplorerAction::DisconnectServer(sid) => {
                                self.disconnect_server(sid);
                            }
                            ExplorerAction::RefreshServer(sid) => {
                                self.disconnect_server(sid);
                                self.connect_server(ctx, sid);
                            }
                            ExplorerAction::LoadSchemas(sid, db) => {
                                self.load_schemas(ctx, sid, db);
                            }
                            ExplorerAction::LoadSchemaObjects(sid, db, sc) => {
                                self.load_schema_objects(ctx, sid, db, sc);
                            }
                            ExplorerAction::LoadTableDetails(sid, db, sc, tbl) => {
                                self.load_table_details(ctx, sid, db, sc, tbl);
                            }
                            ExplorerAction::OpenQueryTool(sid, db, sql) => {
                                self.open_query_tool(ctx, sid, db, sql);
                            }
                            ExplorerAction::BackupDatabase(sid, db) => {
                                let srv_name = self
                                    .servers
                                    .iter()
                                    .find(|s| s.id == sid)
                                    .map(|s| s.name.clone())
                                    .unwrap_or_default();
                                let dbs = self
                                    .runtimes
                                    .get(&sid)
                                    .map(|r| r.databases.iter().map(|d| d.name.clone()).collect())
                                    .unwrap_or_else(|| vec![db.clone()]);
                                self.backup_restore_modal = Some(
                                    BackupRestoreModalState::new_backup(sid, srv_name, db, dbs),
                                );
                            }
                            ExplorerAction::RestoreDatabase(sid, db) => {
                                let srv_name = self
                                    .servers
                                    .iter()
                                    .find(|s| s.id == sid)
                                    .map(|s| s.name.clone())
                                    .unwrap_or_default();
                                let dbs = self
                                    .runtimes
                                    .get(&sid)
                                    .map(|r| r.databases.iter().map(|d| d.name.clone()).collect())
                                    .unwrap_or_else(|| vec![db.clone()]);
                                self.backup_restore_modal = Some(
                                    BackupRestoreModalState::new_restore(
                                        sid, srv_name, db, dbs, false,
                                    ),
                                );
                            }
                            ExplorerAction::RestoreNewDatabase(sid) => {
                                let srv_name = self
                                    .servers
                                    .iter()
                                    .find(|s| s.id == sid)
                                    .map(|s| s.name.clone())
                                    .unwrap_or_default();
                                let dbs = self
                                    .runtimes
                                    .get(&sid)
                                    .map(|r| r.databases.iter().map(|d| d.name.clone()).collect())
                                    .unwrap_or_else(|| vec!["postgres".to_string()]);
                                let default_db = dbs.first().cloned().unwrap_or_else(|| "postgres".to_string());
                                self.backup_restore_modal = Some(
                                    BackupRestoreModalState::new_restore(
                                        sid, srv_name, default_db, dbs, true,
                                    ),
                                );
                            }
                            ExplorerAction::LoadRoles(sid) => {
                                self.load_roles(ctx, sid);
                            }
                            ExplorerAction::OpenChangePassword(sid, role_name) => {
                                let (srv_name, conn_user) = self
                                    .servers
                                    .iter()
                                    .find(|s| s.id == sid)
                                    .map(|s| (s.name.clone(), s.username.clone()))
                                    .unwrap_or_default();
                                let roles = self
                                    .runtimes
                                    .get(&sid)
                                    .map(|r| r.roles.iter().map(|ro| ro.name.clone()).collect())
                                    .unwrap_or_default();
                                let matches_user = conn_user == role_name;
                                self.role_modal = Some(RoleModalState::change_password(
                                    sid,
                                    srv_name,
                                    role_name,
                                    roles,
                                    matches_user,
                                ));
                            }
                            ExplorerAction::OpenCreateRole(sid) => {
                                let srv_name = self
                                    .servers
                                    .iter()
                                    .find(|s| s.id == sid)
                                    .map(|s| s.name.clone())
                                    .unwrap_or_default();
                                self.role_modal = Some(RoleModalState::create_role(sid, srv_name));
                            }
                            ExplorerAction::SelectNode(node) => {
                                self.selected_node = node;
                            }
                        }
                    }
                });
        }

        // 4. Central Tabbed Workspace
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(pal.bg_panel).inner_margin(egui::Margin::same(8)))
            .show(ctx, |ui| {
                // Workspace Tab Strip (pgAdmin 4 underlined tabs)
                let mut close_tab_id: Option<Uuid> = None;
                ui.horizontal(|ui| {
                    let dash_sel = self.active_workspace_tab == WorkspaceTab::Dashboard;
                    if pgadmin_tab(ui, dash_sel, "Dashboard", &pal).clicked() {
                        self.active_workspace_tab = WorkspaceTab::Dashboard;
                    }

                    for tab in &self.open_query_tabs {
                        ui.add_space(10.0);
                        let is_sel = self.active_workspace_tab == WorkspaceTab::Query(tab.id);
                        ui.horizontal(|ui| {
                            if pgadmin_tab(ui, is_sel, &tab.tab_title(), &pal).clicked() {
                                self.active_workspace_tab = WorkspaceTab::Query(tab.id);
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("×").size(13.0).color(pal.text_muted),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                            {
                                close_tab_id = Some(tab.id);
                            }
                        });
                    }
                });
                ui.separator();

                if let Some(cid) = close_tab_id {
                    self.open_query_tabs.retain(|t| t.id != cid);
                    if self.active_workspace_tab == WorkspaceTab::Query(cid) {
                        self.active_workspace_tab = self
                            .open_query_tabs
                            .last()
                            .map(|t| WorkspaceTab::Query(t.id))
                            .unwrap_or(WorkspaceTab::Dashboard);
                    }
                }

                match self.active_workspace_tab.clone() {
                    WorkspaceTab::Dashboard => {
                        let active_sid = match &self.selected_node {
                            SelectedNode::Server(sid)
                            | SelectedNode::Database(sid, _)
                            | SelectedNode::Schema(sid, _, _)
                            | SelectedNode::Table(sid, _, _, _)
                            | SelectedNode::View(sid, _, _, _) => Some(*sid),
                            SelectedNode::ServersRoot => None,
                        };
                        if let Some(act) = render_dashboard(
                            ui,
                            &pal,
                            self.logo_tex.as_ref(),
                            &self.servers,
                            &self.runtimes,
                            active_sid,
                            &self.metrics,
                        ) {
                            match act {
                                DashboardAction::ConnectServer(sid) => {
                                    self.connect_server(ctx, sid);
                                }
                                DashboardAction::CancelConnect(sid) => {
                                    self.cancel_connect(sid);
                                }
                                DashboardAction::DisconnectServer(sid) => {
                                    self.disconnect_server(sid);
                                }
                                DashboardAction::OpenQueryTool(sid, db) => {
                                    self.open_query_tool(ctx, sid, db, None);
                                }
                            }
                        }
                    }
                    WorkspaceTab::Query(qid) => {
                        let mut qt_action = None;
                        if let Some(tab) = self.open_query_tabs.iter_mut().find(|t| t.id == qid) {
                            let dbs: Vec<String> = self
                                .runtimes
                                .get(&tab.server_id)
                                .map(|r| r.databases.iter().map(|d| d.name.clone()).collect())
                                .unwrap_or_else(|| vec![tab.database.clone()]);

                            let mut tables = Vec::new();
                            let mut columns = Vec::new();
                            let sql_lc = tab.sql_text.to_lowercase();
                            if let Some(rt) = self.runtimes.get(&tab.server_id) {
                                if let Some(db_node) = rt.databases.iter().find(|d| d.name == tab.database) {
                                    for sc in &db_node.schemas {
                                        for tbl in &sc.tables {
                                            tables.push(tbl.name.clone());
                                            if sql_lc.contains(&tbl.name.to_lowercase()) {
                                                for col in &tbl.columns {
                                                    columns.push(col.name.clone());
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            if let Some(res) = &tab.result {
                                for c in &res.columns {
                                    columns.push(c.name.clone());
                                }
                            }
                            let ac_ctx = AutocompleteSchemaContext { tables, columns };

                            qt_action = render_query_tool(
                                ui,
                                tab,
                                &dbs,
                                &ac_ctx,
                                &self.history,
                                &pal,
                                self.editor_font_size,
                            );
                        }
                        if let Some(act) = qt_action {
                            match act {
                                QueryToolAction::Execute(tid, sql) => {
                                    self.execute_query(ctx, tid, sql);
                                }
                                QueryToolAction::Cancel(tid) => {
                                    self.cancel_query(tid);
                                }
                                QueryToolAction::ChangeDatabase(tid, new_db) => {
                                    if let Some(tab) =
                                        self.open_query_tabs.iter_mut().find(|t| t.id == tid)
                                    {
                                        tab.database = new_db;
                                    }
                                }
                                QueryToolAction::SaveGridChanges(tid) => {
                                    self.save_grid_changes(ctx, tid);
                                }
                            }
                        }
                    }
                }
            });

        // 5. Server Configuration Modal
        if let Some(modal) = &mut self.server_modal {
            if let Some(act) = render_server_modal(ctx, modal, &pal) {
                match act {
                    ServerModalAction::TestConnection(cfg, sec) => {
                        self.spawn_test_connection(ctx, cfg, sec);
                    }
                    ServerModalAction::CancelTestConnection => {
                        self.cancel_test_connection();
                    }
                    ServerModalAction::Save(cfg, sec, is_new) => {
                        self.cancel_test_connection();
                        let _ = storage::save_secrets(
                            cfg.id,
                            cfg.save_password,
                            cfg.ssh.save_secret,
                            &sec,
                        );
                        self.secrets.insert(cfg.id, sec);
                        if is_new {
                            self.runtimes.insert(cfg.id, ServerRuntime::new(cfg.id));
                            self.servers.push(cfg);
                        } else if let Some(existing) =
                            self.servers.iter_mut().find(|s| s.id == cfg.id)
                        {
                            *existing = cfg;
                        }
                        let _ = storage::save_servers(&self.servers);
                        self.server_modal = None;
                    }
                    ServerModalAction::Close => {
                        self.cancel_test_connection();
                        self.server_modal = None;
                    }
                }
            }
        }

        // 6. Runtime Password Prompt Modal (when save_password is disabled)
        if let Some(prompt) = &mut self.password_prompt {
            let mut close = false;
            let mut submit = false;
            egui::Window::new(format!("Connect to {}", prompt.server_name))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    if prompt.need_db_pw {
                        ui.label("Database Password:");
                        ui.add(egui::TextEdit::singleline(&mut prompt.db_pw).password(true));
                    }
                    if prompt.need_ssh_pw {
                        ui.label("SSH Password:");
                        ui.add(egui::TextEdit::singleline(&mut prompt.ssh_pw).password(true));
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Connect").color(Color32::WHITE))
                                    .fill(pal.accent),
                            )
                            .clicked()
                        {
                            submit = true;
                        }
                    });
                });

            if submit {
                let p = self.password_prompt.take().unwrap();
                if let Some(cfg) = self.servers.iter().find(|s| s.id == p.server_id).cloned() {
                    let sec = self.secrets.entry(p.server_id).or_default();
                    if p.need_db_pw {
                        sec.db_password = p.db_pw;
                    }
                    if p.need_ssh_pw {
                        sec.ssh_secret = p.ssh_pw;
                    }
                    let sec_clone = sec.clone();
                    self.start_connect_task(ctx, cfg, sec_clone);
                }
            } else if close {
                self.password_prompt = None;
            }
        }

        // 7. Settings Modal
        if self.show_settings {
            let mut open = true;
            egui::Window::new("Settings — pgAdmin Q")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Theme:");
                        if ui
                            .selectable_label(self.theme == AppTheme::Light, "Light (pgAdmin 4)")
                            .clicked()
                        {
                            self.theme = AppTheme::Light;
                            apply_theme(ctx, AppTheme::Light);
                        }
                        if ui
                            .selectable_label(self.theme == AppTheme::Dark, "Dark")
                            .clicked()
                        {
                            self.theme = AppTheme::Dark;
                            apply_theme(ctx, AppTheme::Dark);
                        }
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label("SQL Editor Font Size:");
                        ui.add(egui::Slider::new(&mut self.editor_font_size, 11.0..=20.0));
                    });
                });
            if !open {
                self.show_settings = false;
            }
        }
        // 8. Backup / Restore Modal
        if let Some(modal) = &mut self.backup_restore_modal {
            if let Some(act) = render_backup_restore_modal(ctx, modal, &pal) {
                match act {
                    BackupRestoreAction::StartBackup(sid, opts) => {
                        self.start_backup(ctx, sid, opts);
                    }
                    BackupRestoreAction::StartRestore(sid, opts) => {
                        self.start_restore(ctx, sid, opts);
                    }
                    BackupRestoreAction::Cancel => {
                        if let Some(h) = self.backup_restore_task.take() {
                            h.abort();
                        }
                    }
                    BackupRestoreAction::Close => {
                        if let Some(h) = self.backup_restore_task.take() {
                            h.abort();
                        }
                        self.backup_restore_modal = None;
                    }
                }
            }
        }
        // 9. Role / Password Modal
        if let Some(modal) = &mut self.role_modal {
            if let Some(act) = render_role_modal(ctx, modal, &pal) {
                match act {
                    RoleModalAction::SubmitChangePassword {
                        server_id,
                        role_name,
                        new_password,
                        update_saved_conn_pw,
                    } => {
                        self.submit_change_password(
                            ctx,
                            server_id,
                            role_name,
                            new_password,
                            update_saved_conn_pw,
                        );
                    }
                    RoleModalAction::SubmitCreateRole {
                        server_id,
                        role_name,
                        password,
                        is_superuser,
                    } => {
                        self.submit_create_role(ctx, server_id, role_name, password, is_superuser);
                    }
                    RoleModalAction::Close => {
                        self.role_modal = None;
                    }
                }
            }
        }
    }
}

fn load_logo_texture(ctx: &egui::Context) -> Option<TextureHandle> {
    let img = image::load_from_memory(ICON_BYTES).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color_img = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture("app_logo", color_img, egui::TextureOptions::LINEAR))
}
