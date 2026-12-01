use anyhow::{Context, Result, ensure};
use beacon_core::scenario::Method;
use rmcp::schemars::{self, JsonSchema};
use serde::Deserialize;
use serde_json::Value;

use super::Tools;

const INLINE_LIMIT: usize = 512 * 1024;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ScenarioArgs {
    /// Choose priority, forced_sales, funding, regulatory, estimated_links, price_fit or portfolio_overlap.
    method: Option<String>,
    /// The explicit input object as JSON text. Omit to use the named method's bundled case.
    input_json: Option<String>,
    /// Optional solver settings as a JSON object.
    settings_json: Option<String>,
    /// An optional saved price fit as a JSON object, for forced_sales.
    saved_fit_json: Option<String>,
    /// Read the case selected when starting the connection. Use this field on its own.
    use_selected_case: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ScenarioReplayArgs {
    /// The method used to create the report: priority, forced_sales, funding, regulatory, estimated_links, price_fit or portfolio_overlap.
    method: String,
    /// An exported result object as JSON text, up to 512 KiB.
    report_json: String,
}

impl Tools {
    pub(crate) fn run_scenario(&self, args: ScenarioArgs) -> Result<Value> {
        if args.use_selected_case == Some(true) {
            ensure!(
                args.method.is_none()
                    && args.input_json.is_none()
                    && args.settings_json.is_none()
                    && args.saved_fit_json.is_none(),
                "Use the selected case by itself. It contains the method, inputs and settings."
            );
            let path = self.scenario_case.as_deref().context(
                "Choose a scenario case file when starting the connection (--scenario-case).",
            )?;
            return Ok(crate::scenarios::run_case(path)?.summary()?);
        }
        let method = method(args.method.context("Choose a scenario method.")?)?;
        let input = args.input_json.as_deref();
        let settings = args.settings_json.as_deref();
        let saved_fit = args.saved_fit_json.as_deref();
        ensure!(
            [input, settings, saved_fit]
                .into_iter()
                .flatten()
                .map(str::len)
                .sum::<usize>()
                <= INLINE_LIMIT,
            "Use up to 512 KiB of inline scenario data, or select a case file."
        );
        let input = input
            .map(|value| object(value, "scenario input"))
            .transpose()?;
        let settings = settings
            .map(|value| object(value, "solver settings"))
            .transpose()?;
        let saved_fit = saved_fit
            .map(|value| object(value, "saved price fit"))
            .transpose()?
            .map(serde_json::from_value)
            .transpose()?;
        Ok(method.run(input, settings, saved_fit)?.summary()?)
    }
}

pub(crate) fn verify_scenario(args: ScenarioReplayArgs) -> Result<Value> {
    ensure!(
        args.report_json.len() <= INLINE_LIMIT,
        "Provide a report under 512 KiB."
    );
    let mut summary = method(args.method)?
        .replay(object(&args.report_json, "saved report")?)?
        .summary()?;
    summary["replayed"] = Value::Bool(true);
    Ok(summary)
}

fn method(value: String) -> Result<Method> {
    serde_json::from_value(Value::String(value)).context("Choose a listed scenario method.")
}

fn object(text: &str, name: &str) -> Result<Value> {
    let value: Value =
        serde_json::from_str(text).with_context(|| format!("Read the {name} as JSON."))?;
    ensure!(value.is_object(), "The {name} needs a JSON object.");
    Ok(value)
}
