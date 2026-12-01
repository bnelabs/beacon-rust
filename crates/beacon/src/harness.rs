use std::path::Path;

use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::json;

use crate::model_tools::Tools;

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum Harness {
    Codex,
    #[value(alias = "agy")]
    Antigravity,
    #[value(alias = "claude")]
    ClaudeCode,
    #[value(name = "opencode")]
    OpenCode,
}

#[derive(Serialize)]
pub(crate) struct Setup {
    pub client: &'static str,
    pub format: &'static str,
    pub instructions: &'static str,
    pub text: String,
}

impl Harness {
    #[cfg(target_os = "macos")]
    pub(crate) const ALL: [Self; 4] = [
        Self::Codex,
        Self::Antigravity,
        Self::ClaudeCode,
        Self::OpenCode,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Antigravity => "Antigravity CLI",
            Self::ClaudeCode => "Claude Code",
            Self::OpenCode => "OpenCode",
        }
    }

    pub(crate) fn setup(self, binary: &Path, tools: &Tools) -> Result<Setup> {
        let (binary, args) = mcp_command(binary, tools)?;

        let (format, instructions, text) = match self {
            Self::Codex | Self::ClaudeCode => {
                let prefix = match self {
                    Self::Codex => "codex mcp add beacon --",
                    _ => "claude mcp add --transport stdio --scope local beacon --",
                };
                let command = std::iter::once(&binary)
                    .chain(&args)
                    .map(|value| shell_quote(value))
                    .collect::<Vec<_>>()
                    .join(" ");
                (
                    "shell",
                    "Run the copied command in the terminal for the assistant you use.",
                    format!("{prefix} {command}"),
                )
            }
            Self::Antigravity => (
                "json",
                "Merge this entry into Antigravity's MCP configuration.",
                serde_json::to_string_pretty(&json!({
                    "mcpServers": { "beacon": { "command": binary, "args": args } }
                }))?,
            ),
            Self::OpenCode => {
                let command = std::iter::once(binary).chain(args).collect::<Vec<_>>();
                (
                    "json",
                    "Merge this entry into your OpenCode v2 user settings.",
                    serde_json::to_string_pretty(&json!({
                        "mcp": { "servers": { "beacon": { "type": "local", "command": command } } }
                    }))?,
                )
            }
        };
        Ok(Setup {
            client: self.label(),
            format,
            instructions,
            text,
        })
    }
}

pub(crate) fn mcp_command(binary: &Path, tools: &Tools) -> Result<(String, Vec<String>)> {
    let binary = absolute_text(binary)?;
    let mut args = Vec::new();
    if let Some(workspace) = &tools.workspace {
        args.extend(["--db".into(), absolute_text(workspace)?]);
    }
    args.push("mcp".into());
    for (flag, path) in [
        ("--sale-history", &tools.sale_history),
        ("--fire-sale-scenario", &tools.fire_sale_scenario),
        ("--portfolio-file", &tools.portfolio_file),
        ("--scenario-case", &tools.scenario_case),
    ] {
        if let Some(path) = path {
            args.extend([flag.into(), absolute_text(path)?]);
        }
    }
    if let Some(scope) = &tools.monitoring {
        args.extend(["--monitoring-db".into(), absolute_text(&scope.workspace)?]);
        if scope.allow_changes {
            args.push("--allow-monitoring-changes".into());
        }
    }
    Ok((binary, args))
}

fn absolute_text(path: &Path) -> Result<String> {
    Ok(std::path::absolute(path)?
        .to_str()
        .context("The assistant setup needs a file path it can represent as text.")?
        .to_owned())
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}
