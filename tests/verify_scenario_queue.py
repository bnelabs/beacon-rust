"""Verify durable scenario jobs through the packaged CLI."""

import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import time


def command(binary, workspace, *args, error=None):
    result = subprocess.run([str(binary), "--db", str(workspace), *map(str, args)],
                            capture_output=True, text=True, timeout=15)
    if error is not None:
        assert result.returncode and error in result.stderr, result.stderr
        return None
    assert result.returncode == 0, result.stderr
    return json.loads(result.stdout)


def verify_history(binary, root, inputs):
    db = root / "scenario.redb"
    case = root / "prepared EBA case.json"
    envelope = {"schema_version": 1, "method": "portfolio_overlap", "input": inputs}
    case.write_text(json.dumps(envelope))
    expected = command(binary, db, "scenario", "run-case", case)
    first = command(binary, db, "job", "submit-scenario", case, "--request-key", "eba")
    assert first["state"]["status"] == "queued" and first["scenario_method"] == "portfolio_overlap"
    assert first == command(binary, db, "job", "submit-scenario", case, "--request-key", "eba")

    # Replace the selected file after submission. The queued case and its threshold stay fixed.
    inputs["settings"]["unwind"]["minimum_share"] = 1
    case.write_text(json.dumps(envelope))
    command(binary, db, "job", "submit-scenario", case, "--request-key", "eba", error="different job inputs")
    second = command(binary, db, "job", "submit-scenario", case)
    second_report = command(binary, db, "scenario", "run-case", case)
    assert second_report["unwind"]["holders"] == [] and len(expected["unwind"]["holders"]) == 1
    assert command(binary, db, "job", "cancel", second["id"])["state"]["status"] == "canceled"
    retry = command(binary, db, "job", "retry", second["id"])
    assert retry["retry_of"] == second["id"] and retry["request_sha256"] == second["request_sha256"]
    case.unlink()

    jobs = command(binary, db, "job", "work")
    assert [job["state"]["status"] for job in jobs] == ["completed", "canceled", "completed"]
    directory = root / "saved-result"
    assert command(binary, db, "job", "result", first["id"], "--output", directory) == expected
    assert json.loads((directory / "result.json").read_text()) == expected
    command(binary, db, "job", "result", second["id"], error="canceled job")
    assert command(binary, db, "job", "result", retry["id"]) == second_report

    archive = root / "scenario.beacon-backup"
    restored = root / "scenario-restored.redb"
    command(binary, db, "backup", "create", archive)
    command(binary, db, "backup", "restore", archive, restored)
    assert command(binary, restored, "job", "list") == jobs
    assert command(binary, restored, "job", "result", first["id"]) == expected
    bad = json.loads(archive.read_text())
    stored = bad["state"]["clearing_jobs"][0]["result"]
    tampered = json.loads(stored["report"])
    tampered["unwind"]["minimum_share"] = 0
    stored["report"] = json.dumps(tampered)
    damaged = root / "damaged.beacon-backup"
    damaged.write_text(json.dumps(bad))
    command(binary, db, "backup", "restore", damaged, root / "rejected.redb", error="digest")
    assert not (root / "rejected.redb").exists()
    print("Queued EBA inputs survived file replacement, cancellation, retry, backup and exact report replay.")


def wait_for_child(parent):
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        for row in subprocess.check_output(["ps", "-axo", "pid=,ppid=,command="], text=True).splitlines():
            fields = row.strip().split(maxsplit=2)
            if len(fields) == 3 and int(fields[1]) == parent.pid and fields[2].endswith("job scenario-worker"):
                return int(fields[0])
        assert parent.poll() is None, "The calculation finished before the cancellation check."
        time.sleep(0.01)
    raise AssertionError("The calculation did not start a child worker.")


def stopped(pid):
    for _ in range(100):
        status = subprocess.run(["ps", "-p", str(pid), "-o", "stat="], capture_output=True, text=True)
        if status.returncode or status.stdout.lstrip().startswith("Z"):
            return True
        time.sleep(0.02)
    return False


def verify_stopping(binary, root, fixture):
    case = root / "interruptible.json"
    fixture["institutions"] = [
        {"id": f"I{index:04d}", "interbank_assets": 1, "interbank_obligations": 1}
        for index in range(600)
    ]
    case.write_text(json.dumps({"schema_version": 1, "method": "estimated_links", "input": fixture}))
    for mode in ("cancel", "interrupt"):
        db = root / (mode + ".redb")
        entry = command(binary, db, "job", "submit-scenario", case)
        with subprocess.Popen([str(binary), "--db", str(db), "job", "work"], stdout=subprocess.PIPE) as worker:
            try:
                pid = wait_for_child(worker)
                if mode == "cancel":
                    assert command(binary, db, "job", "cancel", entry["id"])["state"]["status"] == "canceled"
                    expected = "canceled"
                else:
                    worker.kill()
                    expected = "interrupted"
                worker.communicate(timeout=10)
                assert stopped(pid), "The scenario worker remained alive after cancellation or parent exit."
                assert command(binary, db, "job", "list")[0]["state"]["status"] == expected
                command(binary, db, "job", "result", entry["id"], error="No result")
            finally:
                if worker.poll() is None:
                    worker.kill()
                    worker.wait(timeout=5)
    print("A running calculation stopped on cancellation and after forced worker exit, leaving no result.")


def verify_old_backup(binary, previous, root):
    db = root / "previous.redb"
    report = command(previous, db, "job", "submit", "--example", "--cutoff", "2025-01-06")
    command(previous, db, "job", "work")
    expected = command(previous, db, "job", "result", report["id"])
    archive = root / "previous.beacon-backup"
    restored = root / "previous-restored.redb"
    old = command(previous, db, "backup", "create", archive)
    new = command(binary, db, "backup", "restore", archive, restored)
    assert new["content_sha256"] == old["content_sha256"]
    assert command(binary, restored, "job", "result", report["id"]) == expected
    print("The original clearing job and backup digest survived an upgrade from 0.20.0.")


if __name__ == "__main__":
    source = Path(__file__).resolve().parents[1]
    with TemporaryDirectory(prefix="beacon-scenario-queue-") as directory:
        root = Path(directory)
        binary = Path(sys.argv[1]).resolve()
        verify_history(binary, root, json.loads((source / "examples/eba-june-2025/portfolio-case.json").read_text()))
        if len(sys.argv) == 3:
            verify_stopping(binary, root, json.loads((source / "fixtures/network-estimation/scenario.json").read_text()))
            verify_old_backup(binary, Path(sys.argv[2]).resolve(), root)
