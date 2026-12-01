use std::io::{self, Read, Write};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use tiny_http::{Header, Method, Request, Response, Server};

use crate::{harness, model_tools::Tools, tool_server};

const ORIGIN: &str = "https://bnelabs.github.io";
const MAX_TASK_BYTES: usize = 4_096;
const MAX_REQUEST: usize = 8_192;
const MAX_EVENTS: usize = 512 * 1024;
const MAX_TOOL_RESULTS: usize = 128 * 1024;
const MAX_TOOL_CALLS: usize = 12;
const RUN_LIMIT: Duration = Duration::from_secs(85);

struct Session {
    host: String,
    token: String,
    codex: PathBuf,
    config: String,
    names: Vec<String>,
    workspace: bool,
    fitting_files: bool,
    scenario_case: bool,
    running: AtomicBool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Task {
    task: String,
}

pub(crate) fn serve(port: u16, codex: PathBuf, tools: Tools) -> Result<()> {
    let codex = if codex == Path::new("codex") {
        codex
    } else {
        codex
            .canonicalize()
            .context("Find the chosen Codex executable.")?
    };
    ensure!(
        tools.monitoring.is_none(),
        "Choose a calculation-only tool scope."
    );
    let names: Vec<_> = tool_server::catalogue()
        .into_iter()
        .map(|tool| tool.name.into_owned())
        .collect();
    let (binary, args) = harness::mcp_command(&std::env::current_exe()?, &tools)?;
    let config = codex_config(&binary, &args, &names)?;
    let server = Server::http((Ipv4Addr::LOCALHOST, port))
        .map_err(|_| anyhow::anyhow!("Could not open the local companion address."))?;
    let host = server
        .server_addr()
        .to_ip()
        .context("Find the local companion address.")?
        .to_string();
    let session = Arc::new(Session {
        host,
        token: connection_code()?,
        codex,
        config,
        names,
        workspace: tools.workspace.is_some(),
        fitting_files: tools.sale_history.is_some() || tools.fire_sale_scenario.is_some(),
        scenario_case: tools.scenario_case.is_some(),
        running: AtomicBool::new(false),
    });

    println!("BEACON browser companion");
    println!("Browser   {ORIGIN}/beacon-rust/#connections");
    println!("Address   http://{}", session.host);
    println!("Code      {}", session.token);
    println!("Leave this terminal open while connected. Press Control-C to stop.");
    io::stdout().flush()?;

    for request in server.incoming_requests() {
        handle(request, &session);
    }
    Ok(())
}

fn connection_code() -> Result<String> {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes)
        .map_err(|_| anyhow::anyhow!("Could not create a connection code."))?;
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push(DIGITS[usize::from(byte >> 4)].into());
        text.push(DIGITS[usize::from(byte & 15)].into());
    }
    Ok(text)
}

fn header<'a>(request: &'a Request, name: &'static str) -> Option<&'a str> {
    let mut values = request
        .headers()
        .iter()
        .filter(|value| value.field.equiv(name));
    let first = values.next()?;
    values.next().is_none().then_some(first.value.as_str())
}

fn authorized(request: &Request, token: &str) -> bool {
    let Some(code) =
        header(request, "Authorization").and_then(|value| value.strip_prefix("Bearer "))
    else {
        return false;
    };
    code.len() == token.len()
        && code
            .bytes()
            .zip(token.bytes())
            .fold(0, |difference, (actual, expected)| {
                difference | (actual ^ expected)
            })
            == 0
}

