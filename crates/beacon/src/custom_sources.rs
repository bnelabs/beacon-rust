use std::net::IpAddr;
use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow};
use beacon_core::custom_source::{Checked, History, MAX_BYTES, Source, View};
use beacon_core::monitoring::Health;
use chrono::{DateTime, Utc};
use clap::{Args, Subcommand};
use ureq::config::Config;
use ureq::http::Uri;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

use crate::monitoring::{FetchResult, provider_config, response_body_limited};
use crate::store::{Store, read_bounded};

#[derive(Subcommand)]
pub(crate) enum Command {
    /// Print the Treasury Bills settings as editable JSON.
    TreasuryTemplate,
    /// List sources saved in the workspace.
    List,
    /// Check a response and show its dates, values, and missing periods before saving.
    Preview {
        settings: PathBuf,
        #[arg(long, value_name = "CSV_OR_JSON")]
        file: Option<PathBuf>,
        #[command(flatten)]
        credentials: Credentials,
    },
    /// Check and save a response using settings from a JSON file.
    Add {
        settings: PathBuf,
        #[arg(long, value_name = "CSV_OR_JSON")]
        file: Option<PathBuf>,
        #[command(flatten)]
        credentials: Credentials,
    },
    /// Refresh a source already approved and saved in this workspace.
    Refresh {
        id: String,
        #[command(flatten)]
        credentials: Credentials,
    },
    /// Read or export the certified records as of a UTC cutoff, offline.
    Show {
        id: String,
        #[arg(long)]
        cutoff: Option<String>,
        #[arg(long)]
        csv: bool,
    },
}

