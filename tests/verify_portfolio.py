"""Compare the Rust portfolio study with the official CSV and pinned BEACON 6.2.4."""
import csv
import hashlib
import importlib.util
import json
import math
import sys
from collections import Counter
from pathlib import Path

def describe_source(path):
    banks = {
        "BFXS5XCH7N0Y05NIXW11", "K8MS7FD7N5Z2WQ51AZ71", "R0MUWSFPU8MPRO8K5P83",
        "851WYGNLUQLFZBSYGB56", "MAES062Z21O4RZ2U7M96", "7LTWFZYICNSX8D621K86",
        "549300NYKK9MWM7GGW15", "2W8N8UU78PMDQKZENC08", "529900ODI3047E2LIV03",
        "5493006QMFDDMYWIAM13", "O2RNE8IBXP4R0TD8PU41", "549300TRUWO2CD2G5692",
    }
    issuers = {"1", "2", "6", "8", "9", "10", "15", "21", "28", "29", "30", "43"}
    key_counts = Counter()
    dimensions = Counter()
    banks_by_country = set()
    with path.open(encoding="utf-8-sig", newline="") as handle:
        for row in csv.DictReader(handle):
            if row["LEI_Code"] not in banks or row["Country"] not in issuers:
                continue
            if (row["Period"], row["Item"], row["Accounting_portfolio"], row["Maturity"]) != ("202506", "2520810", "0", "8"):
                continue
            key_counts[(row["LEI_Code"], row["Country"])] += 1
            banks_by_country.add((row["LEI_Code"], row["NSA"]))
            dimensions[(row["Label"], row["Column"], row["Sheet"])] += 1
    print(json.dumps({
        "unique": len(key_counts), "source_rows": sum(key_counts.values()),
        "duplicates": [(*key, count) for key, count in key_counts.items() if count > 1],
        "dimensions": [(*key, count) for key, count in dimensions.items()],
        "banks_by_country": sorted(banks_by_country),
    }))


def import_at(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


def close(actual, expected):
    assert math.isclose(actual, expected, rel_tol=3e-13, abs_tol=1e-9), (actual, expected)


def verify_source(case, path):
    holdings = case["input"]
    with path.open("rb") as handle:
        assert hashlib.file_digest(handle, "sha256").hexdigest() == holdings["source"]["body_sha256"]
    assert holdings["observed_on"] == "2025-06-30"
    assert holdings["currency"] == "EUR" and holdings["scale"] == "millions"
    banks = [bank["id"] for bank in holdings["institutions"]]
    countries = dict(zip(
        ["AT", "BE", "DK", "FI", "FR", "DE", "IT", "NL", "ES", "SE", "GB", "US"],
        ["1", "2", "6", "8", "9", "10", "15", "21", "28", "29", "30", "43"],
        strict=True,
    ))
    issuers = [countries[row["id"]] for row in holdings["instruments"]]
    extracted = {}
    with path.open(encoding="utf-8-sig", newline="") as handle:
        for row in csv.DictReader(handle):
            if row["Period"] != "202506" or row["Item"] != "2520810":
                continue
            if row["Accounting_portfolio"] != "0" or row["Maturity"] != "8":
                continue
            key = row["LEI_Code"], row["Country"]
            if key[0] in banks and key[1] in issuers:
                assert key not in extracted
                amount = row["Amount"].strip()
                extracted[key] = None if amount in {"", ":", "NA", "N/A"} else float(amount)
    assert [[extracted.get((bank, issuer)) for issuer in issuers] for bank in banks] == holdings["positions"]
    return len(extracted)


def verify_reference(report, kernel):
    case = report["case"]
    inputs = case["input"]
    settings = case["settings"]
    bank_ids = [bank["id"] for bank in inputs["institutions"]]
    issue_ids = [entry["id"] for entry in inputs["instruments"]]
    expected = kernel.analyse_portfolio_overlap(
        inputs["positions"], institution_ids=bank_ids, instrument_ids=issue_ids,
        missing_policy=settings["missing_policy"],
    )
    assert report["quality"]["excluded_institutions"] == expected.excluded_institutions
    assert report["quality"]["excluded_instruments"] == expected.excluded_instruments
    assert len(report["pairs"]) == len(expected.institution_ids) * (len(expected.institution_ids) - 1) // 2
    for pair in report["pairs"]:
        left = expected.institution_ids.index(bank_ids[pair["left"]])
        right = expected.institution_ids.index(bank_ids[pair["right"]])
        close(pair["signed_cosine"], expected.cosine_overlap[left, right])
        close(pair["name_overlap"], expected.jaccard_name_overlap[left, right])
        close(pair["same_side_overlap"], expected.jaccard_directional_overlap[left, right])
    for entry, reference in zip(report["instruments"], expected.instrument_crowding, strict=True):
        assert issue_ids[entry["column"]] == reference.instrument
        assert entry["holders"] == reference.n_holders
        for name in ("gross_exposure", "net_exposure", "long_exposure", "short_exposure", "effective_holders", "weight"):
            close(entry[name], getattr(reference, name))
        close(entry["concentration"], reference.hhi)
    score = expected.system_crowding
    close(report["system"]["gross_exposure"], score.total_gross_exposure)
    close(report["system"]["weighted_mean_concentration"], score.weighted_mean_hhi)
    close(report["system"]["raw_crowding"], score.raw)
    close(report["system"]["normalized_crowding"], score.normalized)
    if request := settings.get("unwind"):
        result = report["unwind"]
        reference = expected.unwind_exposure(request["instrument"], request["minimum_share"])
        assert tuple(row["institution"] for row in result["holders"]) == reference.liquidating_institutions
        close(result["gross_exposure"], reference.exposure)
        close(result["share_of_instrument"], reference.fraction_of_instrument)
        close(result["share_of_system"], reference.fraction_of_system)
        close(result["long_exposure"], reference.long_exposure)
        close(result["short_exposure"], reference.short_exposure)


def main():
    if sys.argv[1] == "--describe":
        describe_source(Path(sys.argv[2]))
        return
    original_csv, report_path, kernel_path, exceptions_path = map(Path, sys.argv[1:])
    import_at("backend.exceptions", exceptions_path)
    kernel = import_at("beacon_original_portfolio_overlap", kernel_path)
    report = json.loads(report_path.read_text())
    source_rows = verify_source(report["case"], original_csv)
    verify_reference(report, kernel)
    print(json.dumps({
        "selected_source_rows": source_rows,
        "input_sha256": report["input_sha256"],
        "quality": report["quality"],
        "system": report["system"],
        "unwind": report["unwind"],
        "pair_count": len(report["pairs"]),
    }, indent=2))


if __name__ == "__main__":
    main()
