"""Measure a packaged BEACON import on a hosted macOS arm64 runner."""

import csv
from datetime import date, timedelta
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
from time import perf_counter

SERIES_COUNT = 32
PERIOD_COUNT = 2_000
REVISION_COUNT = 8
ROOT = Path(__file__).resolve().parents[1]
THREE_BANK = ROOT / "fixtures" / "three-bank"
BENCHMARK_ID = "hosted-import-benchmark"
FIELDS = ("provider", "series_key", "period", "revision", "published_at", "unit", "value")


def prepare_fixture(folder):
    manifest = json.loads((THREE_BANK / "manifest.json").read_text())
    manifest["dataset_id"] = BENCHMARK_ID
    manifest["title"] = "Hosted import benchmark"
    template = manifest["series"][0]
    series_keys = [f"BENCHMARK.DAILY.{index:02}" for index in range(SERIES_COUNT)]
    manifest["series"] = [{**template, "series_key": key} for key in series_keys]
    (folder / "manifest.json").write_text(json.dumps(manifest) + "\n")
    shutil.copyfile(THREE_BANK / "exposures.csv", folder / "exposures.csv")
    with (folder / "observations.csv").open("w", newline="") as output:
        rows = csv.writer(output)
        rows.writerow(FIELDS)
        for index in range(PERIOD_COUNT):
            period = date(2018, 1, 1) + timedelta(days=index)
            for position, key in enumerate(series_keys):
                value = f"{(index + position) % 101 / 10:.1f}"
                rows.writerow((template["provider"], key, period, 1, "", template["unit"], value))
    return (folder / "observations.csv").stat().st_size


def measure(binary, folder, *command):
    started = perf_counter()
    result = subprocess.run(
        ["/usr/bin/time", "-l", binary, "--db", folder / "workspace.redb", *command],
        text=True, capture_output=True, check=True, timeout=45,
    )
    elapsed = perf_counter() - started
    memory = re.search(r"^\s*(\d+)\s+maximum resident set size\s*$", result.stderr, re.MULTILINE)
    assert memory and int(memory[1]) > 0, "macOS did not report peak resident memory."
    return json.loads(result.stdout), {
        "elapsed_ms": round(elapsed * 1000, 3),
        "peak_resident_bytes": int(memory[1]),
    }


def import_once(binary, folder):
    return measure(binary, folder, "import", folder / "manifest.json")


def space(db):
    attributes = db.stat()
    return {"logical_bytes": attributes.st_size, "allocated_bytes": attributes.st_blocks * 512}


def benchmark(binary, folder):
    expected = SERIES_COUNT * PERIOD_COUNT
    folder.mkdir()
    db = folder / "workspace.redb"
    input_size = prepare_fixture(folder)
    first, new_store = import_once(binary, folder)
    repeated, existing_store = import_once(binary, folder)
    assert first["inserted_observations"] == expected
    assert first["inserted_network_editions"] == 2
    assert first["already_present"] == 0
    assert repeated["inserted_observations"] == repeated["inserted_network_editions"] == 0
    assert repeated["already_present"] == expected + 2
    original_size = space(db)
    before, historical_read = measure(binary, folder, "as-of", BENCHMARK_ID, "--cutoff", "2019-01-01")
    assert before["inputs"]["observations"] == [] and before["inputs"]["network"] is None
    csv_path = folder / "observations.csv"
    with csv_path.open(newline="") as source:
        record = next(csv.DictReader(source))
    with (folder / "exposures.csv").open(newline="") as source:
        headings = source.readline()
    (folder / "exposures.csv").write_text(headings)
    revision_checks = []
    for revision in range(2, REVISION_COUNT + 2):
        with csv_path.open("w", newline="") as output:
            rows = csv.DictWriter(output, fieldnames=FIELDS)
            rows.writeheader()
            rows.writerow({**record, "revision": revision, "value": revision / 10})
        returned, measurement = import_once(binary, folder)
        assert returned["inserted_observations"] == 1 and returned["already_present"] == 0
        revision_checks.append(measurement)
    return before, {
        "observation_csv_bytes": input_size,
        "workspace_after_repeat": original_size,
        "workspace_after_revisions": space(db),
        "fresh_import": new_store,
        "repeat_import": existing_store,
        "read_before_local_receipt": historical_read,
        "single_row_revisions": revision_checks,
    }


def main(binary, baseline):
    with TemporaryDirectory(prefix="beacon-import-benchmark-") as temporary:
        folder = Path(temporary)
        before, old = benchmark(baseline, folder / "previous")
        current_view, new = benchmark(binary, folder / "current")
        assert before == current_view
        assert new["observation_csv_bytes"] == old["observation_csv_bytes"]
        assert new["workspace_after_repeat"]["logical_bytes"] * 4 < old["workspace_after_repeat"]["logical_bytes"]
        assert new["workspace_after_revisions"]["allocated_bytes"] * 4 < old["workspace_after_revisions"]["allocated_bytes"]
        print(json.dumps({
            "series": SERIES_COUNT,
            "periods": PERIOD_COUNT,
            "observations": SERIES_COUNT * PERIOD_COUNT,
            "separate_revision_imports": REVISION_COUNT,
            "v0.20.0": old,
            "candidate": new,
        }, indent=2))


if __name__ == "__main__":
    main(*(Path(arg).resolve() for arg in sys.argv[1:]))
