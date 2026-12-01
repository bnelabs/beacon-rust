use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::{Agent, Body, http::Response};
use url::{Host, Url};

use crate::{model_tools::Tools, tool_server};

const MAX_RESPONSE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_ROUNDS: usize = 5;
const MAX_TOOL_CALLS: usize = 8;
const MAX_TOKENS: usize = 1_800;
#[cfg(target_os = "macos")]
const KEYCHAIN_SERVICE: &str = "com.bnelabs.beacon-rust.assistant";

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum Provider {
    Openai,
    Gemini,
    HuggingFace,
    Compatible,
}

impl Provider {
    #[cfg(target_os = "macos")]
    pub(crate) const ALL: [Self; 4] = [
        Self::Openai,
        Self::Gemini,
        Self::HuggingFace,
        Self::Compatible,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Openai => "OpenAI",
            Self::Gemini => "Google Gemini",
            Self::HuggingFace => "Hugging Face",
            Self::Compatible => "OpenAI-compatible server",
        }
    }
}

#[derive(Clone)]
pub(crate) struct Connection {
    provider: Provider,
    base: Url,
}

#[derive(Debug, Serialize)]
pub(crate) struct Report {
    pub provider: &'static str,
    pub model: String,
    pub answer: String,
    pub tool_calls: Vec<ToolReceipt>,
}

#[derive(Debug, Serialize)]
pub(crate) struct ToolReceipt {
    pub name: String,
    pub output: Value,
}

#[derive(Deserialize)]
struct Completion {
    choices: Vec<Choice>,
}

#[derive(Deserialize)]
struct Choice {
    message: Option<Value>,
}

#[derive(Deserialize)]
struct ToolCall {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    function: Function,
}

#[derive(Deserialize)]
struct Function {
    name: String,
    arguments: String,
}

#[derive(Deserialize)]
struct ModelList {
    data: Vec<Model>,
}

#[derive(Deserialize)]
struct Model {
    id: String,
    #[serde(default)]
    providers: Vec<HostedRoute>,
}

