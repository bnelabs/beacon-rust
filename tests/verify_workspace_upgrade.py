"""Exercise both native storage layouts with two released or candidate binaries."""

import csv
import json
from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory


FIXTURE = Path(__file__).resolve().parents[1] / "fixtures" / "three-bank"
DATASET = "three-bank-example"
EARLY = "2025-01-09"
BEFORE_PUBLICATION = "2099-01-02T11:00:00.123456788Z"
PUBLICATION = "2099-01-02T11:00:00.123456789Z"


def command(binary, workspace, *args, error=None):
    result = subprocess.run(
        [binary, "--db", workspace, *args], capture_output=True, text=True, timeout=30
    )
    if error:
        assert result.returncode != 0 and error in result.stderr, result.stderr
        return None
    assert result.returncode == 0, result.stderr
    return json.loads(result.stdout)


def check(folder, candidate, previous):
    files = folder / "input"
    shutil.copytree(FIXTURE, files)
    manifest = files / "manifest.json"
    observations = files / "observations.csv"
    workspace = folder / "existing.redb"
    command(previous, workspace, "import", manifest)
    command(previous, workspace, "monitor", "threshold", "ecb-estr", "--above", "3")
    original = {
        date: command(previous, workspace, "as-of", DATASET, "--cutoff", date)
        for date in (EARLY, BEFORE_PUBLICATION, PUBLICATION)
    }
    monitored = ("monitor", "status", "--feed", "ecb-estr", "--cutoff", PUBLICATION)
    monitor = command(previous, workspace, *monitored)
    other_files = folder / "second"
    shutil.copytree(FIXTURE, other_files)
    other_manifest = other_files / "manifest.json"
    other_id = "second-dataset"
    other_definition = json.loads(other_manifest.read_text())
    other_manifest.write_text(json.dumps({**other_definition, "dataset_id": other_id}))
    command(previous, workspace, "import", other_manifest)
    other_view = command(previous, workspace, "as-of", other_id, "--cutoff", PUBLICATION)

    for date, expected in original.items():
        assert command(candidate, workspace, "as-of", DATASET, "--cutoff", date) == expected
    assert command(candidate, workspace, "import", manifest)["already_present"] == 5
    assert command(previous, workspace, "as-of", DATASET, "--cutoff", PUBLICATION) == original[PUBLICATION]

    with observations.open(newline="") as source:
        reader = csv.DictReader(source)
        first = next(reader)
        fields = reader.fieldnames
    with observations.open("w", newline="") as target:
        rows = csv.DictWriter(target, fieldnames=fields)
        rows.writeheader()
        rows.writerow({**first, "revision": 3, "published_at": PUBLICATION, "value": ""})
    assert command(candidate, workspace, "import", manifest)["inserted_observations"] == 1
    assert command(candidate, workspace, "import", manifest)["already_present"] == 3
    for date in (EARLY, BEFORE_PUBLICATION):
        assert command(candidate, workspace, "as-of", DATASET, "--cutoff", date) == original[date]
    after = command(candidate, workspace, "as-of", DATASET, "--cutoff", PUBLICATION)
    revised = next(row for row in after["inputs"]["observations"]
                   if row["data"]["series_key"] == first["series_key"])
    assert revised["data"]["revision"] == 3 and revised["data"]["value"] is None
    assert revised["data"]["published_at"] == PUBLICATION
    assert after["inputs"]["network"] == original[PUBLICATION]["inputs"]["network"]
    assert command(candidate, workspace, "as-of", other_id, "--cutoff", PUBLICATION) == other_view
    assert command(candidate, workspace, *monitored) == monitor

    with observations.open("w", newline="") as target:
        rows = csv.DictWriter(target, fieldnames=fields)
        rows.writeheader()
        rows.writerow({**first, "period": "2024-12-30"})
        rows.writerow({**first, "value": "99"})
    command(candidate, workspace, "import", manifest, error="Conflicting observation")
    assert command(candidate, workspace, "as-of", DATASET, "--cutoff", PUBLICATION) == after

    portable = folder / "portable.beacon-backup"
    written = command(candidate, workspace, "backup", "create", portable)
    for executable, name in ((previous, "rollback.redb"), (candidate, "restored.redb")):
        restored = folder / name
        assert command(executable, workspace, "backup", "restore", portable, restored) == written
        assert command(executable, restored, "as-of", DATASET, "--cutoff", PUBLICATION) == after
        assert command(executable, restored, "as-of", other_id, "--cutoff", PUBLICATION) == other_view
        assert command(executable, restored, *monitored) == monitor
        reexport = folder / (name + ".backup")
        command(executable, restored, "backup", "create", reexport)
        assert json.loads(reexport.read_text())["state"] == json.loads(portable.read_text())["state"]
    print("Native cutoff, revision, failed-import rollback, mixed storage and older-bundle restore passed.")


if __name__ == "__main__":
    with TemporaryDirectory(prefix="beacon-workspace-compatibility-") as directory:
        check(Path(directory), *(Path(arg).resolve() for arg in sys.argv[1:]))
