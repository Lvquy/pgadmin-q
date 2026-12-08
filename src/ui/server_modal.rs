use crate::models::server::{AuthMethod, ServerConfig, ServerSecrets, SshAuthMethod, SslMode};
use crate::ui::theme::Palette;
use eframe::egui::{self, Color32, RichText};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerModalTab {
    General,
    Connection,
    SshTunnel,
    Advanced,
}

#[derive(Debug, Clone)]
pub enum TestConnectionState {
    Idle,
    Testing,
    Success(String),
    Error(String),
}

pub struct ServerModalState {
    pub open: bool,
    pub is_new: bool,
    pub active_tab: ServerModalTab,
    pub draft: ServerConfig,
    pub original: ServerConfig,
    pub secrets: ServerSecrets,
    pub original_secrets: ServerSecrets,
    pub show_db_password: bool,
    pub show_ssh_secret: bool,
    pub test_state: TestConnectionState,
    pub validation_error: Option<String>,
}

impl ServerModalState {
    pub fn new_server() -> Self {
        let draft = ServerConfig::default();
        let secrets = ServerSecrets::default();
        Self {
            open: true,
            is_new: true,
            active_tab: ServerModalTab::General,
            original: draft.clone(),
            draft,
            original_secrets: secrets.clone(),
            secrets,
            show_db_password: false,
            show_ssh_secret: false,
            test_state: TestConnectionState::Idle,
            validation_error: None,
        }
    }

    pub fn edit_server(cfg: ServerConfig, secrets: ServerSecrets) -> Self {
        Self {
            open: true,
            is_new: false,
            active_tab: ServerModalTab::General,
            original: cfg.clone(),
            draft: cfg,
            original_secrets: secrets.clone(),
            secrets,
            show_db_password: false,
            show_ssh_secret: false,
            test_state: TestConnectionState::Idle,
            validation_error: None,
        }
    }
}

pub enum ServerModalAction {
    Save(ServerConfig, ServerSecrets, bool),
    TestConnection(ServerConfig, ServerSecrets),
    CancelTestConnection,
    Close,
}

pub fn render_server_modal(
    ctx: &egui::Context,
    modal: &mut ServerModalState,
    pal: &Palette,
) -> Option<ServerModalAction> {
    if !modal.open {
        return None;
    }

    let mut action = None;
    let title = if modal.is_new {
        "Register - Server".to_string()
    } else if modal.draft.name.is_empty() {
        "Server Properties".to_string()
    } else {
        modal.draft.name.clone()
    };

    egui::Window::new(title)
        .collapsible(false)
        .resizable(true)
        .default_width(600.0)
        .default_height(460.0)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            // Top Tab Bar (pgAdmin 4 style)
            ui.horizontal(|ui| {
                for (tab, label) in [
                    (ServerModalTab::General, "General"),
                    (ServerModalTab::Connection, "Connection"),
                    (ServerModalTab::SshTunnel, "SSH Tunnel"),
                    (ServerModalTab::Advanced, "Advanced"),
                ] {
                    let selected = modal.active_tab == tab;
                    let text = if selected {
                        RichText::new(label).strong().color(pal.accent)
                    } else {
                        RichText::new(label).color(pal.text_primary)
                    };
                    if ui.selectable_label(selected, text).clicked() {
                        modal.active_tab = tab;
                    }
                }
            });
            ui.separator();
            ui.add_space(6.0);

            egui::ScrollArea::vertical()
                .max_height(330.0)
                .show(ui, |ui| match modal.active_tab {
                    ServerModalTab::General => render_general_tab(ui, modal),
                    ServerModalTab::Connection => render_connection_tab(ui, modal),
                    ServerModalTab::SshTunnel => render_ssh_tab(ui, modal),
                    ServerModalTab::Advanced => render_advanced_tab(ui, modal),
                });

            ui.add_space(8.0);

            // Validation / Test Connection Feedback
            if let Some(err) = &modal.validation_error {
                ui.colored_label(pal.danger, format!("⚠ {err}"));
            }
            match &modal.test_state {
                TestConnectionState::Idle => {}
                TestConnectionState::Testing => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new("Testing connection...").color(pal.warning));
                    });
                }
                TestConnectionState::Success(msg) => {
                    ui.colored_label(pal.success, format!("✔ {msg}"));
                }
                TestConnectionState::Error(err) => {
                    ui.colored_label(pal.danger, format!("✖ {err}"));
                }
            }

            ui.separator();
            ui.horizontal(|ui| {
                let is_testing = matches!(modal.test_state, TestConnectionState::Testing);
                if is_testing {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Stop Test").color(Color32::WHITE))
                                .fill(pal.danger),
                        )
                        .clicked()
                    {
                        modal.test_state = TestConnectionState::Idle;
                        action = Some(ServerModalAction::CancelTestConnection);
                    }
                } else if ui.button("Test Connection").clicked() {
                    if let Err(err) = validate_draft(&modal.draft) {
                        modal.validation_error = Some(err);
                    } else {
                        modal.validation_error = None;
                        modal.test_state = TestConnectionState::Testing;
                        action = Some(ServerModalAction::TestConnection(
                            modal.draft.clone(),
                            modal.secrets.clone(),
                        ));
                    }
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("💾 Save").color(Color32::WHITE))
                                .fill(pal.accent),
                        )
                        .clicked()
                    {
                        if let Err(err) = validate_draft(&modal.draft) {
                            modal.validation_error = Some(err);
                        } else {
                            modal.validation_error = None;
                            action = Some(ServerModalAction::Save(
                                modal.draft.clone(),
                                modal.secrets.clone(),
                                modal.is_new,
                            ));
                        }
                    }

                    if ui.button("↺ Reset").clicked() {
                        modal.draft = modal.original.clone();
                        modal.secrets = modal.original_secrets.clone();
                        modal.validation_error = None;
                        modal.test_state = TestConnectionState::Idle;
                    }

                    if ui.button("✖ Close").clicked() {
                        action = Some(ServerModalAction::Close);
                    }
                });
            });
        });

    action
}