#[derive(Args)]
pub(crate) struct Credentials {
    /// Environment variable that contains a bearer token for this request.
    #[arg(long, conflicts_with = "api_key_env")]
    bearer_env: Option<String>,
    /// Environment variable that contains the X-API-Key for this request.
    #[arg(long)]
    api_key_env: Option<String>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum AuthKind {
    #[default]
    Bearer,
    ApiKey,
}

pub(crate) struct Auth {
    pub kind: AuthKind,
    pub secret: String,
}

impl Credentials {
    fn read(self) -> Result<Option<Auth>> {
        let Some((kind, variable)) = self
            .bearer_env
            .map(|name| (AuthKind::Bearer, name))
            .or_else(|| self.api_key_env.map(|name| (AuthKind::ApiKey, name)))
        else {
            return Ok(None);
        };
        let secret = std::env::var(variable)
            .map_err(|_| anyhow!("The chosen environment variable has no access key."))?;
        Ok(Some(Auth { kind, secret }))
    }
}

pub(crate) fn command(db: &Path, command: Command) -> Result<()> {
    match command {
        Command::TreasuryTemplate => crate::print_json(&Source::treasury()),
        Command::List => crate::print_json(&list(db)?),
        Command::Preview {
            settings,
            file,
            credentials,
        } => crate::print_json(
            &check(
                settings_file(&settings)?,
                file.as_deref(),
                credentials.read()?,
            )?
            .preview,
        ),
        Command::Add {
            settings,
            file,
            credentials,
        } => {
            let checked = check(
                settings_file(&settings)?,
                file.as_deref(),
                credentials.read()?,
            )?;
            let (view, inserted) = save(db, checked)?;
            crate::print_json(&serde_json::json!({ "inserted": inserted, "view": view }))
        }
        Command::Refresh { id, credentials } => {
            let (view, inserted) = refresh(db, &id, credentials.read()?)?;
            crate::print_json(&serde_json::json!({ "inserted": inserted, "view": view }))
        }
        Command::Show { id, cutoff, csv } => {
            let cutoff = cutoff
                .as_deref()
                .map(beacon_core::parse_cutoff)
                .transpose()?
                .unwrap_or_else(Utc::now);
            let view = show(db, &id, cutoff)?;
            if csv {
                use std::io::Write;
                std::io::stdout().lock().write_all(view.csv()?.as_bytes())?;
                Ok(())
            } else {
                crate::print_json(&view)
            }
        }
    }
}

fn settings_file(path: &Path) -> Result<Source> {
    Ok(serde_json::from_slice(&read_bounded(path, 8 * 1024)?)?)
}

pub(crate) fn list(db: &Path) -> Result<Vec<Source>> {
    Ok(Store::open(db)?
        .custom_sources()?
        .into_iter()
        .map(|history| history.source().clone())
        .collect())
}

pub(crate) fn check(source: Source, file: Option<&Path>, auth: Option<Auth>) -> Result<Checked> {
    let started = Utc::now();
    if let Some(file) = file {
        let bytes = read_bounded(file, MAX_BYTES as u64)?;
        return Ok(Checked::read(
            source,
            &bytes,
            started,
            Utc::now().max(started),
        )?);
    }
    fetch(source, auth, started).map_err(|(_, message)| anyhow!(message))
}

pub(crate) fn save(db: &Path, checked: Checked) -> Result<(View, usize)> {
    let id = checked.source.id.clone();
    Store::open(db)?.update_custom_source(&id, |previous| {
        let certified = Utc::now().max(checked.preview.received_at);
        let (history, count) = History::accept(previous, checked, certified)?;
        let view = history.as_of(certified)?;
        Ok((Some(history), (view, count)))
    })
}

pub(crate) fn show(db: &Path, id: &str, cutoff: DateTime<Utc>) -> Result<View> {
    Ok(Store::readonly_custom_source(db, id)?.as_of(cutoff)?)
}

pub(crate) fn refresh(db: &Path, id: &str, auth: Option<Auth>) -> Result<(View, usize)> {
    let source = Store::open(db)?.custom_source(id)?.source().clone();
    let started = Utc::now();
    match fetch(source, auth, started) {
        Ok(checked) => save(db, checked),
        Err((health, detail)) => {
            Store::open(db)?.update_custom_source(id, |previous| {
                let next = previous.map(|mut history| {
                    history.record_failure(started, Utc::now().max(started), health);
                    history
                });
                Ok((next, ()))
            })?;
            Err(anyhow!(detail))
        }
    }
}

fn fetch(source: Source, auth: Option<Auth>, started: DateTime<Utc>) -> FetchResult<Checked> {
    let endpoint = source
        .endpoint()
        .map_err(|error| (Health::Rejected, error.to_string()))?;
    let agent = ureq::Agent::with_parts(
        provider_config(true),
        DefaultConnector::default(),
        PublicResolver,
    );
    let mut request = agent
        .get(endpoint.as_str())
        .header("Accept", source.format.media_type());
    if let Some(auth) = auth {
        if auth.secret.is_empty()
            || auth.secret.len() > 4096
            || !auth.secret.bytes().all(|byte| (33..=126).contains(&byte))
        {
            return Err((
                Health::CredentialsRequired,
                "Enter a nonempty access key without spaces.".into(),
            ));
        }
        request = match auth.kind {
            AuthKind::Bearer => request.header("Authorization", format!("Bearer {}", auth.secret)),
            AuthKind::ApiKey => request.header("X-API-Key", auth.secret),
        };
    }
    let response = request.call();
    if matches!(response, Err(ureq::Error::StatusCode(401 | 403))) {
        return Err((
            Health::CredentialsRequired,
            "The provider denied access. Check the source's sign-in settings.".into(),
        ));
    }
    let body = response_body_limited(response, MAX_BYTES as u64)?;
    Checked::read(source, &body, started, Utc::now().max(started))
        .map_err(|error| (Health::Rejected, error.to_string()))
}

#[derive(Debug)]
struct PublicResolver;

impl Resolver for PublicResolver {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let addresses = DefaultResolver::default().resolve(uri, config, timeout)?;
        if addresses
            .iter()
            .any(|address| !public_address(address.ip()))
        {
            return Err(ureq::Error::HostNotFound);
        }
        Ok(addresses)
    }
}

fn public_address(address: IpAddr) -> bool {
    match address.to_canonical() {
        IpAddr::V4(ip) => !matches!(
            ip.octets(),
            [0 | 10 | 127 | 224..=255, ..]
                | [100, 64..=127, ..]
                | [169, 254, ..]
                | [172, 16..=31, ..]
                | [192, 0, 0 | 2, _]
                | [192, 168, ..]
                | [198, 18 | 19, ..]
                | [198, 51, 100, _]
                | [203, 0, 113, _]
        ),
        IpAddr::V6(ip) => {
            let [a, b, ..] = ip.segments();
            (0x2000..=0x3fff).contains(&a)
                && !matches!((a, b), (0x2001, 0..=0x01ff | 0x0db8) | (0x2002 | 0x3fff, _))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::public_address;

    #[test]
    fn custom_source_resolver_refuses_non_public_addresses() {
        for ip in [
            "127.0.0.1",
            "100.64.12.4",
            "192.0.2.5",
            "10.40.0.1",
            "169.254.169.254",
            "::1",
            "::ffff:127.0.0.1",
            "fc00::1",
            "2001:db8::1",
        ] {
            assert!(!public_address(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "2606:4700::1111"] {
            assert!(public_address(ip.parse().unwrap()), "{ip}");
        }
    }
}