#[derive(Deserialize)]
struct HostedRoute {
    provider: Option<String>,
    status: String,
    supports_tools: Option<bool>,
    context_length: Option<u64>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct AvailableModel {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub card_url: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub serving_providers: Vec<ServingProvider>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ServingProvider {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_tokens: Option<u64>,
}

impl Connection {
    pub(crate) fn new(provider: Provider, custom_url: Option<&str>) -> Result<Self> {
        let base = match provider {
            Provider::Openai => "https://api.openai.com/v1/",
            Provider::Gemini => "https://generativelanguage.googleapis.com/v1beta/openai/",
            Provider::HuggingFace => "https://router.huggingface.co/v1/",
            Provider::Compatible => custom_url
                .context("Enter the server's API address.")?
                .trim(),
        };
        ensure!(
            provider == Provider::Compatible || custom_url.is_none(),
            "A custom address requires the compatible provider option."
        );
        let mut base = Url::parse(base).context("Enter a valid provider API address.")?;
        let local = match base.host() {
            Some(Host::Domain(host)) => host.eq_ignore_ascii_case("localhost"),
            Some(Host::Ipv4(address)) => address.is_loopback(),
            Some(Host::Ipv6(address)) => address.is_loopback(),
            None => false,
        };
        ensure!(
            (base.scheme() == "https" || local && base.scheme() == "http")
                && base.host().is_some()
                && base.username().is_empty()
                && base.password().is_none()
                && base.query().is_none()
                && base.fragment().is_none(),
            "Use an HTTPS API address, or an HTTP address on this Mac. Keep credentials out of the address."
        );
        if !base.path().ends_with('/') {
            let path = format!("{}/", base.path());
            base.set_path(&path);
        }
        Ok(Self { provider, base })
    }

    pub(crate) fn destination(&self) -> &str {
        self.base.host_str().expect("connection has an API host")
    }

    pub(crate) fn public_catalogue(&self) -> bool {
        self.provider == Provider::HuggingFace
    }

    pub(crate) fn models(&self, key: Option<&str>) -> Result<Vec<AvailableModel>> {
        let key = if self.public_catalogue() {
            // Hugging Face offers this catalogue publicly. Browsing does not need a token.
            None
        } else {
            self.validate_key(key)?;
            key
        };
        let endpoint = self.base.join("models")?;
        let agent = agent();
        let mut request = agent
            .get(endpoint.as_str())
            .header("Accept", "application/json");
        if let Some(key) = key {
            request = request.header("Authorization", format!("Bearer {key}"));
        }
        let response: ModelList = read_response(request.call())?;
        Ok(available_models(response, self.public_catalogue()))
    }

    pub(crate) fn run(
        &self,
        key: Option<&str>,
        model: &str,
        task: &str,
        tools: &Tools,
    ) -> Result<Report> {
        self.validate_key(key)?;
        ensure!(valid_model(model), "Choose or enter the exact model name.");
        let task = task.trim();
        ensure!(
            !task.is_empty() && task.len() <= 8_000,
            "Enter a task of at most 8,000 bytes."
        );
        let endpoint = self.base.join("chat/completions")?;
        let agent = agent();
        let definitions: Vec<_> = tool_server::catalogue().into_iter().map(|tool| {
            json!({
                "type":"function",
                "function":{"name":tool.name,"description":tool.description,"parameters":tool.input_schema}
            })
        }).collect();
        let mut messages = vec![
            json!({"role":"system","content":"You are a BEACON risk assistant. Use the provided tools for model work. In plain English, report the units, dates, and assumptions supplied by the tools. Describe public studies by their named sources and identify fictional fixtures as fictional. Report only calculations returned by a tool."}),
            json!({"role":"user","content":task}),
        ];
        let mut receipts = Vec::new();
        let mut seen = BTreeSet::new();
        let token_field = if self.provider == Provider::HuggingFace {
            "max_tokens"
        } else {
            "max_completion_tokens"
        };
        for _ in 0..MAX_ROUNDS {
            let body = serde_json::to_vec(&json!({
                "model":model,"messages":messages,"tools":definitions,"tool_choice":"auto",
                (token_field):MAX_TOKENS,"stream":false
            }))?;
            let mut request = agent
                .post(endpoint.as_str())
                .header("Content-Type", "application/json");
            if let Some(key) = key {
                request = request.header("Authorization", format!("Bearer {key}"));
            }
            let response: Completion = read_response(request.send(body.as_slice()))?;
            let message = response
                .choices
                .into_iter()
                .next()
                .and_then(|choice| choice.message)
                .context("The provider returned no usable answer.")?;
            let calls = message.get("tool_calls").and_then(Value::as_array);
            let Some(calls) = calls.filter(|rows| !rows.is_empty()) else {
                let answer = message["content"]
                    .as_str()
                    .filter(|content| !content.trim().is_empty())
                    .context("The provider returned no readable answer.")?;
                return Ok(Report {
                    provider: self.provider.label(),
                    model: model.to_owned(),
                    answer: answer.to_owned(),
                    tool_calls: receipts,
                });
            };
            ensure!(
                receipts.len() + calls.len() <= MAX_TOOL_CALLS,
                "The assistant reached the tool limit for this request."
            );
            messages.push(
                json!({"role":"assistant", "content":message["content"], "tool_calls":calls}),
            );
            for row in calls {
                let call: ToolCall = serde_json::from_value(row.clone())
                    .context("The provider returned an invalid tool call.")?;
                ensure!(
                    call.kind == "function"
                        && (1..=256).contains(&call.id.len())
                        && seen.insert(call.id.clone())
                        && call.function.name.len() <= 80
                        && call.function.arguments.len() <= 12_000,
                    "The provider returned an unsupported or repeated tool call."
                );
                let output = match tools.call(&call.function.name, &call.function.arguments) {
                    Ok(value) => value,
                    Err(error) => json!({"error":error.to_string()}),
                };
                messages.push(json!({"role":"tool","tool_call_id":call.id,"content":serde_json::to_string(&output)?}));
                receipts.push(ToolReceipt {
                    name: call.function.name,
                    output,
                });
            }
        }
        bail!("The assistant reached the request limit before returning a final answer.");
    }

    fn validate_key(&self, key: Option<&str>) -> Result<()> {
        if let Some(key) = key {
            ensure!(
                key.len() <= 4_096
                    && !key.is_empty()
                    && key.bytes().all(|byte| byte.is_ascii_graphic()),
                "Enter a valid API key without whitespace."
            );
        } else {
            ensure!(
                self.provider == Provider::Compatible,
                "Enter an API key for this provider."
            );
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn key_from_keychain(&self) -> Option<String> {
        let bytes = security_framework::passwords::get_generic_password(
            KEYCHAIN_SERVICE,
            self.base.as_str(),
        )
        .ok()?;
        String::from_utf8(bytes).ok()
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn save_key(&self, key: &str) -> Result<()> {
        self.validate_key(Some(key))?;
        security_framework::passwords::set_generic_password(
            KEYCHAIN_SERVICE,
            self.base.as_str(),
            key.as_bytes(),
        )
        .map_err(|_| anyhow::anyhow!("macOS Keychain could not save the provider key."))
    }
}

fn available_models(response: ModelList, from_hub: bool) -> Vec<AvailableModel> {
    let mut models = BTreeMap::new();
    for model in response
        .data
        .into_iter()
        .filter(|model| valid_model(&model.id))
    {
        let mut serving_providers = Vec::new();
        let card_url = if from_hub {
            let Some(card_url) = hugging_face_card(&model.id) else {
                continue;
            };
            serving_providers = tool_providers(model.providers);
            if serving_providers.is_empty() {
                continue;
            }
            Some(card_url)
        } else {
            None
        };
        models.entry(model.id.clone()).or_insert(AvailableModel {
            id: model.id,
            card_url,
            serving_providers,
        });
    }
    models.into_values().take(1_000).collect()
}

fn tool_providers(routes: Vec<HostedRoute>) -> Vec<ServingProvider> {
    let mut providers = BTreeMap::new();
    for route in routes {
        if route.status != "live" || route.supports_tools != Some(true) {
            continue;
        }
        if let Some(name) = route.provider.filter(|name| hub_segment(name)) {
            providers
                .entry(name)
                .or_insert(route.context_length.filter(|&size| size > 0));
        }
    }
    providers
        .into_iter()
        .map(|(name, context_tokens)| ServingProvider {
            name,
            context_tokens,
        })
        .collect()
}

fn hugging_face_card(id: &str) -> Option<String> {
    let (owner, name) = id.split_once('/')?;
    (hub_segment(owner) && hub_segment(name)).then(|| format!("https://huggingface.co/{id}"))
}

fn hub_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment != "."
        && segment != ".."
        && segment
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
}

fn valid_model(id: &str) -> bool {
    (1..=256).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_graphic())
}

fn agent() -> Agent {
    Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .max_redirects(0)
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into()
}

fn read_response<T: serde::de::DeserializeOwned>(
    response: std::result::Result<Response<Body>, ureq::Error>,
) -> Result<T> {
    let mut response = response.map_err(|error| match error {
        ureq::Error::StatusCode(401 | 403) => {
            anyhow::anyhow!("The provider refused this key or model.")
        }
        ureq::Error::StatusCode(429) => anyhow::anyhow!("The provider is limiting requests."),
        ureq::Error::StatusCode(code) => anyhow::anyhow!("The provider returned HTTP {code}."),
        ureq::Error::Timeout(_) => anyhow::anyhow!("The provider took too long to respond."),
        _ => anyhow::anyhow!("BEACON could not reach the provider."),
    })?;
    ensure!(
        response.status().is_success(),
        "The provider returned HTTP {}.",
        response.status().as_u16()
    );
    let body = response
        .body_mut()
        .with_config()
        .limit(MAX_RESPONSE_BYTES)
        .read_to_vec()
        .context("Read the provider's bounded response.")?;
    serde_json::from_slice(&body).context("The provider did not return the expected format.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hugging_face_catalogue_lists_live_tool_models_and_requires_a_token_to_run() {
        let body = r#"{"data":[
            {"id":"example/tools","providers":[
                {"provider":"second","status":"live","supports_tools":true},
                {"provider":"well-known","status":"live","supports_tools":false},
                {"provider":"refresh","status":"error","supports_tools":true},
                {"provider":"bad;route","status":"live","supports_tools":true},
                {"provider":"first","status":"live","supports_tools":true,"context_length":32768}
            ]},
            {"id":"example/down","providers":[{"provider":"one","status":"error","supports_tools":true}]},
            {"id":"example/text","providers":[{"provider":"one","status":"live","supports_tools":false}]},
            {"id":"example/unknown","providers":[{"provider":"one","status":"live","supports_tools":null}]},
            {"id":"../tools","providers":[{"provider":"one","status":"live","supports_tools":true}]}
        ]}"#;
        let models = available_models(serde_json::from_str(body).unwrap(), true);
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "example/tools");
        assert_eq!(
            models[0].card_url.as_deref(),
            Some("https://huggingface.co/example/tools")
        );
        assert_eq!(
            models[0].serving_providers,
            [
                ServingProvider {
                    name: "first".into(),
                    context_tokens: Some(32_768)
                },
                ServingProvider {
                    name: "second".into(),
                    context_tokens: None
                },
            ]
        );
        let connection = Connection::new(Provider::HuggingFace, None).unwrap();
        assert_eq!(
            connection.base.as_str(),
            "https://router.huggingface.co/v1/"
        );
        assert!(Connection::new(Provider::HuggingFace, Some("http://localhost/v1")).is_err());
        assert!(
            connection
                .run(None, "example/tools", "Run clearing.", &Tools::default())
                .unwrap_err()
                .to_string()
                .contains("API key")
        );
    }
}
