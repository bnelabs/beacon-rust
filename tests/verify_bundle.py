"""Exercise the extracted bundle in a fresh workspace, then compare with 6.2.4."""

import csv
import importlib.util
import json
import math
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

import numpy as np


def reference_kernel(path):
    spec = importlib.util.spec_from_file_location("beacon_reference", path)
    kernel = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = kernel
    spec.loader.exec_module(kernel)
    return kernel


def compare_reference(kernel, report):
    data = report["inputs"]["network"]["data"]
    results = report["result"]
    ids = [row["institution"] for row in data["endowments"]]
    positions = {name: i for i, name in enumerate(ids)}
    matrix = np.zeros((len(ids), len(ids)))
    for row in data["liabilities"]:
        matrix[positions[row["debtor"]], positions[row["creditor"]]] = row["amount"]
    endowments = [row["amount"] for row in data["endowments"]]
    override = report["assumptions"]["endowment_override"]
    if override:
        endowments[positions[override["institution"]]] = override["amount"]
    expected = kernel.sequential_clearing(matrix, endowments, node_ids=ids)

    assert expected.converged and results["converged"]
    paid = np.array([row["paid"] for row in results["institutions"]])
    np.testing.assert_allclose(paid, expected.payments, atol=1e-10, rtol=0)
    np.testing.assert_allclose(
        [row["creditor_loss"] for row in results["institutions"]],
        expected.losses_by_creditor,
        atol=1e-10,
        rtol=0,
    )
    assert math.isclose(results["total_shortfall"], expected.total_shortfall, abs_tol=1e-10)
    assert [row["defaulted"] for row in results["institutions"]] == expected.defaulted.tolist()
    assert results["iterations"] == expected.iterations
    nominal = matrix.sum(axis=1)
    ratios = np.divide(paid, nominal, out=np.zeros_like(paid), where=nominal > 0)
    residual = np.max(np.abs(np.minimum(nominal, endowments + matrix.T @ ratios) - paid))
    assert math.isclose(results["residual_max_abs"], residual, abs_tol=1e-12)
    assert math.isclose(sum(row["received"] for row in results["institutions"]), sum(paid))


def compare_layered_reference(kernel, report):
    data = report["inputs"]
    ids = [row["institution"] for row in data["endowments"]]
    positions = {name: i for i, name in enumerate(ids)}
    layers = []
    for source in data["layers"]:
        matrix = np.zeros((len(ids), len(ids)))
        for edge in source["liabilities"]:
            matrix[positions[edge["debtor"]], positions[edge["creditor"]]] = edge["amount"]
        layers.append(kernel.NetworkLayer(source["id"], matrix, seniority=source["seniority"]))
    expected = kernel.clear_multiplex(
        layers, [row["amount"] for row in data["endowments"]], node_ids=ids
    )
    result = report["result"]
    assert result["converged"] and expected.converged
    for layer in result["layers"]:
        np.testing.assert_allclose(
            [row["paid"] for row in layer["payments"]],
            expected.layer_payments[layer["id"]],
            atol=1e-10,
            rtol=0,
        )
    assert result["total_shortfall"] == expected.total_shortfall
    assert result["residual_max_abs"] == 0.0
    for i, row in enumerate(result["institutions"]):
        assert row["default_cause"] == expected.causes.get(i)
    assert result["iterations"] == expected.iterations


