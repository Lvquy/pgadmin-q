use crate::services::backup_restore::{
    BackupFormat, BackupOptions, DumpScope, RestoreFormat, RestoreOptions,
};
use crate::ui::theme::Palette;
use chrono::Local;
use eframe::egui::{self, Color32, RichText};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupRestoreMode {
    Backup,
    Restore,
}

#[derive(Debug, Clone)]
pub enum JobStatus {
    Idle,
    Running,
    Done(String),
    Error(String),
}

pub struct BackupRestoreModalState {
    pub open: bool,
    pub mode: BackupRestoreMode,
    pub server_id: Uuid,
    pub server_name: String,
    pub available_databases: Vec<String>,
    pub backup: BackupOptions,
    pub restore: RestoreOptions,
    pub status: JobStatus,
}

impl BackupRestoreModalState {
    pub fn new_backup(
        server_id: Uuid,
        server_name: String,
        database: String,
        available_databases: Vec<String>,
    ) -> Self {
        let ts = Local::now().format("%Y%m%d_%H%M%S");
        let default_name = format!("{}_{}.backup", database, ts);
        let default_path = directories::UserDirs::new()
            .and_then(|u| u.download_dir().map(|d| d.join(&default_name)))
            .map(|p| p.display().to_string())
            .unwrap_or(default_name);

        Self {
            open: true,
            mode: BackupRestoreMode::Backup,
            server_id,
            server_name,
            available_databases,
            backup: BackupOptions {
                database: database.clone(),
                file_path: default_path,
                format: BackupFormat::Custom,
                scope: DumpScope::Both,
                clean: false,
                no_owner: true,
            },
            restore: RestoreOptions {
                database,
                create_new_db: false,
                new_db_name: String::new(),
                file_path: String::new(),
                format: RestoreFormat::Auto,
                clean: false,
                no_owner: true,
                jobs: 1,
            },
            status: JobStatus::Idle,
        }
    }

    pub fn new_restore(
        server_id: Uuid,
        server_name: String,
        database: String,
        available_databases: Vec<String>,
        create_new_default: bool,
    ) -> Self {
        Self {
            open: true,
            mode: BackupRestoreMode::Restore,
            server_id,
            server_name,
            available_databases,
            backup: BackupOptions {
                database: database.clone(),
                file_path: String::new(),
                format: BackupFormat::Custom,
                scope: DumpScope::Both,
                clean: false,
                no_owner: true,
            },
            restore: RestoreOptions {
                database,
                create_new_db: create_new_default,
                new_db_name: String::new(),
                file_path: String::new(),
                format: RestoreFormat::Auto,
                clean: false,
                no_owner: true,
                jobs: 1,
            },
            status: JobStatus::Idle,
        }
    }
}

pub enum BackupRestoreAction {
    StartBackup(Uuid, BackupOptions),
    StartRestore(Uuid, RestoreOptions),
    Cancel,
    Close,
}