fn validate_draft(draft: &ServerConfig) -> Result<(), String> {
    if draft.name.trim().is_empty() {
        return Err("Server Name is required (General tab).".to_string());
    }
    if draft.host.trim().is_empty() {
        return Err("Host name/address is required (Connection tab).".to_string());
    }
    if draft.username.trim().is_empty() {
        return Err("Username is required (Connection tab).".to_string());
    }
    if draft.ssh.enabled {
        if draft.ssh.host.trim().is_empty() {
            return Err("SSH Tunnel host is required (SSH Tunnel tab).".to_string());
        }
        if draft.ssh.username.trim().is_empty() {
            return Err("SSH Username is required (SSH Tunnel tab).".to_string());
        }
    }
    Ok(())
}

fn render_general_tab(ui: &mut egui::Ui, modal: &mut ServerModalState) {
    egui::Grid::new("server_modal_general")
        .num_columns(2)
        .spacing([18.0, 10.0])
        .show(ui, |ui| {
            ui.label("Name *");
            ui.add_sized(
                [380.0, 24.0],
                egui::TextEdit::singleline(&mut modal.draft.name).hint_text("e.g. local, production-db"),
            );
            ui.end_row();

            ui.label("Server group");
            ui.add_sized(
                [380.0, 24.0],
                egui::TextEdit::singleline(&mut modal.draft.group),
            );
            ui.end_row();

            ui.label("Color tag");
            ui.horizontal(|ui| {
                let mut has_color = modal.draft.color_tag.is_some();
                if ui.checkbox(&mut has_color, "Enable badge color").changed() {
                    modal.draft.color_tag = if has_color { Some([51, 103, 145]) } else { None };
                }
                if let Some(rgb) = &mut modal.draft.color_tag {
                    ui.color_edit_button_srgb(rgb);
                }
            });
            ui.end_row();

            ui.label("Comments");
            ui.add_sized(
                [380.0, 90.0],
                egui::TextEdit::multiline(&mut modal.draft.comments),
            );
            ui.end_row();
        });
}

