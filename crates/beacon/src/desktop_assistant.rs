use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, RichText};
use serde_json::Value;

use crate::assistant::{Connection, Provider, Report};
use crate::desktop::{ALERT, MUTED, panel, primary_button};
use crate::harness::Harness;
use crate::model_tools::Tools;

#[derive(Default)]
pub(crate) struct Panel {
    provider: Option<Provider>,
    address: String,
    key: String,
    model: String,
    pub(crate) models: Vec<String>,
    task: String,
    share_workspace: bool,
    sale_history: Option<PathBuf>,
    fire_sale_scenario: Option<PathBuf>,
    pub(crate) result: Option<Box<Report>>,
    setup_feedback: Option<String>,
}

pub(crate) enum Action {
    SaveKey {
        connection: Connection,
        key: String,
    },
    Models {
        connection: Connection,
        key: Option<String>,
    },
    Run {
        connection: Connection,
        key: Option<String>,
        model: String,
        task: String,
        tools: Tools,
    },
}

impl Panel {
    pub(crate) fn workspace_changed(&mut self) {
        self.share_workspace = false;
        self.sale_history = None;
        self.fire_sale_scenario = None;
        self.result = None;
    }

    fn connection(&self) -> anyhow::Result<Connection> {
        let provider = self
            .provider
            .ok_or_else(|| anyhow::anyhow!("Choose a provider."))?;
        Connection::new(
            provider,
            (provider == Provider::Compatible).then_some(self.address.as_str()),
        )
    }

    pub(crate) fn sidebar(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        ui.label(RichText::new("Model provider").size(18.0).strong());
        ui.add_space(8.0);
        let before = self.provider;
        egui::ComboBox::from_id_salt("assistant-provider")
            .width(ui.available_width() - 8.0)
            .selected_text(self.provider.map_or("Choose a provider", Provider::label))
            .show_ui(ui, |ui| {
                for provider in Provider::ALL {
                    ui.selectable_value(&mut self.provider, Some(provider), provider.label());
                }
            });
        let address_changed = if self.provider == Some(Provider::Compatible) {
            let address = ui.label("API address");
            ui.add(
                egui::TextEdit::singleline(&mut self.address)
                    .hint_text("https://server.example/v1"),
            )
            .labelled_by(address.id)
            .changed()
        } else {
            false
        };
        if self.provider != before || address_changed {
            self.key.clear();
            self.models.clear();
            self.model.clear();
            self.result = None;
        }
        let provider = self.provider?;
        ui.add_space(7.0);
        let key_label = ui.label(if provider == Provider::HuggingFace {
            "Hugging Face token"
        } else {
            "API key"
        });
        ui.add(
            egui::TextEdit::singleline(&mut self.key)
                .password(true)
                .hint_text(if provider == Provider::HuggingFace {
                    "Paste your token"
                } else {
                    "Paste your key"
                }),
        )
        .labelled_by(key_label.id);
        let connection = self.connection().ok();
        let save = ui.add_enabled(
            connection.is_some() && !self.key.trim().is_empty(),
            egui::Button::new("Save key in Keychain"),
        );
        if save.clicked()
            && let Some(connection) = connection.clone()
        {
            return Some(Action::SaveKey {
                connection,
                key: std::mem::take(&mut self.key),
            });
        }
        ui.add_space(9.0);
        let model_label = ui.label("Model name");
        ui.add(egui::TextEdit::singleline(&mut self.model).hint_text("Select or type a model"))
            .labelled_by(model_label.id);
        if !self.models.is_empty() {
            egui::ComboBox::from_id_salt("assistant-model")
                .width(ui.available_width() - 8.0)
                .selected_text("Available models")
                .show_ui(ui, |ui| {
                    for name in &self.models {
                        ui.selectable_value(&mut self.model, name.clone(), name);
                    }
                });
        }
        if ui
            .add_enabled(
                connection.is_some(),
                egui::Button::new("List available models"),
            )
            .clicked()
            && let Some(connection) = connection
        {
            return Some(Action::Models {
                connection,
                key: entered_key(&self.key),
            });
        }
        if provider == Provider::HuggingFace {
            ui.label(RichText::new("Browse models without a token. To run a task, use a token that can make inference requests.").small().color(MUTED));
            ui.hyperlink_to(
                "Hugging Face token guide",
                "https://huggingface.co/docs/hub/en/security-tokens",
            );
        }
        None
    }