def main(app_path, kernel_path):
    binary = app_path.resolve() / "Contents/MacOS/beacon"
    fixture = Path(__file__).resolve().parents[1] / "fixtures/three-bank"
    kernel = reference_kernel(kernel_path)

    with TemporaryDirectory(prefix="beacon-bundle-") as temporary:
        root = Path(temporary)
        db = root / "new" / "beacon.redb"

        def command(*args, error=None):
            result = subprocess.run(
                [str(binary), "--db", str(db), *map(str, args)],
                cwd=root,
                text=True,
                capture_output=True,
                timeout=30,
            )
            if error:
                assert result.returncode != 0 and error in result.stderr, result.stderr
                return
            assert result.returncode == 0, result.stderr
            return json.loads(result.stdout)

        imported = command("import", fixture / "manifest.json")
        assert imported["inserted_observations"] == 3
        assert imported["inserted_network_editions"] == 2
        dataset = imported["dataset_id"]
        assert command("list") == [[dataset, "Three-bank clearing example"]]
        hidden = command("as-of", dataset, "--cutoff", "2025-01-09")
        assert hidden["inputs"]["observations"] == [] and hidden["inputs"]["network"] is None
        command("run", dataset, "--cutoff", "2025-01-09", error="No certified network edition")

        monitored = command("monitor", "status")
        assert [feed["contract"]["id"] for feed in monitored] == [
            "fred-rrp", "ecb-estr", "bis-credit-ratio", "bis-credit-gap",
        ]
        assert all(feed["freshness"] == "unavailable" for feed in monitored)
        command("monitor", "threshold", "ecb-estr", "--above", "3")
        cached = command("monitor", "status", "--feed", "ecb-estr")[0]
        assert cached["threshold"] == {"direction": "at_or_above", "amount": 3}
        assert cached["threshold_met"] is None
        command("monitor", "threshold", "ecb-estr", "--clear")

        # The fixed replay cutoff is in the future of this actual local import.
        args = ("as-of", dataset, "--cutoff", "2099-12-31")
        before = command(*args)
        assert before["inputs"]["network"]["data"]["revision"] == 2
        assert before["inputs"]["network"]["receipt"]["clock"] == "local"
        repeated = command("import", fixture / "manifest.json")
        assert repeated["already_present"] == 5
        assert repeated["inserted_observations"] == repeated["inserted_network_editions"] == 0
        assert before == command(*args)

        refused = root / "refused"
        refused.mkdir()
        observations = (fixture / "observations.csv").read_text()
        exposures = (fixture / "exposures.csv").read_text()
        manifest = (fixture / "manifest.json").read_text()
        (refused / "manifest.json").write_text(manifest)
        (refused / "exposures.csv").write_text(exposures)
        (refused / "observations.csv").write_text(observations.replace("percent,2.75", "percent,5"))
        command("import", refused / "manifest.json", error="Conflicting observation")
        assert before == command(*args)

        destination = root / "report"
        report = command("run", dataset, "--cutoff", "2099-12-31", "--output", destination)
        assert report == command("replay", destination / "result.json")
        compare_reference(kernel, report)
        with (destination / "result.csv").open(newline="") as source:
            rows = list(csv.DictReader(source))
        assert len(rows) == len(report["result"]["institutions"])
        for csv_row, json_row in zip(rows, report["result"]["institutions"], strict=True):
            assert csv_row["input_digest"] == report["certificate"]["input_digest"]
            assert csv_row["as_of"] == report["inputs"]["as_of"]
            assert csv_row["solver_version"] == report["solver"]["version"]
            assert float(csv_row["paid"]) == json_row["paid"]
        command("demo", "--output", destination, error="Publish result folder")
        assert json.loads((destination / "result.json").read_text()) == report

        report["result"]["institutions"][0]["paid"] = 99
        tampered = root / "tampered.json"
        tampered.write_text(json.dumps(report))
        command("replay", tampered, error="Replay differs")

        early = command("demo", "--cutoff", "2025-01-06")
        late = command("demo", "--cutoff", "2025-01-09")
        stressed = command("demo", "--endowment", "C=0")
        for result in (early, late, stressed):
            compare_reference(kernel, result)
        assert early["inputs"]["network"]["data"]["revision"] == 1
        assert late["inputs"]["network"]["data"]["revision"] == 2
        assert early["result"]["total_shortfall"] == 14
        assert late["result"]["total_shortfall"] == 4
        layered = command("scenario", "layered")
        compare_layered_reference(kernel, layered)
        assert layered["result"]["total_shortfall"] == 12
        replay_file = root / "layered.json"
        replay_file.write_text(json.dumps(layered))
        assert layered == command("scenario", "replay-layered", replay_file)
        capped = command("scenario", "layered", "--max-iterations", "1")
        assert not capped["result"]["converged"] and capped["result"]["residual_max_abs"] == 2
        print("Layered clearing matched BEACON 6.2.4 payments and default causes and replayed exactly.")
        print("Fresh bundle passed import, restart, vintage, idempotence, export, replay and 6.2.4 parity.")
        print("Synthetic vintages: shortfalls of USD 14 and USD 4, with zero residual.")

if __name__ == "__main__":
    main(*(Path(arg) for arg in sys.argv[1:]))