fn handle(mut request: Request, session: &Arc<Session>) {
    if !request
        .remote_addr()
        .is_some_and(|address| address.ip().is_loopback())
        || header(&request, "Host") != Some(session.host.as_str())
        || header(&request, "Origin") != Some(ORIGIN)
    {
        reject(
            request,
            403,
            "Open the official BEACON browser app to connect.",
            false,
        );
        return;
    }
    let method = match request.url() {
        "/status" => Method::Get,
        "/run" => Method::Post,
        _ => {
            reject(request, 404, "That companion page does not exist.", true);
            return;
        }
    };
    if request.method() == &Method::Options {
        if header(&request, "Access-Control-Request-Method") == Some(method.as_str()) {
            reply(request, 204, None, true);
        } else {
            reject(request, 405, "That request is unavailable.", true);
        }
        return;
    }
    if request.method() != &method {
        reject(request, 405, "That request is unavailable.", true);
        return;
    }
    if !authorized(&request, &session.token) {
        reject(
            request,
            401,
            "The connection code expired or was entered incorrectly.",
            true,
        );
        return;
    }
    if method == Method::Get {
        reply(
            request,
            200,
            Some(json!({
                "version": 1,
                "assistant": "Codex",
                "tools": session.names,
                "workspace": session.workspace,
                "fitting_files": session.fitting_files,
                "scenario_case": session.scenario_case,
            })),
            true,
        );
        return;
    }

    if header(&request, "Content-Type") != Some("application/json")
        || !request
            .body_length()
            .is_some_and(|length| (1..=MAX_REQUEST).contains(&length))
    {
        reject(request, 400, "Send a short task in JSON.", true);
        return;
    }
    if session.running.swap(true, Ordering::AcqRel) {
        reject(request, 409, "Codex is already working on a task.", true);
        return;
    }
    let session = Arc::clone(session);
    thread::spawn(move || {
        let mut payload = Vec::new();
        let task = request
            .as_reader()
            .take(MAX_REQUEST as u64)
            .read_to_end(&mut payload)
            .ok()
            .and_then(|_| serde_json::from_slice::<Task>(&payload).ok());
        match task
            .map(|task| task.task)
            .filter(|task| !task.trim().is_empty() && task.len() <= MAX_TASK_BYTES)
        {
            Some(task) => match run_codex(&session, task.trim()) {
                Ok(result) => reply(request, 200, Some(result), true),
                Err(error) => reject(request, 422, &error.to_string(), true),
            },
            None => reject(request, 400, "Enter a task of up to 4,096 bytes.", true),
        }
        session.running.store(false, Ordering::Release);
    });
}

fn reject(request: Request, status: u16, message: &str, allow_origin: bool) {
    reply(
        request,
        status,
        Some(json!({ "error": message })),
        allow_origin,
    );
}

fn reply(request: Request, status: u16, body: Option<Value>, allow_origin: bool) {
    let mut response =
        Response::from_string(body.map_or_else(String::new, |body| body.to_string()))
            .with_status_code(status);
    let mut headers = vec![
        ("Content-Type", "application/json; charset=utf-8"),
        ("Cache-Control", "no-store"),
        ("X-Content-Type-Options", "nosniff"),
    ];
    if allow_origin {
        headers.extend([
            ("Access-Control-Allow-Origin", ORIGIN),
            ("Access-Control-Allow-Methods", "GET, POST, OPTIONS"),
            (
                "Access-Control-Allow-Headers",
                "Authorization, Content-Type",
            ),
            ("Access-Control-Allow-Private-Network", "true"),
            ("Vary", "Origin"),
        ]);
    }
    for (name, value) in headers {
        if let Ok(header) = Header::from_bytes(name, value) {
            response.add_header(header);
        }
    }
    let _ = request.respond(response);
}

fn codex_config(binary: &str, args: &[String], names: &[String]) -> Result<String> {
    // JSON strings and arrays of printable strings also parse as TOML values.
    ensure!(
        std::iter::once(binary)
            .chain(args.iter().map(String::as_str))
            .all(|part| !part.chars().any(char::is_control)),
        "Use paths without control characters for the local companion."
    );
    Ok(format!(
        "mcp_servers.beacon={{command={},args={},enabled_tools={},required=true,tool_timeout_sec=30}}",
        serde_json::to_string(binary)?,
        serde_json::to_string(args)?,
        serde_json::to_string(names)?,
    ))
}

struct RunningChild(Child);

