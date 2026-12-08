use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct ResultColumn {
    pub name: String,
    pub type_name: String,
    pub is_primary_key: bool,
}

#[derive(Debug, Clone)]
pub enum CellValue {
    Null,
    Text(String),
    Number(String),
    Bool(bool),
}

impl CellValue {
    pub fn display_str(&self) -> &str {
        match self {
            CellValue::Null => "[null]",
            CellValue::Text(s) | CellValue::Number(s) => s.as_str(),
            CellValue::Bool(true) => "true",
            CellValue::Bool(false) => "false",
        }
    }
}

#[derive(Debug, Clone)]
pub struct QueryResult {
    pub columns: Vec<ResultColumn>,
    pub rows: Vec<Vec<CellValue>>,
    pub rows_affected: Option<u64>,
    pub elapsed_ms: u128,
    pub message: String,
    pub is_error: bool,
    pub truncated: bool,
    pub source_table: Option<(String, String)>,
}

#[derive(Debug, Clone, Default)]
pub struct PendingEdits {
    /// (row_idx, col_idx) -> Some(new_val) or None (set NULL)
    pub edited_cells: HashMap<(usize, usize), Option<String>>,
    /// Row indices marked for deletion
    pub deleted_rows: HashSet<usize>,
    /// Newly added rows (not yet inserted)
    pub inserted_rows: Vec<Vec<Option<String>>>,
    /// Currently active inline editor: (is_inserted_row, row_idx, col_idx, buffer)
    pub editing_cell: Option<(bool, usize, usize, String)>,
    pub selected_row: Option<usize>,
    pub saving: bool,
}

impl PendingEdits {
    pub fn has_changes(&self) -> bool {
        !self.edited_cells.is_empty()
            || !self.deleted_rows.is_empty()
            || !self.inserted_rows.is_empty()
    }

    pub fn change_count(&self) -> usize {
        self.edited_cells.len() + self.deleted_rows.len() + self.inserted_rows.len()
    }

    pub fn clear(&mut self) {
        self.edited_cells.clear();
        self.deleted_rows.clear();
        self.inserted_rows.clear();
        self.editing_cell = None;
        self.saving = false;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuerySubTab {
    Query,
    History,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputSubTab {
    DataOutput,
    Messages,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueryHistoryItem {
    pub timestamp: DateTime<Local>,
    pub server_name: String,
    pub database: String,
    pub sql: String,
    pub elapsed_ms: u128,
    pub success: bool,
    pub row_count: usize,
}

#[derive(Debug, Clone)]
pub struct QueryTabState {
    pub id: Uuid,
    pub server_id: Uuid,
    pub server_name: String,
    pub database: String,
    pub username: String,
    pub sql_text: String,
    pub selection_range: Option<(usize, usize)>,
    pub row_limit: Option<usize>,
    pub running: bool,
    pub active_query_tab: QuerySubTab,
    pub active_output_tab: OutputSubTab,
    pub result: Option<QueryResult>,
    pub pending_edits: PendingEdits,
    pub file_path: Option<String>,
    pub dirty: bool,
    pub current_page: usize,
    pub page_size: usize,
    pub ac_selected_idx: usize,
    pub ac_dismissed: bool,
    pub ac_visible: bool,
    pub last_cursor_idx: usize,
    pub last_cursor_pos: Option<[f32; 2]>,
}

impl QueryTabState {
    pub fn new(
        server_id: Uuid,
        server_name: String,
        database: String,
        username: String,
        initial_sql: String,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            server_id,
            server_name,
            database,
            username,
            sql_text: initial_sql,
            selection_range: None,
            row_limit: Some(500),
            running: false,
            active_query_tab: QuerySubTab::Query,
            active_output_tab: OutputSubTab::DataOutput,
            result: None,
            pending_edits: PendingEdits::default(),
            file_path: None,
            dirty: false,
            current_page: 1,
            page_size: 100,
            ac_selected_idx: 0,
            ac_dismissed: false,
            ac_visible: false,
            last_cursor_idx: 0,
            last_cursor_pos: None,
        }
    }

    pub fn tab_title(&self) -> String {
        let star = if self.dirty { "*" } else { "" };
        format!(
            "{}/{}@{}{}",
            self.database, self.username, self.server_name, star
        )
    }
}
