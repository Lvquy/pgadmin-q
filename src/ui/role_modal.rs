use crate::ui::theme::Palette;
use eframe::egui::{self, Color32, RichText};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoleModalMode {
    ChangePassword,
    CreateRole,
}

#[derive(Debug, Clone)]
pub enum RoleModalStatus {
    Idle,
    Running,
    Success(String),
    Error(String),
}

pub struct RoleModalState {
    pub open: bool,
    pub mode: RoleModalMode,
    pub server_id: Uuid,
    pub server_name: String,
    pub available_roles: Vec<String>,
    pub role_name: String,
    pub new_password: String,
    pub confirm_password: String,
    pub show_password: bool,
    pub is_superuser: bool,
    pub update_saved_conn_pw: bool,
    pub status: RoleModalStatus,
}

impl RoleModalState {
    pub fn change_password(
        server_id: Uuid,
        server_name: String,
        role_name: String,
        available_roles: Vec<String>,
        matches_conn_user: bool,
    ) -> Self {
        Self {
            open: true,
            mode: RoleModalMode::ChangePassword,
            server_id,
            server_name,
            available_roles,
            role_name,
            new_password: String::new(),
            confirm_password: String::new(),
            show_password: false,
            is_superuser: false,
            update_saved_conn_pw: matches_conn_user,
            status: RoleModalStatus::Idle,
        }
    }

    pub fn create_role(server_id: Uuid, server_name: String) -> Self {
        Self {
            open: true,
            mode: RoleModalMode::CreateRole,
            server_id,
            server_name,
            available_roles: Vec::new(),
            role_name: String::new(),
            new_password: String::new(),
            confirm_password: String::new(),
            show_password: false,
            is_superuser: false,
            update_saved_conn_pw: false,
            status: RoleModalStatus::Idle,
        }
    }
}

pub enum RoleModalAction {
    SubmitChangePassword {
        server_id: Uuid,
        role_name: String,
        new_password: String,
        update_saved_conn_pw: bool,
    },
    SubmitCreateRole {
        server_id: Uuid,
        role_name: String,
        password: String,
        is_superuser: bool,
    },
    Close,
}

pub fn render_role_modal(
    ctx: &egui::Context,
    modal: &mut RoleModalState,
    pal: &Palette,
) -> Option<RoleModalAction> {
    if !modal.open {
        return None;
    }

    let mut action = None;
    let title = match modal.mode {
        RoleModalMode::ChangePassword => format!("Change / Reset Password - {}", modal.server_name),
        RoleModalMode::CreateRole => format!("Create User / Role - {}", modal.server_name),
    };

    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .default_width(460.0)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            let is_running = matches!(modal.status, RoleModalStatus::Running);

            egui::Grid::new("role_modal_grid")
                .num_columns(2)
                .spacing([16.0, 10.0])
                .show(ui, |ui| {
                    match modal.mode {
                        RoleModalMode::ChangePassword => {
                            ui.label("User / Role *");
                            if modal.available_roles.is_empty() {
                                ui.add_sized(
                                    [260.0, 24.0],
                                    egui::TextEdit::singleline(&mut modal.role_name),
                                );
                            } else {
                                egui::ComboBox::from_id_salt("role_select_combo")
                                    .selected_text(&modal.role_name)
                                    .width(260.0)
                                    .show_ui(ui, |ui| {
                                        for r in &modal.available_roles {
                                            ui.selectable_value(&mut modal.role_name, r.clone(), r);
                                        }
                                    });
                            }
                            ui.end_row();
                        }
                        RoleModalMode::CreateRole => {
                            ui.label("Username *");
                            ui.add_sized(
                                [260.0, 24.0],
                                egui::TextEdit::singleline(&mut modal.role_name)
                                    .hint_text("e.g. app_user"),
                            );
                            ui.end_row();
                        }
                    }

                    ui.label("New Password");
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [200.0, 24.0],
                            egui::TextEdit::singleline(&mut modal.new_password)
                                .password(!modal.show_password)
                                .hint_text("Leave empty for NULL"),
                        );
                        if ui
                            .button(if modal.show_password { "Hide" } else { "Show" })
                            .clicked()
                        {
                            modal.show_password = !modal.show_password;
                        }
                    });
                    ui.end_row();

                    ui.label("Confirm Password");
                    ui.add_sized(
                        [200.0, 24.0],
                        egui::TextEdit::singleline(&mut modal.confirm_password)
                            .password(!modal.show_password),
                    );
                    ui.end_row();

                    if modal.mode == RoleModalMode::ChangePassword {
                        ui.label("Sync Connection");
                        ui.checkbox(
                            &mut modal.update_saved_conn_pw,
                            "Update saved password for this server",
                        );
                        ui.end_row();
                    } else {
                        ui.label("Privileges");
                        ui.checkbox(&mut modal.is_superuser, "Superuser");
                        ui.end_row();
                    }
                });

            ui.add_space(10.0);

            match &modal.status {
                RoleModalStatus::Idle => {}
                RoleModalStatus::Running => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new("Applying changes...").color(pal.warning));
                    });
                }
                RoleModalStatus::Success(msg) => {
                    ui.colored_label(pal.success, msg);
                }
                RoleModalStatus::Error(err) => {
                    ui.colored_label(pal.danger, err);
                }
            }

            ui.separator();
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let btn_lbl = match modal.mode {
                        RoleModalMode::ChangePassword => "Save Password",
                        RoleModalMode::CreateRole => "Create User",
                    };
                    if ui
                        .add_enabled(
                            !is_running && !modal.role_name.trim().is_empty(),
                            egui::Button::new(RichText::new(btn_lbl).color(Color32::WHITE))
                                .fill(pal.accent),
                        )
                        .clicked()
                    {
                        if modal.new_password != modal.confirm_password {
                            modal.status =
                                RoleModalStatus::Error("Passwords do not match.".to_string());
                        } else {
                            modal.status = RoleModalStatus::Running;
                            action = Some(match modal.mode {
                                RoleModalMode::ChangePassword => {
                                    RoleModalAction::SubmitChangePassword {
                                        server_id: modal.server_id,
                                        role_name: modal.role_name.trim().to_string(),
                                        new_password: modal.new_password.clone(),
                                        update_saved_conn_pw: modal.update_saved_conn_pw,
                                    }
                                }
                                RoleModalMode::CreateRole => RoleModalAction::SubmitCreateRole {
                                    server_id: modal.server_id,
                                    role_name: modal.role_name.trim().to_string(),
                                    password: modal.new_password.clone(),
                                    is_superuser: modal.is_superuser,
                                },
                            });
                        }
                    }

                    if ui.button("Close").clicked() {
                        action = Some(RoleModalAction::Close);
                    }
                });
            });
        });

    action
}
