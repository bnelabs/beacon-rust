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
ROOT = Path(__file__).resolve().parents[1]
THREE_BANK = ROOT / "fixtures" / "three-bank"


def prepare_fixture(folder):
    manifest = json.loads((THREE_BANK / "manifest.json").read_text())
    manifest["dataset_id"] = "hosted-import-benchmark"
    manifest["title"] = "Hosted import benchmark"
    template = manifest["series"][0]
    series_keys = [f"BENCHMARK.DAILY.{index:02}" for index in range(SERIES_COUNT)]
    manifest["series"] = [{**template, "series_key": key} for key in series_keys]
    (folder / "manifest.json").write_text(json.dumps(manifest) + "\n")
    shutil.copyfile(THREE_BANK / "exposures.csv", folder / "exposures.csv")
    with (folder / "observations.csv").open("w", newline="") as output:
        rows = csv.writer(output)
        rows.writerow(("provider", "series_key", "period", "revision", "published_at", "unit", "value"))
        for index in range(PERIOD_COUNT):
            period = date(2018, 1, 1) + timedelta(days=index)
            for position, key in enumerate(series_keys):
                value = f"{(index + position) % 101 / 10:.1f}"
                rows.writerow((template["provider"], key, period, 1, "", template["unit"], value))
    return (folder / "observations.csv").stat().st_size


def import_once(binary, folder):
    started = perf_counter()
    result = subprocess.run(
        ["/usr/bin/time", "-l", binary, "--db", folder / "workspace.redb",
         "import", folder / "manifest.json"],
        text=True, capture_output=True, check=True, timeout=45,
    )
    elapsed = perf_counter() - started
    memory = re.search(r"^\s*(\d+)\s+maximum resident set size\s*$", result.stderr, re.MULTILINE)
    assert memory and int(memory[1]) > 0, "macOS did not report peak resident memory."
    return json.loads(result.stdout), {
        "elapsed_ms": round(elapsed * 1000, 3),
        "peak_resident_bytes": int(memory[1]),
    }


def main(binary):
    expected = SERIES_COUNT * PERIOD_COUNT
    with TemporaryDirectory(prefix="beacon-import-benchmark-") as temporary:
        folder = Path(temporary)
        input_size = prepare_fixture(folder)
        first, new_store = import_once(binary, folder)
        repeated, existing_store = import_once(binary, folder)
        assert first["inserted_observations"] == expected
        assert first["inserted_network_editions"] == 2
        assert first["already_present"] == 0
        assert repeated["inserted_observations"] == repeated["inserted_network_editions"] == 0
        assert repeated["already_present"] == expected + 2
        print(json.dumps({
            "series": SERIES_COUNT,
            "periods": PERIOD_COUNT,
            "observations": expected,
            "network_editions": first["inserted_network_editions"],
            "observation_csv_bytes": input_size,
            "workspace_bytes": (folder / "workspace.redb").stat().st_size,
            "fresh_import": new_store,
            "repeat_import": existing_store,
        }, indent=2))


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