impl Drop for RunningChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn run_codex(session: &Session, task: &str) -> Result<Value> {
    let directory = tempfile::tempdir().context("Could not start a temporary Codex session.")?;
    let mut command = Command::new(&session.codex);
    command.current_dir(directory.path()).env_clear();
    // Keep the account's normal sign-in location and executable search path.
    for key in [
        "HOME",
        "USER",
        "LOGNAME",
        "PATH",
        "CODEX_HOME",
        "LANG",
        "LC_ALL",
    ] {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    command
        .args([
            "--ask-for-approval",
            "never",
            "exec",
            "--ignore-user-config",
            "--ephemeral",
            "--sandbox",
            "read-only",
            "--skip-git-repo-check",
            "--json",
            "--color",
            "never",
            "--disable",
            "shell_tool",
            "--disable",
            "shell_snapshot",
            "--disable",
            "hooks",
            "--disable",
            "plugins",
            "--disable",
            "remote_plugin",
            "--disable",
            "multi_agent_v2",
            "--disable",
            "skill_mcp_dependency_install",
            "--disable",
            "view_image",
            "--config",
            "web_search=\"disabled\"",
            "--config",
            "forced_login_method=\"chatgpt\"",
            "--config",
            "cli_auth_credentials_store=\"auto\"",
            "--config",
        ])
        .arg(&session.config)
        .arg("-")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let limit = Instant::now() + RUN_LIMIT;
    let mut child = RunningChild(command.spawn().map_err(|_| {
        anyhow::anyhow!(
            "Could not start Codex. Check that its CLI is installed and on your terminal's PATH."
        )
    })?);
    let mut input = child
        .0
        .stdin
        .take()
        .context("Could not open the task input.")?;
    let output = child
        .0
        .stdout
        .take()
        .context("Could not open the Codex response.")?;
    let (send, receive) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = output
            .take(MAX_EVENTS as u64 + 1)
            .read_to_end(&mut bytes)
            .map(|_| bytes);
        let _ = send.send(result);
    });
    // The bounded task fits in the native subprocess pipe and stays out of its command line.
    write!(input, "You are a BEACON financial analysis assistant. Use only the authorized beacon MCP calculation tools. Use their outputs for quantitative claims, keep assumptions visible and write in plain English. For public clearing examples use public_study=true. Requests outside this analysis are out of scope.\n\nUser task:\n{task}")
        .context("Codex closed before it could read the task.")?;
    drop(input);
    let exit = loop {
        if let Some(status) = child
            .0
            .try_wait()
            .context("Could not read the Codex session status.")?
        {
            break status;
        }
        ensure!(
            Instant::now() < limit,
            "Codex did not finish in 85 seconds. Try a smaller task."
        );
        thread::sleep(Duration::from_millis(50));
    };
    ensure!(
        exit.success(),
        "Codex could not finish this session. Check your ChatGPT sign-in with codex login status and use a recent Codex CLI."
    );
    let bytes = receive
        .recv_timeout(Duration::from_secs(2))
        .context("Codex closed without a complete response.")?
        .context("Could not read the Codex response.")?;
    ensure!(
        bytes.len() <= MAX_EVENTS,
        "The Codex response exceeded the session limit."
    );
    codex_result(&bytes, &session.names)
}

fn codex_result(bytes: &[u8], names: &[String]) -> Result<Value> {
    let mut answer = None;
    let mut calls = Vec::new();
    let mut remaining = MAX_TOOL_RESULTS;
    let mut limited = false;
    for line in bytes.split(|byte| *byte == b'\n') {
        let Ok(event) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        if event["type"] != "item.completed" {
            continue;
        }
        let item = &event["item"];
        match item["type"].as_str() {
            Some("agent_message") => {
                answer = item["text"]
                    .as_str()
                    .map(|text| text.chars().take(12_000).collect::<String>())
            }
            Some("mcp_tool_call") if item["server"] == "beacon" => {
                let Some(name) = item["tool"]
                    .as_str()
                    .filter(|name| names.iter().any(|allowed| allowed == name))
                else {
                    continue;
                };
                if calls.len() == MAX_TOOL_CALLS {
                    limited = true;
                    continue;
                }
                let result = &item["result"]["structured_content"];
                let count = serde_json::to_vec(result)?.len();
                let available = !result.is_null() && count <= remaining;
                if available {
                    remaining -= count;
                }
                limited |= !result.is_null() && !available;
                calls.push(json!({
                    "tool": name,
                    "completed": item["status"] == "completed",
                    "result": if available { result } else { &Value::Null },
                }));
            }
            _ => {}
        }
    }
    let answer = answer
        .filter(|text| !text.trim().is_empty())
        .context("Codex returned no answer.")?;
    Ok(json!({ "answer": answer, "calls": calls, "limited": limited }))
}