    pub(crate) fn workspace(&mut self, ui: &mut egui::Ui, db: &Path) -> Option<Action> {
        ui.heading("Run a model with an assistant");
        ui.label(
            RichText::new("Choose an AI service and ask it to use a BEACON tool, or connect the assistant you already use.")
                .color(MUTED),
        );
        ui.add_space(10.0);
        panel(Color32::WHITE).show(ui, |ui| {
                let task_label = ui.label(RichText::new("What should the assistant calculate?").strong());
                ui.add(
                    egui::TextEdit::multiline(&mut self.task)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY)
                        .hint_text("Compare the three-bank example before and after the revision.")
                        .char_limit(8_000),
                ).labelled_by(task_label.id);
                if self.task.trim().is_empty() && ui.button("Use a sample task").clicked() {
                    self.task = "Compare how much the three sample banks leave unpaid before and after the data revision.".into();
                }
                ui.label(RichText::new("Sample data is available by default.").small().color(MUTED));
                ui.checkbox(
                    &mut self.share_workspace,
                    "Allow access to this workspace's dataset summaries",
                );
                egui::CollapsingHeader::new("Choose files for a price-impact fit").show(ui, |ui| {
                    choose_file(ui, "Choose sale history…", &mut self.sale_history);
                    choose_file(
                        ui,
                        "Choose fire-sale scenario…",
                        &mut self.fire_sale_scenario,
                    );
                });
            });
        let tools = Tools {
            workspace: self.share_workspace.then(|| db.to_path_buf()),
            sale_history: self.sale_history.clone(),
            fire_sale_scenario: self.fire_sale_scenario.clone(),
        };
        let connection = self.connection().ok();
        if let Some(connection) = &connection {
            let destination = if self.provider == Some(Provider::HuggingFace) {
                "Hugging Face and the provider serving your selected model"
            } else {
                connection.destination()
            };
            ui.label(
                RichText::new(format!(
                    "Sends your task and tool summaries to {}.",
                    destination
                ))
                .small()
                .color(MUTED),
            );
        }
        let missing = if self.provider.is_none() {
            Some("Choose a model provider to get started.")
        } else if connection.is_none() {
            Some("Enter a valid API address, including the version path if your provider needs it.")
        } else if self.model.trim().is_empty() {
            Some("Choose a model from the list or enter its name.")
        } else if self.task.trim().is_empty() {
            Some("Enter a task or use the sample.")
        } else {
            None
        };
        if let Some(message) = missing {
            ui.label(RichText::new(message).color(MUTED));
        }
        if ui
            .add_enabled(missing.is_none(), primary_button("Run task"))
            .clicked()
            && let Some(connection) = connection
        {
            self.result = None;
            return Some(Action::Run {
                connection,
                key: entered_key(&self.key),
                model: self.model.trim().to_owned(),
                task: self.task.clone(),
                tools,
            });
        }
        if let Some(report) = &self.result {
            show_report(ui, report);
        }
        ui.add_space(13.0);
        egui::CollapsingHeader::new("Connect a command-line assistant (MCP)").show(ui, |ui| {
            ui.label("Copy setup for the assistant you already use. The connection can run BEACON tools with the data choices above.");
            ui.horizontal_wrapped(|ui| {
                for client in Harness::ALL {
                    if ui.button(format!("Copy {} setup", client.label())).clicked() {
                        match std::env::current_exe()
                            .map_err(anyhow::Error::from)
                            .and_then(|binary| client.setup(&binary, &tools))
                        {
                            Ok(setup) => {
                                ui.ctx().copy_text(setup.text);
                                self.setup_feedback = Some(format!("Copied {} setup. {}", setup.client, setup.instructions));
                            }
                            Err(error) => self.setup_feedback = Some(error.to_string()),
                        }
                    }
                }
            });
            if let Some(feedback) = &self.setup_feedback {
                ui.label(RichText::new(feedback).small().color(MUTED));
            }
        });
        None
    }
}

fn show_report(ui: &mut egui::Ui, report: &Report) {
    ui.add_space(10.0);
    ui.label(RichText::new(format!("{} · {}", report.provider, report.model)).color(MUTED));
    ui.label(&report.answer);
    if report.tool_calls.is_empty() {
        ui.label(RichText::new("The provider returned a text response.").color(MUTED));
    }
    for (index, call) in report.tool_calls.iter().enumerate() {
        ui.push_id(index, |ui| {
            let label = match call.name.as_str() {
                "list_datasets" => "List datasets",
                "inspect_cutoff" => "Check what was known",
                "run_clearing" => "Run clearing",
                "fit_sale_impact" => "Fit price impact",
                "run_fitted_fire_sale" => "Run forced sales with the fit",
                _ => "Unknown tool",
            };
            egui::CollapsingHeader::new(label).show(ui, |ui| {
                if let Some(error) = call.output.get("error").and_then(Value::as_str) {
                    ui.colored_label(ALERT, error);
                } else if let Ok(details) = serde_json::to_string_pretty(&call.output) {
                    ui.monospace(details);
                }
            });
        });
    }
}

fn choose_file(ui: &mut egui::Ui, label: &str, selected: &mut Option<PathBuf>) {
    ui.horizontal(|ui| {
        if ui.button(label).clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("JSON", &["json"])
                .pick_file()
        {
            *selected = Some(path);
        }
        if let Some(path) = selected {
            if let Some(name) = path.file_name() {
                ui.label(name.to_string_lossy());
            }
            if ui.small_button("Clear").clicked() {
                *selected = None;
            }
        }
    });
}

fn entered_key(key: &str) -> Option<String> {
    let key = key.trim();
    (!key.is_empty()).then(|| key.to_owned())
}
