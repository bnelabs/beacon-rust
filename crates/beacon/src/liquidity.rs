use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Result, ensure};
use beacon_core::liquidity::{
    self, Batch, Input, Market, Part, Report, Request, RequestedCoverage, Selection, repo, shock,
    weekly,
};
use chrono::{NaiveDate, Utc};

use crate::monitoring::{provider_agent, response_body_limited};
use crate::store::read_bounded;

pub(crate) fn yesterday() -> NaiveDate {
    Utc::now()
        .date_naive()
        .pred_opt()
        .expect("yesterday exists")
}

pub(crate) fn fit(
    selection: Selection,
    include_repo_balances: bool,
    use_available_markets: bool,
    mut progress: impl FnMut(usize, usize, &str),
) -> Result<(Report, Vec<String>)> {
    let mut collection = Collection::new(selection, include_repo_balances)?;
    collection.check(&mut progress);
    let report = collection.train(use_available_markets, &mut progress)?;
    Ok((report, collection.issues))
}

pub(crate) struct Collection {
    selection: Selection,
    requests: Vec<Request>,
    repo_requests: Option<[repo::Request; 2]>,
    batches: BTreeMap<Part, Batch>,
    repo_batches: Vec<repo::Batch>,
    pub(crate) issues: Vec<String>,
}