pub fn render_backup_restore_modal(
    ctx: &egui::Context,
    modal: &mut BackupRestoreModalState,
    pal: &Palette,
) -> Option<BackupRestoreAction> {
    if !modal.open {
        return None;
    }

    let mut action = None;
    let title = match modal.mode {
        BackupRestoreMode::Backup => format!("Backup - {}", modal.server_name),
        BackupRestoreMode::Restore => format!("Restore - {}", modal.server_name),
    };

    egui::Window::new(title)
        .collapsible(false)
        .resizable(true)
        .default_width(560.0)
        .default_height(400.0)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            let is_running = matches!(modal.status, JobStatus::Running);

            match modal.mode {
                BackupRestoreMode::Backup => {
                    egui::Grid::new("backup_modal_grid")
                        .num_columns(2)
                        .spacing([18.0, 10.0])
                        .show(ui, |ui| {
                            ui.label("Database *");
                            egui::ComboBox::from_id_salt("backup_db_combo")
                                .selected_text(&modal.backup.database)
                                .width(260.0)
                                .show_ui(ui, |ui| {
                                    for db in &modal.available_databases {
                                        ui.selectable_value(&mut modal.backup.database, db.clone(), db);
                                    }
                                });
                            ui.end_row();

                            ui.label("Format");
                            egui::ComboBox::from_id_salt("backup_fmt_combo")
                                .selected_text(modal.backup.format.label())
                                .width(260.0)
                                .show_ui(ui, |ui| {
                                    for fmt in [
                                        BackupFormat::Custom,
                                        BackupFormat::Plain,
                                        BackupFormat::Tar,
                                    ] {
                                        if ui
                                            .selectable_value(&mut modal.backup.format, fmt, fmt.label())
                                            .changed()
                                        {
                                            // Update extension if user hasn't picked a custom path
                                            if let Some((stem, _)) = modal.backup.file_path.rsplit_once('.') {
                                                modal.backup.file_path =
                                                    format!("{}.{}", stem, fmt.extension());
                                            }
                                        }
                                    }
                                });
                            ui.end_row();

                            ui.label("Save to file *");
                            ui.horizontal(|ui| {
                                ui.add_sized(
                                    [300.0, 24.0],
                                    egui::TextEdit::singleline(&mut modal.backup.file_path),
                                );
                                if ui.button("Browse...").clicked() {
                                    let ext = modal.backup.format.extension();
                                    let default_name = format!("{}.{}", modal.backup.database, ext);
                                    if let Some(path) = rfd::FileDialog::new()
                                        .set_file_name(&default_name)
                                        .add_filter("Backup", &[ext, "sql", "backup", "dump", "tar"])
                                        .save_file()
                                    {
                                        modal.backup.file_path = path.display().to_string();
                                    }
                                }
                            });
                            ui.end_row();

                            ui.label("Content");
                            ui.horizontal(|ui| {
                                ui.selectable_value(
                                    &mut modal.backup.scope,
                                    DumpScope::Both,
                                    "Schema & Data",
                                );
                                ui.selectable_value(
                                    &mut modal.backup.scope,
                                    DumpScope::SchemaOnly,
                                    "Schema Only",
                                );
                                ui.selectable_value(
                                    &mut modal.backup.scope,
                                    DumpScope::DataOnly,
                                    "Data Only",
                                );
                            });
                            ui.end_row();

                            ui.label("Options");
                            ui.vertical(|ui| {
                                ui.checkbox(
                                    &mut modal.backup.no_owner,
                                    "Do not save Owner / Privileges (--no-owner)",
                                );
                                if modal.backup.format == BackupFormat::Plain {
                                    ui.checkbox(
                                        &mut modal.backup.clean,
                                        "Include DROP statements (--clean --if-exists)",
                                    );
                                }
                            });
                            ui.end_row();
                        });
                }
                BackupRestoreMode::Restore => {
                    egui::Grid::new("restore_modal_grid")
                        .num_columns(2)
                        .spacing([18.0, 10.0])
                        .show(ui, |ui| {
                            ui.label("Target");
                            ui.horizontal(|ui| {
                                ui.selectable_value(
                                    &mut modal.restore.create_new_db,
                                    true,
                                    "New Database",
                                );
                                ui.selectable_value(
                                    &mut modal.restore.create_new_db,
                                    false,
                                    "Existing Database",
                                );
                            });
                            ui.end_row();

                            if modal.restore.create_new_db {
                                ui.label("New DB name *");
                                ui.add_sized(
                                    [300.0, 24.0],
                                    egui::TextEdit::singleline(&mut modal.restore.new_db_name)
                                        .hint_text("e.g. clx4_restored"),
                                );
                                ui.end_row();
                            } else {
                                ui.label("Target Database *");
                                egui::ComboBox::from_id_salt("restore_db_combo")
                                    .selected_text(&modal.restore.database)
                                    .width(260.0)
                                    .show_ui(ui, |ui| {
                                        for db in &modal.available_databases {
                                            ui.selectable_value(
                                                &mut modal.restore.database,
                                                db.clone(),
                                                db,
                                            );
                                        }
                                    });
                                ui.end_row();
                            }

                            ui.label("Format");
                            egui::ComboBox::from_id_salt("restore_fmt_combo")
                                .selected_text(modal.restore.format.label())
                                .width(260.0)
                                .show_ui(ui, |ui| {
                                    for fmt in [
                                        RestoreFormat::Auto,
                                        RestoreFormat::CustomOrTar,
                                        RestoreFormat::PlainSql,
                                    ] {
                                        ui.selectable_value(
                                            &mut modal.restore.format,
                                            fmt,
                                            fmt.label(),
                                        );
                                    }
                                });
                            ui.end_row();

                            ui.label("Backup file *");
                            ui.horizontal(|ui| {
                                ui.add_sized(
                                    [300.0, 24.0],
                                    egui::TextEdit::singleline(&mut modal.restore.file_path)
                                        .hint_text("Select .backup, .dump, .sql, or .tar"),
                                );
                                if ui.button("Browse...").clicked() {
                                    if let Some(path) = rfd::FileDialog::new()
                                        .add_filter(
                                            "PostgreSQL Backup",
                                            &["backup", "dump", "sql", "tar"],
                                        )
                                        .pick_file()
                                    {
                                        modal.restore.file_path = path.display().to_string();
                                        // Suggest DB name from filename if empty
                                        if modal.restore.create_new_db
                                            && modal.restore.new_db_name.trim().is_empty()
                                        {
                                            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                                                modal.restore.new_db_name = stem.to_string();
                                            }
                                        }
                                    }
                                }
                            });
                            ui.end_row();

                            ui.label("Options");
                            ui.vertical(|ui| {
                                if !modal.restore.create_new_db {
                                    ui.checkbox(
                                        &mut modal.restore.clean,
                                        "Clean (DROP) existing objects before restore",
                                    );
                                }
                                ui.checkbox(
                                    &mut modal.restore.no_owner,
                                    "Do not restore Owner / Privileges (--no-owner)",
                                );
                                ui.horizontal(|ui| {
                                    ui.label("Parallel jobs (-j):");
                                    ui.add(egui::Slider::new(&mut modal.restore.jobs, 1..=8));
                                });
                            });
                            ui.end_row();
                        });
                }
            }

            ui.add_space(10.0);
            ui.separator();

            // Output / Log Area
            match &modal.status {
                JobStatus::Idle => {}
                JobStatus::Running => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new("Running process...").color(pal.warning));
                    });
                }
                JobStatus::Done(msg) => {
                    ui.colored_label(pal.success, "Completed!");
                    egui::ScrollArea::vertical()
                        .max_height(180.0)
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            ui.label(RichText::new(msg).monospace().size(11.5));
                        });
                }
                JobStatus::Error(err) => {
                    ui.colored_label(pal.danger, "Process reported errors:");
                    egui::ScrollArea::vertical()
                        .max_height(180.0)
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            ui.label(RichText::new(err).monospace().size(11.5).color(pal.danger));
                        });
                }
            }

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if is_running {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Stop").color(Color32::WHITE))
                                    .fill(pal.danger),
                            )
                            .clicked()
                        {
                            modal.status = JobStatus::Idle;
                            action = Some(BackupRestoreAction::Cancel);
                        }
                    } else {
                        let btn_label = match modal.mode {
                            BackupRestoreMode::Backup => "Backup",
                            BackupRestoreMode::Restore => "Restore",
                        };
                        let can_start = match modal.mode {
                            BackupRestoreMode::Backup => !modal.backup.file_path.trim().is_empty(),
                            BackupRestoreMode::Restore => {
                                !modal.restore.file_path.trim().is_empty()
                                    && (!modal.restore.create_new_db
                                        || !modal.restore.new_db_name.trim().is_empty())
                            }
                        };
                        if ui
                            .add_enabled(
                                can_start,
                                egui::Button::new(RichText::new(btn_label).color(Color32::WHITE))
                                    .fill(pal.accent),
                            )
                            .clicked()
                        {
                            modal.status = JobStatus::Running;
                            action = Some(match modal.mode {
                                BackupRestoreMode::Backup => {
                                    BackupRestoreAction::StartBackup(modal.server_id, modal.backup.clone())
                                }
                                BackupRestoreMode::Restore => {
                                    BackupRestoreAction::StartRestore(modal.server_id, modal.restore.clone())
                                }
                            });
                        }
                    }

                    if ui.button("Close").clicked() {
                        action = Some(BackupRestoreAction::Close);
                    }
                });
            });
        });

    action
}