fn render_connection_tab(ui: &mut egui::Ui, modal: &mut ServerModalState) {
    egui::Grid::new("server_modal_connection")
        .num_columns(2)
        .spacing([18.0, 10.0])
        .show(ui, |ui| {
            ui.label("Host name / address *");
            ui.add_sized(
                [380.0, 24.0],
                egui::TextEdit::singleline(&mut modal.draft.host).hint_text("127.0.0.1 or db.example.com"),
            );
            ui.end_row();

            ui.label("Port *");
            let mut port_str = modal.draft.port.to_string();
            if ui
                .add_sized([120.0, 24.0], egui::TextEdit::singleline(&mut port_str))
                .changed()
            {
                if let Ok(p) = port_str.trim().parse::<u16>() {
                    modal.draft.port = p;
                }
            }
            ui.end_row();

            ui.label("Maintenance database");
            ui.add_sized(
                [380.0, 24.0],
                egui::TextEdit::singleline(&mut modal.draft.database).hint_text("postgres"),
            );
            ui.end_row();

            ui.label("Username *");
            ui.add_sized(
                [380.0, 24.0],
                egui::TextEdit::singleline(&mut modal.draft.username).hint_text("postgres"),
            );
            ui.end_row();

            ui.label("Authentication");
            egui::ComboBox::from_id_salt("auth_method_combo")
                .selected_text(modal.draft.auth_method.label())
                .width(240.0)
                .show_ui(ui, |ui| {
                    for method in [AuthMethod::Password, AuthMethod::Trust, AuthMethod::SslCert] {
                        ui.selectable_value(&mut modal.draft.auth_method, method, method.label());
                    }
                });
            ui.end_row();

            if modal.draft.auth_method == AuthMethod::Password {
                ui.label("Password");
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [320.0, 24.0],
                        egui::TextEdit::singleline(&mut modal.secrets.db_password)
                            .password(!modal.show_db_password),
                    );
                    if ui
                        .button(if modal.show_db_password { "Hide" } else { "Show" })
                        .clicked()
                    {
                        modal.show_db_password = !modal.show_db_password;
                    }
                });
                ui.end_row();

                ui.label("Save password");
                ui.checkbox(&mut modal.draft.save_password, "Store in macOS Keychain");
                ui.end_row();
            }

            ui.label("SSL mode");
            egui::ComboBox::from_id_salt("ssl_mode_combo")
                .selected_text(modal.draft.ssl_mode.label())
                .width(240.0)
                .show_ui(ui, |ui| {
                    for mode in SslMode::ALL {
                        ui.selectable_value(&mut modal.draft.ssl_mode, mode, mode.label());
                    }
                });
            ui.end_row();

            if modal.draft.auth_method == AuthMethod::SslCert
                || matches!(modal.draft.ssl_mode, SslMode::VerifyCa | SslMode::VerifyFull)
            {
                ui.label("Root CA cert");
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [310.0, 24.0],
                        egui::TextEdit::singleline(&mut modal.draft.ssl_root_cert),
                    );
                    if ui.button("📁").clicked() {
                        if let Some(path) = rfd::FileDialog::new().pick_file() {
                            modal.draft.ssl_root_cert = path.display().to_string();
                        }
                    }
                });
                ui.end_row();

                ui.label("Client cert");
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [310.0, 24.0],
                        egui::TextEdit::singleline(&mut modal.draft.ssl_cert),
                    );
                    if ui.button("📁").clicked() {
                        if let Some(path) = rfd::FileDialog::new().pick_file() {
                            modal.draft.ssl_cert = path.display().to_string();
                        }
                    }
                });
                ui.end_row();

                ui.label("Client key");
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [310.0, 24.0],
                        egui::TextEdit::singleline(&mut modal.draft.ssl_key),
                    );
                    if ui.button("📁").clicked() {
                        if let Some(path) = rfd::FileDialog::new().pick_file() {
                            modal.draft.ssl_key = path.display().to_string();
                        }
                    }
                });
                ui.end_row();
            }
        });
}

