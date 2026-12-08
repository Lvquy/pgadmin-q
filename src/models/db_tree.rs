use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct ColumnInfo {
    pub name: String,
    pub data_type: String,
    pub is_nullable: bool,
    pub is_primary_key: bool,
    pub default_value: Option<String>,
}

#[derive(Debug, Clone)]
pub struct IndexInfo {
    pub name: String,
    pub is_unique: bool,
    pub is_primary: bool,
    pub columns: String,
}

#[derive(Debug, Clone, Default)]
pub struct TableNode {
    pub name: String,
    pub estimated_rows: Option<i64>,
    pub columns_loaded: bool,
    pub columns: Vec<ColumnInfo>,
    pub indexes: Vec<IndexInfo>,
}

#[derive(Debug, Clone, Default)]
pub struct SchemaNode {
    pub name: String,
    pub loaded: bool,
    pub loading: bool,
    pub tables: Vec<TableNode>,
    pub views: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct DatabaseNode {
    pub name: String,
    pub loaded: bool,
    pub loading: bool,
    pub schemas: Vec<SchemaNode>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionState {
    Disconnected,
    Connecting,
    Connected,
    Error(String),
}

#[derive(Debug, Clone)]
pub struct RoleInfo {
    pub name: String,
    pub is_superuser: bool,
    pub can_login: bool,
}

#[derive(Debug, Clone)]
pub struct ServerRuntime {
    pub server_id: Uuid,
    pub state: ConnectionState,
    pub pg_version: Option<String>,
    pub tunnel_local_port: Option<u16>,
    pub databases: Vec<DatabaseNode>,
    pub databases_loaded: bool,
    pub roles: Vec<RoleInfo>,
    pub roles_loaded: bool,
    pub roles_loading: bool,
}

impl ServerRuntime {
    pub fn new(server_id: Uuid) -> Self {
        Self {
            server_id,
            state: ConnectionState::Disconnected,
            pg_version: None,
            tunnel_local_port: None,
            databases: Vec::new(),
            databases_loaded: false,
            roles: Vec::new(),
            roles_loaded: false,
            roles_loading: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectedNode {
    ServersRoot,
    Server(Uuid),
    Database(Uuid, String),
    Schema(Uuid, String, String),
    Table(Uuid, String, String, String),
    View(Uuid, String, String, String),
}
