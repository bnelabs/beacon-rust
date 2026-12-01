"""Reconcile the Rust archive against both original FDIC responses."""

from collections import Counter
from datetime import datetime
from hashlib import sha256
import csv
import io
import json
from pathlib import Path
import sys


def main():
    source, evidence = map(Path, sys.argv[1:])
    raw_closures = (source / "closures.csv").read_bytes()
    raw_bankfind = (source / "bankfind.json").read_bytes()
    try:
        text = raw_closures.decode("utf-8-sig")
    except UnicodeDecodeError:
        text = raw_closures.decode("cp1252")
    closure_rows = csv.DictReader(io.StringIO(text))
    closure_rows.fieldnames = [name.strip() for name in closure_rows.fieldnames]
    closures = {(int(row["Cert"]), int(row["Fund"])): row for row in closure_rows}
    bankfind = {int(item["data"]["ID"]): item["data"] for item in json.loads(raw_bankfind)["data"]}
    report = json.loads((source / "view.json").read_text())
    receipt = report["receipt"]
    assert sha256(raw_closures).hexdigest() == receipt["closure_list_sha256"]
    assert sha256(raw_bankfind).hexdigest() == receipt["bankfind_response_sha256"]
    events = report["events"]
    assert len(events) == receipt["events"] >= 3000
    assert receipt["closure_list_events"] == len(closures) >= 500
    assert all(a["closed_on"] >= b["closed_on"] for a, b in zip(events, events[1:]))
    bankfind_ids, closure_ids, modern_matches = set(), set(), 0
    unmatched = []
    for event in events:
        amounts = event["bankfind"]
        if "closure" in event["identity"]:
            key = (event["certificate"], event["fund"])
            assert key not in closure_ids
            closure_ids.add(key)
            record = closures[key]
            assert event["closed_on"] == datetime.strptime(record["Closing Date"].strip(), "%d-%b-%y").date().isoformat()
            assert event["name"] == record["Bank Name"].strip()
            assert event["state"] == record["State"].strip()
            modern_matches += amounts is not None
            if amounts is None:
                unmatched.append({"certificate": event["certificate"], "fund": event["fund"], "closed_on": event["closed_on"]})
        if amounts is not None:
            row_id = amounts["id"]
            assert row_id not in bankfind_ids
            bankfind_ids.add(row_id)
            reference = bankfind[row_id]
            assert event["closed_on"] == datetime.strptime(reference["FAILDATE"], "%m/%d/%Y").date().isoformat()
            assert event["state"] == reference["CITYST"].rsplit(",", 1)[1].strip()
            for column, key in [("QBFASSET", "last_assets_usd"), ("QBFDEP", "last_deposits_usd"), ("COST", "estimated_loss_usd")]:
                value = reference[column]
                if value is None:
                    assert amounts[key] is None
                else:
                    assert abs(amounts[key] - value * 1000) <= .51
    assert set(closures) == closure_ids and set(bankfind) == bankfind_ids
    assert modern_matches == receipt["matched_events"]
    svb = next(event for event in events if (event["certificate"], event["fund"]) == (24735, 10539))
    assert svb["closed_on"] == "2023-03-10" and svb["bankfind"]["last_assets_usd"] == 209_026_000_000
    with (evidence / "california-2023.csv").open() as stream:
        csv_events = list(csv.DictReader(stream))
    selected = json.loads((source / "california.json").read_text())["events"]
    assert all(event["state"] == "CA" and event["closed_on"].startswith("2023-") for event in selected)
    assert [(int(row["fdic_certificate"]), row["closed_on"]) for row in csv_events] == [
        (row["certificate"], row["closed_on"]) for row in selected
    ]
    print(json.dumps({
        "events": len(events),
        "bankfind_events": len(bankfind_ids),
        "closure_list_events": len(closure_ids),
        "matched_events": modern_matches,
        "closure_list_only": unmatched,
        "first_closure": events[-1]["closed_on"],
        "most_recent_closure": events[0]["closed_on"],
        "locations": len(Counter(row["state"] for row in events)),
        "missing_certificate": sum(row["certificate"] is None for row in events),
        "california_2023": len(selected),
    }, indent=2))


if __name__ == "__main__":
    main()
