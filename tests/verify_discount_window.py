"""Verify the dates, published source identity, calibration and scoring independently."""

from collections import Counter
from datetime import date, datetime, time, timedelta
from itertools import groupby
import json
import math
from pathlib import Path
import sys
from zoneinfo import ZoneInfo


NEW_YORK = ZoneInfo("America/New_York")
WEEK = timedelta(days=7)
FIRST = date(2018, 4, 4)
LAST = date(2026, 10, 28)
HOLDOUT = date(2024, 1, 3)
METHODS = (
    "carry_forward",
    "previous_move",
    "autoregression_reference",
    "credit_only_trees",
    "balance_sheet_trees",
)


def midnight(day):
    return datetime.combine(day, time(), NEW_YORK)


def read_instant(iso):
    return datetime.fromisoformat(iso)


def credit_public_by(item):
    if item["published_at"] is not None:
        return read_instant(item["published_at"])
    return midnight(date.fromisoformat(item["released_on"]) + timedelta(days=1))


def bank_available_date(item):
    return max(date.fromisoformat(item["cover_date"]), date.fromisoformat(item["listed_on"]))


def source_inputs(credit, banks, target):
    cutoff = midnight(target - timedelta(days=1))
    latest_credit = credit.get(target - WEEK)
    previous_credit = credit.get(target - 2 * WEEK)
    if latest_credit is None or previous_credit is None:
        return None, "prior_credit_missing"
    if max(credit_public_by(latest_credit), credit_public_by(previous_credit)) > cutoff:
        return None, "prior_credit_not_public"
    visible = [item for item in banks if midnight(bank_available_date(item) + timedelta(days=1)) <= cutoff]
    if not visible:
        return None, "bank_release_missing"
    bank = max(visible, key=lambda item: (bank_available_date(item), item["listed_on"]))
    if (target - date.fromisoformat(bank["latest"]["week_ending"])).days not in range(2, 22):
        return None, "latest_bank_week_too_old"
    return (latest_credit, previous_credit, bank), None


def training_count(rows, target):
    cutoff = midnight(target - timedelta(days=1))
    return sum(target - 156 * WEEK <= day < target and credit_public_by(outcome) <= cutoff for day, outcome in rows)


def near(actual, expected):
    assert math.isclose(actual, expected, rel_tol=1e-11, abs_tol=1e-11), (actual, expected)


def verify_inputs(record, inputs):
    latest, previous, bank = inputs
    assert record["credit_input_sha256"] == [latest["source_sha256"], previous["source_sha256"]]
    assert record["bank_input_sha256"] == bank["source_sha256"]
    assert record["bank_cover_date"] == bank["cover_date"]
    assert record["bank_listed_on"] == bank["listed_on"]
    assert record["bank_latest_week"] == bank["latest"]["week_ending"]
    near(record["previous_usd_billions"], latest["usd_millions"] / 1000)
    target = date.fromisoformat(record["target_wednesday"])
    assert read_instant(record["cutoff"]) == midnight(target - timedelta(days=1))


def average_precision(rows):
    positives = sum(label for _, label in rows)
    if not positives:
        return None
    count = hits = precision = 0
    for _, ties in groupby(sorted(rows, reverse=True), key=lambda row: row[0]):
        tied = list(ties)
        tied_hits = sum(label for _, label in tied)
        count += len(tied)
        hits += tied_hits
        precision += (tied_hits / positives) * hits / count
    return precision