fn render_ssh_tab(ui: &mut egui::Ui, modal: &mut ServerModalState) {
    egui::Grid::new("server_modal_ssh")
        .num_columns(2)
        .spacing([18.0, 10.0])
        .show(ui, |ui| {
            ui.label("Use SSH tunneling");
            ui.checkbox(&mut modal.draft.ssh.enabled, "Enable SSH Tunnel");
            ui.end_row();

            ui.add_enabled_ui(modal.draft.ssh.enabled, |ui| {
                ui.label("Tunnel host *");
            });
            ui.add_enabled(
                modal.draft.ssh.enabled,
                egui::TextEdit::singleline(&mut modal.draft.ssh.host)
                    .desired_width(380.0)
                    .hint_text("bastion.example.com"),
            );
            ui.end_row();

            ui.add_enabled_ui(modal.draft.ssh.enabled, |ui| {
                ui.label("Tunnel port");
            });
            let mut port_str = modal.draft.ssh.port.to_string();
            if ui
                .add_enabled(
                    modal.draft.ssh.enabled,
                    egui::TextEdit::singleline(&mut port_str).desired_width(120.0),
                )
                .changed()
            {
                if let Ok(p) = port_str.trim().parse::<u16>() {
                    modal.draft.ssh.port = p;
                }
            }
            ui.end_row();

            ui.add_enabled_ui(modal.draft.ssh.enabled, |ui| {
                ui.label("Username *");
            });
            ui.add_enabled(
                modal.draft.ssh.enabled,
                egui::TextEdit::singleline(&mut modal.draft.ssh.username)
                    .desired_width(380.0)
                    .hint_text("ubuntu / root"),
            );
            ui.end_row();

            ui.add_enabled_ui(modal.draft.ssh.enabled, |ui| {
                ui.label("Authentication");
            });
            ui.add_enabled_ui(modal.draft.ssh.enabled, |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(
                        &mut modal.draft.ssh.auth_method,
                        SshAuthMethod::Password,
                        "Password",
                    );
                    ui.selectable_value(
                        &mut modal.draft.ssh.auth_method,
                        SshAuthMethod::IdentityFile,
                        "Identity file",
                    );
                });
            });
            ui.end_row();

            if modal.draft.ssh.auth_method == SshAuthMethod::IdentityFile {
                ui.add_enabled_ui(modal.draft.ssh.enabled, |ui| {
                    ui.label("Identity file");
                });
                ui.add_enabled_ui(modal.draft.ssh.enabled, |ui| {
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [310.0, 24.0],
                            egui::TextEdit::singleline(&mut modal.draft.ssh.identity_file)
                                .hint_text("~/.ssh/id_ed25519"),
                        );
                        if ui.button("📁").clicked() {
                            if let Some(path) = rfd::FileDialog::new().pick_file() {
                                modal.draft.ssh.identity_file = path.display().to_string();
                            }
                        }
                    });
                });
                ui.end_row();
            }

            let secret_label = if modal.draft.ssh.auth_method == SshAuthMethod::Password {
                "SSH Password"
            } else {
                "Key Passphrase (optional)"
            };
            ui.add_enabled_ui(modal.draft.ssh.enabled, |ui| {
                ui.label(secret_label);
            });
            ui.add_enabled_ui(modal.draft.ssh.enabled, |ui| {
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [320.0, 24.0],
                        egui::TextEdit::singleline(&mut modal.secrets.ssh_secret)
                            .password(!modal.show_ssh_secret),
                    );
                    if ui
                        .button(if modal.show_ssh_secret { "Hide" } else { "Show" })
                        .clicked()
                    {
                        modal.show_ssh_secret = !modal.show_ssh_secret;
                    }
                });
            });
            ui.end_row();

            ui.add_enabled_ui(modal.draft.ssh.enabled, |ui| {
                ui.label("Save SSH secret");
            });
            ui.add_enabled_ui(modal.draft.ssh.enabled, |ui| {
                ui.checkbox(&mut modal.draft.ssh.save_secret, "Store in macOS Keychain");
            });
            ui.end_row();

            ui.add_enabled_ui(modal.draft.ssh.enabled, |ui| {
                ui.label("Keep alive (seconds)");
            });
            let mut ka_str = modal.draft.ssh.keep_alive_secs.to_string();
            if ui
                .add_enabled(
                    modal.draft.ssh.enabled,
                    egui::TextEdit::singleline(&mut ka_str).desired_width(120.0),
                )
                .changed()
            {
                if let Ok(k) = ka_str.trim().parse::<u64>() {
                    modal.draft.ssh.keep_alive_secs = k;
                }
            }
            ui.end_row();
        });
}

fn render_advanced_tab(ui: &mut egui::Ui, modal: &mut ServerModalState) {
    egui::Grid::new("server_modal_advanced")
        .num_columns(2)
        .spacing([18.0, 10.0])
        .show(ui, |ui| {
            ui.label("Connection timeout (seconds)");
            let mut to_str = modal.draft.connect_timeout_secs.to_string();
            if ui
                .add_sized([120.0, 24.0], egui::TextEdit::singleline(&mut to_str))
                .changed()
            {
                if let Ok(t) = to_str.trim().parse::<u64>() {
                    modal.draft.connect_timeout_secs = t;
                }
            }
            ui.end_row();

            ui.label("System schemas");
            ui.checkbox(
                &mut modal.draft.show_system_schemas,
                "Show pg_catalog and information_schema",
            );
            ui.end_row();
        });
}