impl Collection {
    pub(crate) fn new(selection: Selection, include_repo_balances: bool) -> Result<Self> {
        ensure!(
            selection.through <= yesterday(),
            "Choose a date through yesterday so providers have time to publish."
        );
        Ok(Self {
            requests: liquidity::plan(&selection)?,
            repo_requests: include_repo_balances
                .then(|| repo::plan(&selection))
                .transpose()?,
            selection,
            batches: BTreeMap::new(),
            repo_batches: Vec::new(),
            issues: Vec::new(),
        })
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn matches(&self, selection: &Selection, include_repo_balances: bool) -> bool {
        self.selection == *selection && self.repo_requests.is_some() == include_repo_balances
    }

    pub(crate) fn complete(&self) -> bool {
        self.batches.len() + self.repo_batches.len() == self.total()
    }

    fn total(&self) -> usize {
        self.requests.len()
            + self
                .repo_requests
                .as_ref()
                .map_or(0, |requests| requests.len())
    }

    pub(crate) fn available_markets(&self) -> Vec<Market> {
        self.selection
            .markets
            .iter()
            .copied()
            .filter(|market| {
                let mut requests = self
                    .requests
                    .iter()
                    .filter(|request| request.market == *market)
                    .peekable();
                requests.peek().is_some()
                    && requests.all(|request| self.batches.contains_key(&request.part))
            })
            .collect()
    }

    pub(crate) fn check(&mut self, mut progress: impl FnMut(usize, usize, &str)) {
        let agent = provider_agent();
        self.check_sources(
            &mut progress,
            |request| {
                let response = agent
                    .get(&request.url)
                    .header("Accept", request.accept)
                    .call();
                let body = response_body_limited(response, request.max_bytes as u64)
                    .map_err(|(_, message)| anyhow::anyhow!(message))?;
                Ok(Batch::collect(request.part, &body, Utc::now())?)
            },
            |request| {
                let response = agent
                    .get(request.source.url)
                    .query_pairs(
                        request
                            .source
                            .parameters
                            .iter()
                            .map(|(key, value)| (*key, value.as_str())),
                    )
                    .header("Accept", "application/json")
                    .call();
                let body = response_body_limited(response, request.max_bytes as u64)
                    .map_err(|(_, message)| anyhow::anyhow!(message))?;
                Ok(repo::Batch::collect(
                    request.feed,
                    request.window,
                    body,
                    Utc::now(),
                )?)
            },
        );
    }

    fn check_sources(
        &mut self,
        mut progress: impl FnMut(usize, usize, &str),
        mut check: impl FnMut(&Request) -> Result<Batch>,
        mut check_repo: impl FnMut(&repo::Request) -> Result<repo::Batch>,
    ) {
        self.issues.clear();
        let total = self.total();
        let mut unavailable = BTreeSet::new();
        for request in &self.requests {
            if self.batches.contains_key(&request.part) || unavailable.contains(&request.market) {
                continue;
            }
            progress(
                self.batches.len() + self.repo_batches.len(),
                total,
                request.label,
            );
            match check(request) {
                Ok(batch) => {
                    self.batches.insert(request.part, batch);
                }
                Err(error) => {
                    unavailable.insert(request.market);
                    self.issues.push(format!(
                        "{} ({} to {}) · {error}",
                        request.label, request.part.from, request.part.through
                    ));
                }
            }
        }
        if let Some(requests) = &self.repo_requests
            && !unavailable.contains(&Market::Us)
        {
            for request in requests.iter().skip(self.repo_batches.len()) {
                progress(
                    self.batches.len() + self.repo_batches.len(),
                    total,
                    request.label,
                );
                match check_repo(request) {
                    Ok(batch) => self.repo_batches.push(batch),
                    Err(error) => {
                        self.issues.push(format!(
                            "{} ({} to {}) · {error}",
                            request.label, request.window.from, request.window.through
                        ));
                        break;
                    }
                }
            }
        }
    }

    pub(crate) fn input(&self, use_available_markets: bool) -> Result<Input> {
        let complete = self.complete();
        let mut selection = self.selection.clone();
        if !complete {
            ensure!(
                use_available_markets,
                "Some funding requests are unavailable. {}",
                self.issues.join(" ")
            );
            selection.markets = self.available_markets();
            ensure!(
                !selection.markets.is_empty(),
                "No selected market has complete funding inputs. {}",
                self.issues.join(" ")
            );
        }
        let repo_balances = match self.repo_batches.as_slice() {
            [overnight, term] if selection.markets.contains(&Market::Us) => {
                Some([overnight.clone(), term.clone()])
            }
            _ => None,
        };
        Ok(Input {
            batches: self
                .batches
                .values()
                .filter(|batch| selection.markets.contains(&batch.part.source.market()))
                .cloned()
                .collect(),
            selection,
            repo_balances,
            requested_coverage: (!complete).then(|| RequestedCoverage {
                markets: self.selection.markets.clone(),
                include_us_repo_balances: self.repo_requests.is_some(),
            }),
        })
    }

    pub(crate) fn train(
        &self,
        use_available_markets: bool,
        mut progress: impl FnMut(usize, usize, &str),
    ) -> Result<Report> {
        let input = self.input(use_available_markets)?;
        progress(
            self.total(),
            self.total(),
            "Training on earlier sessions and scoring later dates…",
        );
        Ok(Report::fit(input)?)
    }
}

pub(crate) fn replay(path: &Path) -> Result<Report> {
    let report: Report = serde_json::from_slice(&read_bounded(path, 32 * 1024 * 1024)?)?;
    Ok(report.replay()?)
}

pub(crate) fn shock(path: &Path, settings: shock::Settings) -> Result<shock::Report> {
    let report = replay(path)?;
    Ok(shock::evaluate(&report.input, settings)?)
}

pub(crate) fn replay_weekly(path: &Path) -> Result<weekly::Report> {
    let report: weekly::Report = serde_json::from_slice(&read_bounded(path, 32 * 1024 * 1024)?)?;
    Ok(report.replay()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use beacon_core::liquidity::Source;

    fn selection(markets: Vec<Market>) -> Selection {
        Selection {
            from: "2023-03-06".parse().unwrap(),
            through: "2023-03-10".parse().unwrap(),
            markets,
        }
    }

    fn checked(request: &Request) -> Result<Batch> {
        let raw: &[u8] = match request.part.source {
            Source::UsSecured => br#"{"refRates":[{"effectiveDate":"2023-03-06","type":"SOFR","percentRate":4.55,"percentPercentile25":4.5,"percentPercentile99":4.67,"volumeInBillions":1600}]}"#,
            Source::UsUnsecured => br#"{"refRates":[{"effectiveDate":"2023-03-06","type":"EFFR","percentRate":4.58}]}"#,
            Source::EuroFunding => b"KEY,TIME_PERIOD,OBS_VALUE,OBS_STATUS,CONF_STATUS,UNIT_MEASURE,UNIT_MULT\nEST.B.EU000A2X2A25.WT,2023-03-06,2.405,A,F,PC,0\n",
            Source::EuroPolicy => b"KEY,TIME_PERIOD,OBS_VALUE,OBS_STATUS,OBS_CONF,UNIT,UNIT_MULT\nFM.D.U2.EUR.4F.KR.DFR.LEV,2023-03-06,2.5,A,F,PCPA,0\n",
            Source::Sterling => b"DATE,IUDSOIA,IUDZLS6,IUDZLS7,IUDZLS8,IUDZLS9,IUDZLT2,IUDBEDR\n06 Mar 2023,3.93,3.9,3.91,3.94,3.95,56229,4.0\n",
        };
        Ok(Batch::collect(request.part, raw, Utc::now())?)
    }

    #[test]
    fn funding_collection_keeps_verified_batches_and_retries_only_the_missing_part() {
        let requested = selection(vec![Market::Us, Market::EuroArea, Market::UnitedKingdom]);
        let mut collection = Collection::new(requested.clone(), false).unwrap();
        collection.check_sources(
            |_, _, _| {},
            |request| {
                ensure!(
                    request.part.source != Source::EuroPolicy,
                    "Provider returned HTTP 503."
                );
                checked(request)
            },
            |_| unreachable!(),
        );
        assert!(!collection.complete());
        assert_eq!(
            collection.available_markets(),
            [Market::Us, Market::UnitedKingdom]
        );
        assert!(collection.input(false).is_err());
        let report = collection.train(true, |_, _, _| {}).unwrap();
        assert_eq!(
            report.input.requested_coverage.as_ref().unwrap().markets,
            requested.markets
        );
        assert!(
            report
                .input
                .batches
                .iter()
                .all(|batch| batch.part.source.market() != Market::EuroArea)
        );
        assert_eq!(report.replay().unwrap(), report);
        let original = collection.batches.clone();
        collection.check_sources(
            |_, _, _| {},
            |request| {
                assert_eq!(request.part.source, Source::EuroPolicy);
                checked(request)
            },
            |_| unreachable!(),
        );
        assert!(collection.complete());
        assert!(collection.issues.is_empty());
        assert_eq!(collection.batches.len(), original.len() + 1);
        for (part, batch) in original {
            assert_eq!(collection.batches[&part], batch);
        }
        assert_eq!(collection.input(false).unwrap().selection, requested);
        assert!(
            collection
                .input(false)
                .unwrap()
                .requested_coverage
                .is_none()
        );
    }

    #[test]
    fn a_failed_repo_comparison_preserves_the_base_us_inputs() {
        let mut collection = Collection::new(selection(vec![Market::Us]), true).unwrap();
        collection.check_sources(
            |_, _, _| {},
            checked,
            |_| anyhow::bail!("Provider returned HTTP 503."),
        );
        assert!(collection.input(false).is_err());
        let report = collection.train(true, |_, _, _| {}).unwrap();
        assert!(report.input.repo_balances.is_none());
        assert!(
            report
                .input
                .requested_coverage
                .as_ref()
                .unwrap()
                .include_us_repo_balances
        );
        let mut tampered = report.clone();
        tampered.input.requested_coverage = None;
        assert!(tampered.replay().is_err());
    }
}