def main():
    source, evidence = map(Path, sys.argv[1:])
    bank_file = json.loads((source / "banks.json").read_bytes())
    credit_file = json.loads((source / "primary-credit.json").read_bytes())
    study = json.loads((evidence / "study.json").read_bytes())
    assert study["bank_archive_sha256"] == bank_file["input_sha256"]
    assert study["credit_archive_sha256"] == credit_file["input_sha256"]
    credit = {date.fromisoformat(item["observed_on"]): item for item in credit_file["releases"]}
    banks = bank_file["releases"]
    records = {date.fromisoformat(item["target_wednesday"]): item for item in study["weeks"]}
    excluded = {date.fromisoformat(item["target_wednesday"]): item["reason"] for item in study["excluded"]}
    assert len(records) == len(study["weeks"]) and len(excluded) == len(study["excluded"])
    assert len(records) + len(excluded) == (LAST - FIRST).days // 7 + 1
    usable = []
    for index in range((LAST - FIRST).days // 7 + 1):
        target = FIRST + index * WEEK
        outcome = credit.get(target)
        inputs, reason = source_inputs(credit, banks, target)
        if outcome is None or reason:
            assert excluded[target] == ("credit_outcome_missing" if outcome is None else reason)
            continue
        n = training_count(usable, target)
        usable.append((target, outcome))
        if n < 78:
            assert excluded[target] == "insufficient_training_history"
            continue
        rec = records[target]
        assert target not in excluded
        assert rec["training_weeks"] == n
        verify_inputs(rec, inputs)
        assert rec["outcome_source_sha256"] == outcome["source_sha256"]
        assert read_instant(rec["outcome_public_by"]) == credit_public_by(outcome)
        prior = inputs[0]["usd_millions"]
        change = outcome["usd_millions"] - prior
        assert rec["observed_surge"] == (change >= 2000 and 4 * change >= prior)
        near(rec["observed_usd_billions"], outcome["usd_millions"] / 1000)
        if target < HOLDOUT:
            assert all(pred["range_usd_billions"] is None for pred in rec["predictions"])

    calibration = [rec for target, rec in sorted(records.items()) if target.year in (2022, 2023)]
    scored = [rec for target, rec in sorted(records.items()) if target >= HOLDOUT]
    assert len(calibration) == study["calibration_weeks"] >= 78
    assert len(scored) == study["evaluation_weeks"]
    surges = [date.fromisoformat(rec["target_wednesday"]) for rec in scored if rec["observed_surge"]]
    n = len(scored)
    assert len(surges) == study["evaluation_surges"]
    assert study["surge_episodes"] == sum(day - WEEK not in surges for day in surges)
    assert all(sum(rec["balance_sheet_tree_splits"]) > 0 for rec in scored)
    assert all(any(rec["balance_sheet_tree_splits"][column] > 0 for rec in scored) for column in range(2, 6))
    assert any(abs(rec["predictions"][3]["usd_billions"] - rec["predictions"][4]["usd_billions"]) > 1e-5 for rec in scored)

    for index, method in enumerate(METHODS):
        metric = study["methods"][index]
        assert method == metric["method"]
        errors = sorted(abs(math.log1p(rec["observed_usd_billions"]) - rec["predictions"][index]["log_level_before_clamp"]) for rec in calibration)
        radius = errors[math.ceil(0.9 * (len(errors) + 1)) - 1]
        near(metric["log_range_half_width"], radius)
        abs_errors = []
        ranking = []
        coverage = width = hits = false_alerts = 0
        for rec in scored:
            est = rec["predictions"][index]
            assert est["method"] == method
            low, high = est["range_usd_billions"]
            value = est["usd_billions"]
            near(value, max(0, math.expm1(est["log_level_before_clamp"])))
            near(low, max(0, math.expm1(est["log_level_before_clamp"] - radius)))
            near(high, max(0, math.expm1(est["log_level_before_clamp"] + radius)))
            observed = rec["observed_usd_billions"]
            prior = rec["previous_usd_billions"]
            flag = value - prior >= max(2., .25 * prior)
            assert est["surge_flag"] == flag
            coverage += low - 1e-10 <= observed <= high + 1e-10
            width += high - low
            hits += flag and rec["observed_surge"]
            false_alerts += flag and not rec["observed_surge"]
            abs_errors.append(abs(value - observed))
            ranking.append((value - prior, rec["observed_surge"]))
        near(metric["mean_absolute_error_usd_billions"], sum(abs_errors) / n)
        near(metric["mean_range_width_usd_billions"], width / n)
        precision = average_precision(ranking)
        if precision is None:
            assert metric["average_precision"] is None
        else:
            near(metric["average_precision"], precision)
        assert (metric["range_covered"], metric["correctly_flagged"], metric["false_alerts"]) == (coverage, hits, false_alerts)

    candidate = study["methods"][-1]
    for ref, comparison in zip(study["methods"], study["paired_errors"]):
        assert comparison["reference"] == ref["method"]
        near(comparison["mean_difference_usd_billions"], candidate["mean_absolute_error_usd_billions"] - ref["mean_absolute_error_usd_billions"])
        assert comparison["lower_95_usd_billions"] <= comparison["upper_95_usd_billions"]
    assert study["retrospective_gate"] == all(study["gates"].values())

    receipt_path = evidence / "forecast-receipt.json"
    issued = None
    if receipt_path.exists():
        receipt = json.loads(receipt_path.read_bytes())
        assert receipt["bank_archive_sha256"] == bank_file["input_sha256"]
        assert receipt["credit_archive_sha256"] == credit_file["input_sha256"]
        issued = read_instant(receipt["issued_at"])
        target = date.fromisoformat(receipt["forecast"]["target_wednesday"])
        assert midnight(target - timedelta(days=1)) <= issued < midnight(target)
        assert target not in credit and target.weekday() == 2
        assert all(read_instant(item["retrieved_at"]) <= issued for item in [*credit.values(), *banks])
        inputs, error = source_inputs(credit, banks, target)
        assert error is None
        verify_inputs(receipt["forecast"], inputs)
        history = [day for day in credit if FIRST <= day < target and source_inputs(credit, banks, day)[1] is None]
        assert receipt["forecast"]["training_weeks"] == training_count([(day, credit[day]) for day in history], target)
    print(json.dumps({
        "bank_releases": len(banks),
        "calibration_weeks": len(calibration),
        "evaluation_weeks": n,
        "surge_weeks": len(surges),
        "surge_episodes": study["surge_episodes"],
        "excluded": dict(Counter(excluded.values())),
        "gates": study["gates"],
        "issued_at": issued.isoformat() if issued else None,
    }, indent=2))


if __name__ == "__main__":
    main()
