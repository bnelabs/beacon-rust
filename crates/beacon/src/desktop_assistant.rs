use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, RichText};
use serde_json::Value;

use crate::assistant::{AvailableModel, Connection, Provider, Report};
use crate::desktop::{ALERT, MUTED, panel, primary_button};
use crate::harness::Harness;
use crate::model_tools::{MonitoringScope, Tools};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum MonitoringAccess {
    #[default]
    None,
    Read,
    Manage,
}

impl MonitoringAccess {
    fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Read => "Read monitoring",
            Self::Manage => "Refresh and change rules",
        }
    }
}

#[derive(Default)]
pub(crate) struct Panel {
    provider: Option<Provider>,
    address: String,
    key: String,
    model: String,
    pub(crate) models: Vec<AvailableModel>,
    catalogue_search: String,
    task: String,
    share_workspace: bool,
    monitoring_access: MonitoringAccess,
    sale_history: Option<PathBuf>,
    fire_sale_scenario: Option<PathBuf>,
    portfolio_file: Option<PathBuf>,
    scenario_case: Option<PathBuf>,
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
        tools: Box<Tools>,
    },
}

impl Panel {
    pub(crate) fn workspace_changed(&mut self) {
        self.share_workspace = false;
        self.monitoring_access = MonitoringAccess::None;
        self.setup_feedback = None;
        self.sale_history = None;
        self.fire_sale_scenario = None;
        self.portfolio_file = None;
        self.scenario_case = None;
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

    pub(crate) fn choose_provider(&mut self, provider: Provider) {
        if self.provider != Some(provider) {
            self.provider = Some(provider);
            self.reset_model();
        }
    }

    fn reset_model(&mut self) {
        self.key.clear();
        self.models.clear();
        self.catalogue_search.clear();
        self.model.clear();
        self.result = None;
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
            self.reset_model();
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
        if provider == Provider::HuggingFace {
            ui.hyperlink_to(
                "Get a Hugging Face token",
                "https://huggingface.co/settings/tokens",
            );
            return None;
        }
        if !self.models.is_empty() {
            egui::ComboBox::from_id_salt("assistant-model")
                .width(ui.available_width() - 8.0)
                .selected_text("Available models")
                .show_ui(ui, |ui| {
                    for model in &self.models {
                        ui.selectable_value(&mut self.model, model.id.clone(), &model.id);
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
        None
    }

    fn hugging_face_models(&mut self, ui: &mut egui::Ui) -> bool {
        panel(Color32::WHITE)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new("Hugging Face models").size(18.0).strong());
                ui.label("Browse models that can call BEACON tools. Running a task requires your own token with inference access.");
                let refresh = ui.button(if self.models.is_empty() {
                    "Load public model list"
                } else {
                    "Refresh model list"
                });
                if self.models.is_empty() {
                    return refresh.clicked();
                }

                ui.add_space(4.0);
                let filter = ui.label("Find a model");
                ui.add(egui::TextEdit::singleline(&mut self.catalogue_search).hint_text("Filter by name"))
                    .labelled_by(filter.id);
                let query = self.catalogue_search.trim().to_ascii_lowercase();
                let base = self.model.trim().split(':').next().unwrap_or_default();
                let mut choice = self.models.iter().find(|model| model.id == base)
                    .map(|model| model.id.as_str());
                let current_choice = choice;
                egui::ComboBox::from_id_salt("hugging-face-model")
                    .width(ui.available_width().min(420.0))
                    .height(220.0)
                    .selected_text(choice.unwrap_or("Choose a Hugging Face model"))
                    .show_ui(ui, |ui| {
                        let mut found = false;
                        for model in &self.models {
                            if model.id.to_ascii_lowercase().contains(&query) {
                                found = true;
                                ui.selectable_value(&mut choice, Some(model.id.as_str()), &model.id);
                            }
                        }
                        if !found {
                            ui.label("No matching models.");
                        }
                    });

                if choice != current_choice {
                    self.model = choice.unwrap_or_default().to_owned();
                }
                let (base, suffix) = self.model.trim().split_once(':').unwrap_or((self.model.trim(), ""));
                if let Some(model) = self.models.iter().find(|model| model.id == base) {
                    let mut provider = suffix;
                    ui.horizontal_wrapped(|ui| {
                        let label = ui.label("Serving provider");
                        egui::ComboBox::from_id_salt("hugging-face-serving-provider")
                            .selected_text(if provider.is_empty() { "Automatic" } else { provider })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut provider, "", "Automatic");
                                for route in &model.serving_providers {
                                    ui.selectable_value(&mut provider, route.name.as_str(), &route.name);
                                }
                            }).response.labelled_by(label.id);
                        if let Some(tokens) = model.serving_providers.iter()
                            .find(|route| route.name == provider)
                            .and_then(|route| route.context_tokens)
                        {
                            ui.label(RichText::new(format!("Context limit {tokens} tokens")).small().color(MUTED));
                        }
                    });
                    if let Some(url) = &model.card_url {
                        ui.hyperlink_to("Read the model card on Hugging Face", url);
                    }
                    if provider != suffix {
                        self.model = if provider.is_empty() {
                            model.id.clone()
                        } else {
                            format!("{}:{provider}", model.id)
                        };
                    }
                }
                refresh.clicked()
            })
            .inner
    }

    pub(crate) fn workspace(&mut self, ui: &mut egui::Ui, db: &Path) -> Option<Action> {
        ui.heading("Run a model with an assistant");
        ui.label(
            RichText::new("Choose an AI service and ask it to use a BEACON tool, or connect the assistant you already use.")
                .color(MUTED),
        );
        ui.add_space(10.0);
        if self.provider == Some(Provider::HuggingFace) {
            if self.hugging_face_models(ui)
                && let Ok(connection) = self.connection()
            {
                return Some(Action::Models {
                    connection,
                    key: None,
                });
            }
            ui.add_space(10.0);
        }
        panel(Color32::WHITE).show(ui, |ui| {
                let task_label = ui.label(RichText::new("What should the assistant calculate?").strong());
                ui.add(
                    egui::TextEdit::multiline(&mut self.task)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY)
                        .hint_text("Compare the March 2023 baseline with the France funding freeze.")
                        .char_limit(8_000),
                ).labelled_by(task_label.id);
                if self.task.trim().is_empty() && ui.button("Use a sample task").clicked() {
                    self.task = "Run the public March 2023 study twice, once with the baseline and once with FR=0. Report how much was unpaid and explain the assumed outside cash.".into();
                }
                ui.label(RichText::new("Sample data is available by default.").small().color(MUTED));
                ui.checkbox(
                    &mut self.share_workspace,
                    "Allow access to this workspace's dataset summaries",
                );
                egui::CollapsingHeader::new("Choose files for calculations").show(ui, |ui| {
                    choose_file(ui, "Choose sale history…", &mut self.sale_history);
                    choose_file(
                        ui,
                        "Choose fire-sale scenario…",
                        &mut self.fire_sale_scenario,
                    );
                    choose_file(ui, "Choose portfolio file…", &mut self.portfolio_file);
                    choose_file(ui, "Choose scenario case…", &mut self.scenario_case);
                });
            });
        let tools = Tools {
            workspace: self.share_workspace.then(|| db.to_path_buf()),
            sale_history: self.sale_history.clone(),
            fire_sale_scenario: self.fire_sale_scenario.clone(),
            portfolio_file: self.portfolio_file.clone(),
            scenario_case: self.scenario_case.clone(),
            monitoring: None,
            ..Tools::default()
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
                tools: Box::new(tools),
            });
        }
        if let Some(report) = &self.result {
            show_report(ui, report);
        }
        ui.add_space(13.0);
        egui::CollapsingHeader::new("Connect a command-line assistant (MCP)").show(ui, |ui| {
            ui.label("Copy setup for your signed-in assistant. BEACON uses its local tool connection. Leave the API key blank for this setup.");
            let previous = self.monitoring_access;
            let label = ui.label("Monitoring access");
            egui::ComboBox::from_id_salt("assistant-monitoring-access")
                .selected_text(self.monitoring_access.label())
                .show_ui(ui, |ui| {
                    for access in [MonitoringAccess::None, MonitoringAccess::Read, MonitoringAccess::Manage] {
                        ui.selectable_value(&mut self.monitoring_access, access, access.label());
                    }
                })
                .response
                .labelled_by(label.id);
            if self.monitoring_access != previous {
                self.setup_feedback = None;
            }
            if self.monitoring_access == MonitoringAccess::Manage {
                ui.label(RichText::new("Allows the assistant to refresh official feeds and change schedules or alert thresholds in this workspace.").small().color(MUTED));
            }
            let mut local_tools = tools.clone();
            local_tools.monitoring = (self.monitoring_access != MonitoringAccess::None).then(|| MonitoringScope {
                workspace: db.to_path_buf(),
                allow_changes: self.monitoring_access == MonitoringAccess::Manage,
            });
            ui.horizontal_wrapped(|ui| {
                for client in Harness::ALL {
                    if ui.button(format!("Copy {} setup", client.label())).clicked() {
                        match std::env::current_exe()
                            .map_err(anyhow::Error::from)
                            .and_then(|binary| client.setup(&binary, &local_tools))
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
                "describe_models" => "Read model cards",
                "fit_sale_impact" => "Fit price impact",
                "run_fitted_fire_sale" => "Run forced sales with the fit",
                "run_portfolio_overlap" => "Compare portfolio holdings",
                "fit_forecast_study" => "Run the three-indicator forecast study",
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
