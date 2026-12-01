"""Exercise the extracted bundle in a fresh workspace, then compare with 6.2.4."""

import csv
import importlib.util
import json
import math
import os
import plistlib
import re
from hashlib import sha256
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import select
import shlex
import subprocess
import sys
from tempfile import TemporaryDirectory
from threading import Thread
from types import ModuleType
from xml.etree import ElementTree
from zipfile import ZipFile

import numpy as np


def reference_module(path, name):
    spec = importlib.util.spec_from_file_location(name, path)
    kernel = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = kernel
    spec.loader.exec_module(kernel)
    return kernel


def verify_scenario_tools(binary, root, call, send):
    methods = {
        "priority": "layered",
        "forced_sales": "fire-sale",
        "funding": "funding-spiral",
        "regulatory": "balance-sheet",
        "estimated_links": "estimate-network",
        "price_fit": "fit-price-impact",
        "portfolio_overlap": "portfolio-overlap",
    }
    summaries = {}
    for index, (method, command) in enumerate(methods.items()):
        full = json.loads(subprocess.check_output([str(binary), "scenario", command], cwd=root))
        summary = call("run_scenario", {"method": method}, 50 + index)["structuredContent"]
        summaries[method] = summary
        assert len(summary["report_sha256"]) == 64
        assert summary["input_checksum"] == (full.get("input_digest") or full["input_sha256"])
        if "scenario_digest" in full:
            assert summary["result_checksum"] == full["scenario_digest"]
        checked = call("verify_scenario", {"method": method, "report_json": json.dumps(full)}, 60 + index)
        assert not checked.get("isError"), checked
        assert checked["structuredContent"] == {**summary, "replayed": True}
        if method == "priority":
            assert summary["currency"] == full["inputs"]["unit"]
            assert summary["unpaid"] == full["result"]["total_shortfall"]
            full["result"]["total_paid"] += 1
            assert call("verify_scenario", {"method": method, "report_json": json.dumps(full)}, 70)["isError"]
    assert summaries["portfolio_overlap"]["observed_on"] == "2025-06-30"
    assert summaries["portfolio_overlap"]["focus"]["minimum_share"] == 0.25
    assert summaries["regulatory"]["rule_edition"] == "bcbs_covered2026"
    assert summaries["estimated_links"]["data_kind"] == "estimated"
    assert call("run_scenario", {"use_selected_case": True}, 71)["isError"]
    assert call("run_scenario", {"use_selected_case": True, "method": "priority"}, 72)["isError"]
    assert call("run_scenario", {"method": "priority", "input_json": "null"}, 73)["isError"]
    assert call("run_scenario", {"method": "unknown"}, 74)["isError"]
    assert call("run_scenario", {"method": "price_fit", "settings_json": "{}"}, 75)["isError"]
    undeclared = send("tools/call", {
        "name": "run_scenario", "arguments": {"method": "priority", "path": "unshared-file.json"},
    }, 76)
    assert "error" in undeclared or undeclared["result"].get("isError"), undeclared
    thin = summaries["estimated_links"]
    settings = json.dumps({
        "absolute_tolerance": 1e-9, "max_balance_iterations": 5000, "draws": 3,
        "concentration": 1.0, "seed": 42, "percentiles": [5, 50, 95],
        "clearing": {"absolute_tolerance": 1e-10, "relative_tolerance": 1.7763568394002505e-15, "max_iterations": 10000},
    })
    adjusted = call("run_scenario", {"method": "estimated_links", "settings_json": settings}, 77)["structuredContent"]
    assert adjusted["draws"] == 3 and adjusted["input_checksum"] == thin["input_checksum"]
    assert adjusted["result_checksum"] != thin["result_checksum"] and adjusted["report_sha256"] != thin["report_sha256"]


def verify_local_tools(binary, root, version, modern=False, monitoring_db=None, manage=False):
    arguments = [str(binary), "mcp"]
    if monitoring_db:
        arguments.extend(("--monitoring-db", str(monitoring_db)))
    if manage:
        arguments.append("--allow-monitoring-changes")
    with subprocess.Popen(
        arguments, cwd=root, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        stderr=subprocess.PIPE, text=True,
    ) as client:
        def send(method, parameters, request_id=None):
            if modern:
                parameters = {**parameters, "_meta": {
                    "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                    "io.modelcontextprotocol/clientInfo": {"name": "beacon-hosted-verification", "version": "1"},
                    "io.modelcontextprotocol/clientCapabilities": {},
                }}
            message = {"jsonrpc": "2.0", "method": method, "params": parameters}
            if request_id is not None:
                message["id"] = request_id
            client.stdin.write(json.dumps(message) + "\n")
            client.stdin.flush()
            if request_id is None:
                return None
            ready, _, _ = select.select([client.stdout], [], [], 10)
            assert ready, f"Timed out waiting for {method}"
            line = client.stdout.readline()
            assert line, f"BEACON closed before answering {method}"
            response = json.loads(line)
            assert response.get("id") == request_id, response
            return response

        try:
            if modern:
                initialization = send("server/discover", {}, 1)["result"]
                assert "2026-07-28" in initialization["supportedVersions"]
                server_info = initialization["_meta"]["io.modelcontextprotocol/serverInfo"]
            else:
                initialization = send("initialize", {
                    "protocolVersion": "2025-11-25", "capabilities": {},
                    "clientInfo": {"name": "beacon-hosted-verification", "version": "1"},
                }, 1)["result"]
                send("notifications/initialized", {})
                server_info = initialization["serverInfo"]
            assert server_info["name"] == "beacon-rust"
            assert server_info["version"] == version
            listed = send("tools/list", {}, 2)["result"]["tools"]
            assert {tool["name"] for tool in listed} == {
                "list_datasets", "inspect_cutoff", "run_clearing", "describe_models",
                "fit_sale_impact", "run_fitted_fire_sale", "fit_liquidity", "replay_liquidity",
                "inspect_fed_borrowing", "test_funding_shock",
                "compare_weekly_liquidity",
                "monitor_list", "monitor_inspect", "monitor_refresh", "monitor_schedule",
                "monitor_threshold",
                "monitor_gdp_history", "monitor_refresh_gdp_history",
                "monitor_bank_failures", "monitor_refresh_bank_failures",
                "run_portfolio_overlap", "fit_forecast_study",
                "monitor_list_sources", "monitor_source_as_of", "monitor_refresh_source",
                "fit_monthly_forecast", "monitor_fit_monthly_forecast",
                "run_scenario", "verify_scenario",
            }
            assert {tool["name"] for tool in listed if not tool["annotations"]["readOnlyHint"]} == {
                "monitor_refresh", "monitor_schedule", "monitor_threshold", "monitor_refresh_gdp_history",
                "monitor_refresh_source",
                "monitor_refresh_bank_failures",
            }
            def call(name, arguments, request_id):
                return send("tools/call", {"name": name, "arguments": arguments}, request_id)["result"]

            if not monitoring_db:
                verify_scenario_tools(binary, root, call, send)

            gdp = call("monitor_gdp_history", {"quarter": "2024Q1", "known_by": "2024-05-30"}, 35)
            if monitoring_db:
                assert not gdp.get("isError") and gdp["structuredContent"]["releases"] == []
            else:
                assert gdp["isError"]
            failures = call("monitor_bank_failures", {"state": "CA", "from": "2023-01-01"}, 44)
            if monitoring_db:
                assert not failures.get("isError") and failures["structuredContent"]["events"] == []
            else:
                assert failures["isError"]
            if not manage:
                assert call("monitor_refresh_gdp_history", {}, 36)["isError"]
                assert call("monitor_refresh_source", {"source": "treasury-bills-average-rate"}, 40)["isError"]
                assert call("monitor_refresh_bank_failures", {}, 45)["isError"]
            saved_sources = call("monitor_list_sources", {}, 41)
            if monitoring_db:
                assert saved_sources["structuredContent"]["sources"] == []
            else:
                assert saved_sources["isError"]
            overlap = call("run_portfolio_overlap", {}, 37)["structuredContent"]
            assert overlap["recipe"] == "portfolio-overlap-1.0.0"
            assert overlap["currency"] == "EUR" and overlap["observed_on"] == "2025-06-30"
            assert overlap["quality"]["retained_instruments"] == 12
            assert overlap["system"]["gross_exposure"] > 1000
            assert call("run_portfolio_overlap", {"use_selected_file": True}, 38)["isError"]
            assert call("fit_forecast_study", {"input_json": '{"schema_version":1,"archives":[]}'}, 39)["isError"]
            assert call("fit_monthly_forecast", {"input_json": "{}"}, 42)["isError"]
            missing = {"target": "no-such-target", "signals": ["no-such-signal"],
                       "months": ["2004-01", "2014-01", "2018-09", "2019-01", "2026-07"]}
            assert call("monitor_fit_monthly_forecast", missing, 43)["isError"]

            sample = call("run_clearing", {"known_by": "2025-01-06"}, 3)["structuredContent"]
            assert sample["unpaid"] == 14.0 and sample["residual"] == 0.0
            borrowing = call("inspect_fed_borrowing", {"cutoff": "2023-03-16T20:30:00Z"}, 31)
            assert borrowing["structuredContent"]["latest"]["usd_millions"] == 152853
            denied = call("inspect_fed_borrowing", {"cutoff": "2023-03-16", "use_selected_archive": True}, 32)
            assert denied["isError"] and "--fed-borrowing-archive" in denied["content"][0]["text"]
            denied = call("compare_weekly_liquidity", {"week": "2023-03-15"}, 33)
            assert denied["isError"] and "--funding-report" in denied["content"][0]["text"]
            denied = call("test_funding_shock", {"market": "us", "day": "2019-09-13",
                                                  "widening_bps": 25, "volume_drop_percent": 30}, 46)
            assert denied["isError"] and "--funding-report" in denied["content"][0]["text"]
            denied = call("run_clearing", {"dataset": "unshared", "known_by": "2025-01-06"}, 4)
            assert denied["isError"] and "bundled examples" in denied["content"][0]["text"]
            fit = call("fit_sale_impact", {}, 5)["structuredContent"]
            assert math.isclose(fit["fit_with_reduced_outlier_weight"]["price_impact"], 4 / 7, abs_tol=1e-12)
            assert fit["meets_scenario_check"] is True and fit["scenario_check_failure"] is None
            assert fit["outlier_allowance"] > 0 and "records_received_after_evaluation" in fit
            assert "input" not in fit and "sales" not in fit
            fitted = call("run_fitted_fire_sale", {}, 6)["structuredContent"]
            assert fitted["fit"]["input_sha256"] == fit["input_sha256"]
            assert fitted["unpaid_without_price_impact"] == 50.0
            denied = call("fit_sale_impact", {"use_selected_files": True}, 7)
            assert denied["isError"] and "Choose a sale history" in denied["content"][0]["text"]
            model = call("describe_models", {"id": "price-impact"}, 8)["structuredContent"]["models"]
            assert len(model) == 1 and model[0]["availability"] == "fit_locally"
            assert call("describe_models", {"id": "unknown"}, 9)["isError"]
            inspection = call("inspect_cutoff", {"known_by": "2025-01-06"}, 10)["structuredContent"]
            assert inspection["missing_observation_count"] <= inspection["observation_count"]
            assert inspection["certification_policy"]
            public_study = call("list_datasets", {}, 11)["structuredContent"]["public_study"]
            assert public_study["id"] == "bis-march-2023"
            freeze = call("run_clearing", public_study["funding_freeze_arguments"], 12)["structuredContent"]
            assert math.isclose(freeze["unpaid"], 154_716_190_469.91418, abs_tol=0.01)
            details = call("inspect_cutoff", {"public_study": True}, 13)["structuredContent"]
            assert details["network_links"] == 90 and "Bank for International Settlements" in details["network_source"]
            series = call("monitor_list", {}, 14)["structuredContent"]["feeds"]
            assert {feed["id"] for feed in series} >= {
                "ecb-estr", "nyfed-sofr", "bls-cpi",
                "ecb-bank-lcr", "ecb-bank-cet1", "ecb-bank-npl",
                "ofr-repo-overnight-open", "ofr-repo-over-30d",
            }
            scope = {"feed": "ecb-estr"}
            inspection = call("monitor_inspect", scope, 15)
            if monitoring_db is None:
                assert inspection["isError"] and "outside the scope" in inspection["content"][0]["text"]
            else:
                assert inspection["structuredContent"]["contract"]["id"] == "ecb-estr"
            if manage:
                scheduled = call("monitor_schedule", {**scope, "every_hours": 6}, 16)["structuredContent"]
                assert scheduled["schedule"]["every_hours"] == 6
                threshold = call("monitor_threshold", {**scope, "above": 8.5}, 17)["structuredContent"]
                assert threshold["threshold"]["amount"] == 8.5
            else:
                assert call("monitor_refresh", scope, 16)["isError"]
                assert call("monitor_schedule", {**scope, "every_hours": 6}, 17)["isError"]
            funding_model = call("describe_models", {"id": "funding-neighbors"}, 18)["structuredContent"]["models"]
            assert len(funding_model) == 1 and funding_model[0]["availability"] == "fit_locally"
            forest = call("describe_models", {"id": "funding-isolation-forest"}, 34)["structuredContent"]["models"]
            assert len(forest) == 1 and forest[0]["version"] == "funding-isolation-forest-1.0.0"
            denied = call("fit_liquidity", {"from": "2018-04-03", "through": "2019-09-17", "markets": ["us"]}, 19)
            assert denied["isError"] and "public funding permission" in denied["content"][0]["text"]
            denied = call("replay_liquidity", {"day": "2019-09-17"}, 20)
            assert denied["isError"] and "saved liquidity report" in denied["content"][0]["text"]
        finally:
            client.stdin.close()
            try:
                client.wait(timeout=5)
            except subprocess.TimeoutExpired:
                client.kill()
                client.wait()
    assert client.returncode == 0, "MCP server failed to exit after stdin closed"
    print("The local MCP client discovered BEACON tools, ran clearing and fitting, and refused unshared inputs.")


def verify_filings(command, root):
    source = Path(__file__).resolve().parents[1] / "fixtures" / "filings" / "jpm-filings-excerpt.json"
    workspace = root / "filings.redb"
    options = ("--company", "19617")
    command("filings", "import", source, "--company", "1", workspace=workspace, error="different company")
    imported = command("filings", "import", source, *options, workspace=workspace)
    assert imported["imported"]["added_or_revised"] == 3
    assert imported["imported"]["receipt"]["response_sha256"] == sha256(source.read_bytes()).hexdigest()
    first = imported["imported"]["receipt"]["first_seen_at"]
    view = command("filings", "status", *options, "--cutoff", first, workspace=workspace)
    assert view["filings"][0]["filing"]["period_end"] == "2026-09-30"
    assert view["filings"][0]["filing"]["filed_on"] == "2026-11-03"
    assert view["filings"][0]["index_url"].endswith("0001628280-26-069523-index.htm")
    assert view["filings"][0]["receipt"]["origin"] == "imported_file"
    past = ("--cutoff", "2026-11-10")
    assert command("filings", "status", *options, *past, workspace=workspace)["filings"] == []
    replay = command("filings", "import", source, *options, workspace=workspace)
    assert replay["imported"]["added_or_revised"] == 0
    assert replay["imported"]["receipt"] == imported["imported"]["receipt"]
    archive = root / "filings.beacon-backup"
    restored = root / "restored-filings.redb"
    command("backup", "create", archive, workspace=workspace)
    command("backup", "verify", archive)
    command("backup", "restore", archive, restored)
    assert command("filings", "status", *options, "--cutoff", first, workspace=restored) == view
    assert command("filings", "status", *options, *past, workspace=restored)["filings"] == []
    print("SEC filing dates, local receipts and older cutoffs survived portable backup and restore.")


def verify_fed_borrowing(command, root):
    archive = root / "march-fed-borrowing.json"
    summary = command("fed-borrowing", "sample", "--output", archive)
    assert summary["releases"] == 3
    before = command("fed-borrowing", "inspect", archive, "--cutoff", "2023-03-16T20:29:59Z")
    after = command("fed-borrowing", "inspect", archive, "--cutoff", "2023-03-16T20:30:00Z")
    assert before["input_sha256"] == after["input_sha256"] == summary["input_sha256"]
    assert before["releases"][0]["usd_millions"] == 4581
    assert after["releases"][0]["usd_millions"] == 152853
    assert after["weekly_change_usd_millions"] == 148272
    receipt = command(
        "fed-borrowing", "inspect", archive,
        "--cutoff", "2023-03-16T20:30:00Z", "--local-receipt",
    )
    assert receipt["releases"] == []
    print("Fed borrowing archive verified against the published release instant and receipt clock.")


def verify_public_study(command, kernel, root):
    files = root / "public-study-files"
    assert set(command("starter-files", "--study", "--output", files)["files"]) == {
        "manifest.json", "observations.csv", "exposures.csv", "bis-claims.csv", "README.md",
    }
    assert sha256((files / "bis-claims.csv").read_bytes()).hexdigest() == (
        "ef48313f1b82dd3e06f2b226a2a2bf2e3e1611f353cda67af0261ed92fe03501"
    )
    command("study", "--cutoff", "2026-11-29", error="No certified network edition")
    baseline = command("study")
    output = root / "public-study-result"
    freeze = command("study", "--funding-freeze", "--output", output)
    assert freeze == command("replay", output / "result.json")
    assert freeze["certificate"] == baseline["certificate"]
    assert baseline["result"]["total_shortfall"] == 0
    assert freeze["result"]["residual_max_abs"] < 0.001
    network = freeze["inputs"]["network"]["data"]
    ids = [row["institution"] for row in network["endowments"]]
    assert len(ids) == 10 and len(network["liabilities"]) == 90
    matrix = np.zeros((len(ids), len(ids)))
    for row in network["liabilities"]:
        matrix[ids.index(row["debtor"]), ids.index(row["creditor"])] = row["amount"] / 1e9
    cash = [0 if row["institution"] == "FR" else row["amount"] / 1e9 for row in network["endowments"]]
    comparison = kernel.sequential_clearing(matrix, cash, node_ids=ids)
    assert comparison.converged
    payments = [row["paid"] / 1e9 for row in freeze["result"]["institutions"]]
    np.testing.assert_allclose(payments, comparison.payments, atol=1e-7, rtol=0)
    assert [row["defaulted"] for row in freeze["result"]["institutions"]] == comparison.defaulted.tolist()
    print("The public BIS study preserved 90 bilateral claims and agreed with the pinned clearing kernel.")


def verify_assistant_provider(binary, root):
    steps = []
    class Provider(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def reply(self, body):
            assert self.headers["Authorization"] == "Bearer synthetic-test-token"
            payload = json.dumps(body).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(payload)))
            self.end_headers()
            self.wfile.write(payload)

        def do_GET(self):
            assert self.path == "/v1/models"
            steps.append("models")
            self.reply({"data": [{"id": "synthetic-tool-model"}]})

        def do_POST(self):
            assert self.path == "/v1/chat/completions"
            body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            assert body["model"] == "synthetic-tool-model" and body["max_completion_tokens"] > 0
            tool_names = {item["function"]["name"] for item in body["tools"]}
            assert {"run_clearing", "fit_sale_impact", "run_scenario", "verify_scenario"} <= tool_names
            assert not any(name.startswith("monitor_") for name in tool_names)
            if body["messages"][-1]["role"] == "user":
                steps.append("task")
                calls = [
                    ("run_clearing", {"known_by": "2025-01-06"}),
                    ("fit_sale_impact", {}),
                    ("read_private_file", {"path": "outside-the-workspace"}),
                    ("run_scenario", {"method": "portfolio_overlap"}),
                ]
                message = {"role": "assistant", "content": None, "tool_calls": [
                    {"id": f"call-{i}", "type": "function",
                     "function": {"name": name, "arguments": json.dumps(arguments)}}
                    for i, (name, arguments) in enumerate(calls)
                ]}
            else:
                steps.append("tool results")
                returned = {row["tool_call_id"]: json.loads(row["content"])
                            for row in body["messages"] if row["role"] == "tool"}
                assert returned["call-0"]["unpaid"] == 14
                assert returned["call-1"]["later_sales"] == 2
                assert returned["call-2"] == {"error": "BEACON does not provide that tool."}
                assert returned["call-3"]["observed_on"] == "2025-06-30" and returned["call-3"]["currency"] == "EUR"
                assert "synthetic-test-token" not in json.dumps(body)
                message = {"role": "assistant", "content": "USD 14 remains unpaid in the synthetic example."}
            self.reply({"choices": [{"message": message}]})

    with ThreadingHTTPServer(("127.0.0.1", 0), Provider) as server:
        worker = Thread(target=server.serve_forever, daemon=True)
        worker.start()
        try:
            identity = ["--provider", "compatible", "--base-url", f"http://127.0.0.1:{server.server_port}/v1"]
            env = {**os.environ, "BEACON_ASSISTANT_API_KEY": "synthetic-test-token"}
            def assistant_command(*arguments):
                result = subprocess.run([str(binary), "assistant", *arguments], cwd=root, env=env,
                                        text=True, capture_output=True, timeout=25)
                assert result.returncode == 0, result.stderr
                return json.loads(result.stdout)

            assert assistant_command("models", *identity)["models"] == ["synthetic-tool-model"]
            assert assistant_command("models", *identity, "--details")["models"] == [
                {"id": "synthetic-tool-model"}
            ]
            assert steps == ["models", "models"]
            report = assistant_command("run", *identity, "--model", "synthetic-tool-model",
                                       "--task", "Use local BEACON tools.")
            assert report["answer"].startswith("USD 14") and len(report["tool_calls"]) == 4
            assert steps == ["models", "models", "task", "tool results"]
        finally:
            server.shutdown()
            worker.join(timeout=5)
    print("A simulated inference provider received authenticated requests and real model results through the same BEACON tools.")


def verify_legacy_exports(command, root, fixtures, parquet_manifest):
    inputs = root / "original-files"
    inputs.mkdir()
    unused_db = root / "export-does-not-use-this.redb"
    imported_db = root / "opened-prepared-exports.redb"
    legacy = fixtures / "legacy-snapshot" / "export.json"
    example = json.loads(legacy.read_text())
    code = example["files"][0]["code"]
    original = inputs / "snapshot.json"
    original_data = inputs / "panel.csv"
    outside = root / "panel.csv"
    payload = legacy.with_name("panel.csv").read_bytes()
    outside.write_bytes(payload)
    snapshot = {**example["snapshot"], "root": str(root), "files": {code: str(outside)}}
    original.write_text(json.dumps(snapshot))
    config = inputs / "mappings.json"
    config.write_text(json.dumps({code: example["files"][0]["csv"]["mapping"]}))
    exported = root / "prepared-snapshot"
    arguments = ("legacy", "export", "snapshot", original, "--mappings", config, "--output", exported)

    command(*arguments, workspace=unused_db, error="regular export file")
    assert not exported.exists()
    original_data.symlink_to(outside)
    command(*arguments, workspace=unused_db, error="regular export file")
    assert not exported.exists()
    original_data.unlink()
    original_data.write_bytes(payload)
    recorded = original.read_bytes()
    receipt = command(*arguments, workspace=unused_db)
    assert receipt["payload_files"] == 1 and receipt["tables_for_review"] == 0
    portable = exported / "export.json"
    bundle = json.loads(portable.read_text())
    assert bundle["schema_version"] == 1
    assert not {"root", "files", "payload_bytes"} & bundle["snapshot"].keys()
    assert bundle["files"][0]["csv"]["index_columns"] == 1
    assert (exported / bundle["files"][0]["filename"]).read_bytes() == payload
    assert bundle["files"][0]["sha256"] == sha256(payload).hexdigest()
    result = command("legacy", "import", portable, workspace=imported_db)
    assert result["snapshot"]["import_sha256"] == receipt["import_sha256"]
    repeated = command("legacy", "import", legacy, workspace=imported_db)
    assert repeated == {**result, "inserted": False}
    before = portable.read_bytes()
    command(*arguments, workspace=unused_db, error="Publish legacy snapshot folder")
    assert portable.read_bytes() == before
    assert original.read_bytes() == recorded and original_data.read_bytes() == payload

    unmapped = root / "unmapped-snapshot"
    receipt = command("legacy", "export", "snapshot", original, "--output", unmapped, workspace=unused_db)
    assert receipt["tables_for_review"] == 1
    snapshot["payload_bytes"] += 1
    original.write_text(json.dumps(snapshot))
    refused = root / "wrong-size"
    command("legacy", "export", "snapshot", original, "--output", refused, workspace=unused_db,
            error="size differs from the original snapshot")
    assert not refused.exists()

    parquet_example = json.loads(parquet_manifest.read_text())
    parquet_spec = parquet_example["files"][0]
    parquet_bytes = parquet_manifest.with_name(parquet_spec["filename"]).read_bytes()
    inputs.joinpath("from-original.parquet").write_bytes(parquet_bytes)
    snapshot["payload_bytes"] = len(parquet_bytes)
    snapshot["files"][code] = "/old-installation/snapshots/from-original.parquet"
    original.write_text(json.dumps(snapshot))
    parquet_folder = root / "prepared-parquet"
    receipt = command("legacy", "export", "snapshot", original, "--mappings", config, "--output", parquet_folder,
                      workspace=unused_db)
    portable = parquet_folder / "export.json"
    assert json.loads(portable.read_text())["files"][0]["parquet"]["index_columns"] == ["__index_level_0__"]
    assert receipt["tables_for_review"] == 0
    parquet_db = root / "opened-prepared-parquet.redb"
    result = command("legacy", "import", portable, workspace=parquet_db)
    assert command("legacy", "import", parquet_manifest, workspace=parquet_db) == {**result, "inserted": False}
    before_release = command("legacy", "as-of", result["snapshot"]["snapshot_id"],
                             "--cutoff", "2025-01-04T11:59:59.999999999Z", workspace=parquet_db)
    assert not before_release["available"]

    for index, exposure in enumerate((fixtures / "legacy-exposure" / "export.json",
                                      parquet_manifest.parent / "exposure" / "export.json")):
        original_exposure = json.loads(exposure.read_text())
        original_manifest = inputs / "interbank_bilateral_exposures.manifest.json"
        original_manifest.write_text(json.dumps(original_exposure["manifest"]))
        payload = exposure.with_name(original_exposure["matrix"]["filename"]).read_bytes()
        matrix = inputs / (original_exposure["manifest"]["matrix_file"] if index else "normalized.csv")
        matrix.write_bytes(payload)
        override = [] if index else ["--matrix", matrix]
        folder = root / f"prepared-exposure-{index}"
        command("legacy", "export", "exposure", original_manifest, *override, "--unit", "usd",
                "--output", folder, workspace=unused_db)
        portable = folder / "export.json"
        data = json.loads(portable.read_text())
        assert data["matrix"]["sha256"] == sha256(payload).hexdigest()
        assert (folder / data["matrix"]["filename"]).read_bytes() == payload
        assert data["orientation"] == "debtor_to_creditor" and data["manifest"] == original_exposure["manifest"]
        result = command("legacy", "exposure", "import", portable, workspace=imported_db)
        assert command("legacy", "exposure", "import", exposure, workspace=imported_db) == {**result, "inserted": False}

    fixture = fixtures / "legacy-job" / "export.json"
    original_job = json.loads(fixture.read_text())
    job = inputs / "job-response.json"
    job.write_text(json.dumps(original_job["job"]))
    attachment = fixture.with_name("summary.json")
    job_folder = root / "prepared-job"
    job_args = ("legacy", "export", "job", job, "--instance", original_job["instance"])
    command(*job_args, "--attach", attachment, "--output", job_folder, workspace=unused_db)
    portable = job_folder / "export.json"
    assert (job_folder / attachment.name).read_bytes() == attachment.read_bytes()
    result = command("legacy", "job", "import", portable, workspace=imported_db)
    assert command("legacy", "job", "import", fixture, workspace=imported_db) == {**result, "inserted": False}
    refused_job = root / "refused-job-packet"
    command(*job_args, "--attach", portable, "--output", refused_job, workspace=unused_db,
            error="reserve export.json")
    assert not refused_job.exists()
    job.write_text(json.dumps({**original_job["job"], "status": "running"}))
    command(*job_args, "--output", refused_job, workspace=unused_db, error="after it finishes or fails")
    assert not refused_job.exists()
    assert not unused_db.exists()
    assert not list(root.glob(".beacon-export-*"))
    print("Legacy exports from original CSV, Parquet, exposure and job files passed exact round-trip and refusal checks.")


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


def compare_fire_sale_reference(reference, report):
    inputs = report["inputs"]
    network = inputs["network"]
    ids = [row["institution"] for row in network["endowments"]]
    positions = {name: i for i, name in enumerate(ids)}
    matrix = np.zeros((len(ids), len(ids)))
    assert len(network["layers"]) == 1
    for edge in network["layers"][0]["liabilities"]:
        matrix[positions[edge["debtor"]], positions[edge["creditor"]]] = edge["amount"]
    margins = [row["margin"] for row in inputs["books"]]
    scenario = reference.FireSaleScenario(
        institution_ids=ids,
        asset_ids=[row["id"] for row in inputs["assets"]],
        holdings=[[row["units"] for row in book["holdings"]] for book in inputs["books"]],
        prices=[row["initial_price"] for row in inputs["assets"]],
        capital=[row["initial_capital"] for row in inputs["books"]],
        endowments=[row["amount"] for row in network["endowments"]],
        liabilities=matrix,
        margins=[row["initial"] for row in margins],
        price_impacts=[row["price_impact"] for row in inputs["assets"]],
        price_shock=[row["price_shock"] for row in inputs["assets"]],
    )
    expected = reference.solve_fire_sale(scenario)
    assert expected.converged and report["coupled"]["outcome"]["status"] == "converged"
    observed = report["coupled"]["rounds"]
    np.testing.assert_allclose([row["prices"] for row in observed], [row.prices for row in expected.path])
    np.testing.assert_allclose([row["shortfall"] for row in observed], [row.shortfall for row in expected.path])
    np.testing.assert_allclose(
        [row["proceeds"] for row in observed], [row.sold_value for row in expected.path]
    )
    assert report["coupled"]["terminal"]["clearing"]["total_shortfall"] == expected.final_total_shortfall
    assert report["feedback"]["added_shortfall"] == expected.amplification.feedback_shortfall
    assert report["feedback"]["added_capital_loss"] == expected.amplification.feedback_mark_to_market_loss


def compare_funding_reference(reference, report):
    inputs = report["inputs"]["driver"]
    settings = report["settings"]
    by_institution = {position["institution"]: position for position in inputs["positions"]}
    assert report["clearing"]["total_shortfall"] == 50.0
    for holder in report["holders"]:
        position = by_institution[holder["institution"]]
        margin = position["margin"]
        parameters = reference.SpiralParameters(
            price=position["initial_price"],
            position=position["units"],
            capital=position["capital"],
            margin=margin["initial"],
            price_impact=position["price_impact"],
            margin_sensitivity=margin["sensitivity"],
            reference_volatility=margin["reference_volatility"],
            min_margin=margin["lower"],
            max_margin=margin["upper"],
        )
        shock = reference.shock_from_shortfall(
            holder["shortfall"], price=parameters.price, price_impact=parameters.price_impact
        )
        assert holder["initial_price_change"] == shock
        model = reference.LiquiditySpiralModel(
            parameters, tolerance=settings["tolerance"], max_iterations=settings["max_iterations"]
        )
        for key, feedback in (("fixed_margin", False), ("with_margin_feedback", True)):
            expected = model.cascade(shock, margin_feedback=feedback)
            observed = holder[key]
            assert expected.converged and not expected.fully_liquidated
            assert observed["outcome"] == "equilibrium"
            np.testing.assert_allclose(
                [observed["price"], observed["retained_units"], observed["capital"], observed["margin"]],
                [expected.final_price, expected.final_position, expected.final_capital, expected.margin_after],
                rtol=0, atol=2e-12,
            )
        split = model.amplitude_decomposition(shock)
        observed = holder["amplification"]
        np.testing.assert_allclose(
            [observed["total"], observed["loss_component"], observed["margin_component"]],
            [split["total_amplification"], split["loss_spiral"], split["margin_spiral"]],
            rtol=0, atol=5e-11,
        )


def compare_regulatory_reference(kernel, reference, report):
    inputs = report["inputs"]
    network = inputs["clearing"]
    ids = [row["institution"] for row in network["endowments"]]
    indices = {name: i for i, name in enumerate(ids)}
    matrix = np.zeros((len(ids), len(ids)))
    assert len(network["layers"]) == 1
    for debt in network["layers"][0]["liabilities"]:
        matrix[indices[debt["debtor"]], indices[debt["creditor"]]] = debt["amount"]
    clearing = kernel.sequential_clearing(matrix, [row["amount"] for row in network["endowments"]], node_ids=ids)

    def amounts(rows):
        return {row["category"]: row["amount"] for row in rows}

    institutions = []
    for row in inputs["institutions"]:
        liquidity, funding, leverage = row["liquidity"], row["funding"], row["leverage"]
        hqla = liquidity["hqla"]
        institutions.append(reference.InstitutionState(
            institution_id=row["id"], price_sensitive_assets=row["price_sensitive_assets"],
            liquidity=reference.LiquidityPosition(
                level1_assets=hqla["level1"], level2a_assets=hqla["level2a"], level2b_assets=hqla["level2b_other"],
                outflows_by_category=amounts(liquidity["outflows"]), inflows_by_category=amounts(liquidity["inflows"]),
            ),
            funding=reference.StableFundingPosition(
                asf_by_category=amounts(funding["available"]), rsf_by_category=amounts(funding["required"]),
            ),
            leverage=reference.LeveragePosition(
                tier1_capital=leverage["tier1_capital"], on_balance_sheet_assets=leverage["on_balance_sheet_assets"],
                derivative_exposure=leverage["derivative_exposure"],
                off_balance_sheet_items=amounts(leverage["off_balance_sheet"]),
            ),
        ))
    expected = reference.translate_systemic_stress(institutions, clearing=clearing, price_decline=inputs["price_decline"])
    for row in report["results"]:
        expected_row = expected.row_for(row["institution"])
        assert row["creditor_loss"] == expected_row.clearing_loss
        assert row["price_loss"] == expected_row.price_loss
        for metric in ("lcr", "nsfr", "leverage"):
            for phase in ("before", "after"):
                assert math.isclose(row[phase][metric]["value"], getattr(expected_row, f"{metric}_{phase}"), abs_tol=1e-12)


def compare_estimation_reference(reference, report, *, unique_solution=False):
    inputs = report["inputs"]
    institutions = inputs["institutions"]
    assets = {row["id"]: row["interbank_assets"] for row in institutions}
    obligations = {row["id"]: row["interbank_obligations"] for row in institutions}
    index = {row["id"]: i for i, row in enumerate(institutions)}
    methods = {"maximum_entropy": reference.estimate_bilateral_matrix}
    if unique_solution:
        methods["sparse"] = reference.estimate_minimum_density
    for name, estimate in methods.items():
        expected = estimate(assets, obligations)
        assert expected.marginal_residual <= 1e-8
        observed = np.zeros_like(expected.liabilities)
        for link in report[name]["liabilities"]:
            observed[index[link["debtor"]], index[link["creditor"]]] = link["amount"]
        np.testing.assert_allclose(observed, expected.liabilities, rtol=0, atol=2e-8)
        if unique_solution:
            original = reference.propagate_estimation_uncertainty(
                expected, endowment_ratio=1.0, shocks={"C": 1.0}, n_draws=8,
                rng=np.random.default_rng(3),
            )
            assert original.point["defaulted"] == ["C"]
            observed_clear = report[name]["clearing"]
            assert abs(observed_clear["total_shortfall"] - original.point["total_shortfall"]) <= 1e-8
            assert [row["institution"] for row in observed_clear["institutions"] if row["default_cause"]] == ["C"]


def main(app_path, kernel_path, fire_sale_path, spiral_path, regulatory_path, exceptions_path, estimation_path, parquet_manifest):
    binary = app_path.resolve() / "Contents/MacOS/beacon"
    cli_version = subprocess.run([str(binary), "--version"], check=True, capture_output=True,
                                 text=True, timeout=10).stdout.strip()
    version_match = re.fullmatch(r"beacon (\d+\.\d+\.\d+)(?:[-+][A-Za-z0-9.+-]+)?", cli_version)
    assert version_match, cli_version
    version = cli_version.removeprefix("beacon ")
    with (app_path / "Contents/Info.plist").open("rb") as info_file:
        info = plistlib.load(info_file)
    assert info["CFBundleShortVersionString"] == version_match.group(1)
    assert int(info["CFBundleVersion"]) > 0
    changelog = Path(__file__).resolve().parents[1] / "CHANGELOG.md"
    assert any(line.startswith(f"## [{version}]") for line in changelog.read_text().splitlines())
    fixture = Path(__file__).resolve().parents[1] / "fixtures/three-bank"
    for name in ("backend", "backend.modules", "backend.modules.risk"):
        package = ModuleType(name)
        package.__path__ = []
        sys.modules[name] = package
    reference_module(exceptions_path, "backend.exceptions")
    kernel = reference_module(kernel_path, "backend.modules.risk.clearing")
    spiral = reference_module(spiral_path, "backend.modules.risk.liquidity_spiral")
    reference = reference_module(fire_sale_path, "backend.modules.risk.fire_sale")
    regulatory = reference_module(regulatory_path, "backend.modules.risk.regulatory")
    estimation = reference_module(estimation_path, "backend.modules.risk.network_estimation")

    with TemporaryDirectory(prefix="beacon-bundle-") as temporary:
        root = Path(temporary)
        db = root / "new" / "beacon.redb"

        def command(*args, error=None, workspace=db):
            result = subprocess.run(
                [str(binary), "--db", str(workspace), *map(str, args)],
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

        starter = root / "starter"
        result = command("starter-files", "--output", starter)
        for name in result["files"]:
            assert (starter / name).read_bytes() == (fixture / name).read_bytes()
        command("starter-files", "--output", starter, error="Publish starter files folder")

        incomplete = root / "incomplete"
        incomplete.mkdir()
        (incomplete / "manifest.json").write_bytes((starter / "manifest.json").read_bytes())
        command("import", incomplete / "manifest.json", error="Put observations.csv next to manifest.json")
        (incomplete / "observations.csv").write_bytes((starter / "observations.csv").read_bytes())
        command("import", incomplete / "manifest.json", error="Put exposures.csv next to manifest.json")
        assert command("list") == []

        model_cards = command("models")
        assert {card["id"] for card in model_cards} >= {
            "price-impact", "temporal-attention", "lstm-forecast", "multi-source-forecast"
        }
        price_fit = command("models", "price-impact")
        assert price_fit["availability"] == "fit_locally" and price_fit["compute"].startswith("CPU")
        command("models", "missing-model", error="Unknown model ID")

        selected_history = root / "example's sale history.json"
        model_args = ["--db", str(db), "mcp", "--sale-history", str(selected_history)]
        for client, prefix in {
            "codex": ["codex", "mcp", "add", "beacon", "--"],
            "claude-code": ["claude", "mcp", "add", "--transport", "stdio", "--scope", "local", "beacon", "--"],
        }.items():
            setup = command("assistant", "setup", client, "--sale-history", selected_history)
            assert setup["format"] == "shell"
            assert shlex.split(setup["text"]) == prefix + [str(binary)] + model_args
        agy = command("assistant", "setup", "antigravity", "--sale-history", selected_history)
        assert json.loads(agy["text"])["mcpServers"]["beacon"] == {
            "command": str(binary), "args": model_args
        }
        opencode = command("assistant", "setup", "opencode", "--sale-history", selected_history)
        assert json.loads(opencode["text"])["mcp"]["servers"]["beacon"] == {
            "type": "local", "command": [str(binary)] + model_args
        }

        imported = command("import", starter / "manifest.json")
        assert imported["inserted_observations"] == 3
        assert imported["inserted_network_editions"] == 2
        dataset = imported["dataset_id"]
        assert command("list") == [[dataset, "Three-bank clearing example"]]
        hidden = command("as-of", dataset, "--cutoff", "2025-01-09")
        assert hidden["inputs"]["observations"] == [] and hidden["inputs"]["network"] is None
        command("run", dataset, "--cutoff", "2025-01-09", error="No certified network edition")

        monitored = command("monitor", "status")
        news = command("news", "status", "--cutoff", "2025-01-06")
        assert news["source"] == "Federal Reserve Board"
        assert news["releases"] == [] and news["latest_refresh_at"] is None
        assert [feed["contract"]["id"] for feed in monitored] == [
            "fred-rrp", "ecb-estr", "bis-credit-ratio", "bis-credit-gap",
            "nyfed-sofr", "nyfed-sofr-99", "nyfed-effr", "nyfed-obfr",
            "boe-bank-rate", "boe-sonia", "bls-cpi",
            "fdic-chase-deposits", "world-bank-us-bank-credit",
            "cftc-treasury-net-short", "imf-us-household-debt",
            "nyfed-overnight-rrp",
            "ecb-bank-lcr", "ecb-bank-cet1", "ecb-bank-npl",
            "ofr-repo-overnight-open", "ofr-repo-over-30d",
            "ofr-repo-overnight-open-final", "ofr-repo-over-30d-final",
        ]
        assert all(feed["freshness"] == "unavailable" for feed in monitored)
        reverse_repo = command("monitor", "status", "--feed", "nyfed-overnight-rrp")[0]
        assert reverse_repo["contract"]["unit"] == "usd_billions"
        assert reverse_repo["contract"]["provider"] == "NYFed"
        command("monitor", "refresh", "--feed", "fred-rrp", error="available as saved history")
        command("monitor", "threshold", "ecb-estr", "--above", "3")
        cached = command("monitor", "status", "--feed", "ecb-estr")[0]
        assert cached["threshold"] == {"direction": "at_or_above", "amount": 3}
        assert cached["threshold_met"] is None
        command("monitor", "threshold", "ecb-estr", "--clear")

        source_id = "treasury-bills-average-rate"
        source_settings = root / "treasury-source.json"
        source_settings.write_text(json.dumps(command("source", "treasury-template")))
        response = root / "source-response.json"
        rows = [
            {"record_date": "2024-01-31", "security_desc": "Treasury Bills", "avg_interest_rate_amt": "5.411"},
            {"record_date": "2024-02-29", "security_desc": "Treasury Bills", "avg_interest_rate_amt": None},
            {"record_date": "2024-01-31", "security_desc": "Treasury Notes", "avg_interest_rate_amt": "2.880"},
        ]
        response.write_text(json.dumps({"data": rows}))
        preview = command("source", "preview", source_settings, "--file", response)
        assert (preview["checked_rows"], preview["selected_rows"], preview["missing_values"]) == (3, 2, 1)
        assert command("source", "list") == []
        added = command("source", "add", source_settings, "--file", response)
        seen = added["view"]["cutoff"]
        history = command("source", "show", source_id, "--cutoff", seen)
        assert added["inserted"] == 2 and history == added["view"]
        assert command("source", "add", source_settings, "--file", response)["inserted"] == 0
        assert command("source", "show", source_id, "--cutoff", "2024-03-01")["observations"] == []
        rows[1]["avg_interest_rate_amt"] = "5.402"
        response.write_text(json.dumps({"data": rows}))
        revised = command("source", "add", source_settings, "--file", response)
        assert revised["inserted"] == 1
        assert revised["view"]["observations"][-1]["observation"]["revision"] == 2
        assert command("source", "show", source_id, "--cutoff", seen)["input_digest"] == history["input_digest"]
        companion = root / "forecast-companion.json"
        config = json.loads(source_settings.read_text())
        config.update(id="companion-monthly-rate", series_key="QA/companion")
        companion.write_text(json.dumps(config))
        command("source", "add", companion, "--file", response)
        study = command("monthly-forecast", "saved", "--target", source_id, "--signals",
                        config["id"], "--months", "2004-01", "2014-01", "2018-09", "2019-01", "2026-07")
        assert study["metrics"] == [] and len(study["excluded"]) == 148
        assert all(source["complete_months"] == 0 for source in study["sources"])
        rows.append(rows[0])
        response.write_text(json.dumps({"data": rows}))
        command("source", "add", source_settings, "--file", response, error="More than one selected row")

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
        fire_sale = command("scenario", "fire-sale")
        compare_fire_sale_reference(reference, fire_sale)
        fire_sale_file = root / "fire-sale.json"
        fire_sale_file.write_text(json.dumps(fire_sale))
        assert fire_sale == command("scenario", "replay-fire-sale", fire_sale_file)
        assert command("scenario", "fire-sale", "--max-rounds", "1")["coupled"]["outcome"]["status"] == "round_limit"
        funding = command("scenario", "funding-spiral")
        compare_funding_reference(spiral, funding)
        funding_file = root / "funding.json"
        funding_file.write_text(json.dumps(funding))
        assert funding == command("scenario", "replay-funding-spiral", funding_file)
        capped_funding = command("scenario", "funding-spiral", "--max-iterations", "1")
        assert capped_funding["holders"][0]["with_margin_feedback"]["outcome"] == "iteration_limit"
        balance_sheet = command("scenario", "balance-sheet")
        a = balance_sheet["results"][0]
        assert a["total_applied_loss"] == 110.0 and a["after"]["lcr"]["value"] == 0.4
        balance_sheet_file = root / "balance-sheet.json"
        balance_sheet_file.write_text(json.dumps(balance_sheet))
        assert balance_sheet == command("scenario", "replay-balance-sheet", balance_sheet_file)
        legacy_inputs = balance_sheet["inputs"]
        legacy_inputs["rule_edition"] = "beacon624"
        for institution in legacy_inputs["institutions"]:
            for entry in institution["funding"]["required"]:
                if entry["category"] == "other_unencumbered_performing_nonfinancial_loans_at_least_1y":
                    entry["category"] = "loans_corporate_over_1y"
        legacy_file = root / "historical-balance-sheet.json"
        legacy_file.write_text(json.dumps(legacy_inputs))
        compare_regulatory_reference(kernel, regulatory, command("scenario", "balance-sheet", "--input", legacy_file))
        estimated = command("scenario", "estimate-network")
        compare_estimation_reference(estimation, estimated)
        assert estimated["network_kind"] == "estimated" and len(estimated["structural_bands"]) == 3
        estimate_file = root / "estimated-network.json"
        estimate_file.write_text(json.dumps(estimated))
        assert estimated == command("scenario", "replay-estimate-network", estimate_file)
        unique_inputs = estimated["inputs"]
        unique_inputs["endowment_basis"]["ratio"] = 1.0
        unique_inputs["institutions"] = [
            {"id": name, "interbank_assets": asset, "interbank_obligations": liability, "endowment_loss_fraction": loss}
            for name, asset, liability, loss in zip("ABC", [60.0, 30.0, 10.0], [40.0, 35.0, 25.0], [0.0, 0.0, 1.0])
        ]
        unique_file = root / "unique-estimate.json"
        unique_file.write_text(json.dumps(unique_inputs))
        compare_estimation_reference(
            estimation, command("scenario", "estimate-network", "--input", unique_file, "--draws", "8"),
            unique_solution=True,
        )
        print("Maximum entropy, the constrained sparse case, and clearing matched the pinned network reference.")
        price_fit = command("scenario", "fit-price-impact")
        assert price_fit["fit_events"] == 4 and price_fit["check_events"] == 2
        assert price_fit["records_after_fit_receipt"] == 1
        assert math.isclose(price_fit["robust_fit"]["price_impact"], 4 / 7, abs_tol=1e-12)
        assert price_fit["robust_fit"]["check_mean_absolute_error"] < price_fit["least_squares"]["check_mean_absolute_error"]
        assert price_fit["robust_fit"]["check_mean_absolute_error"] < price_fit["no_impact"]["check_mean_absolute_error"]
        fit_file = root / "price-fit.json"
        fit_file.write_text(json.dumps(price_fit))
        assert command("scenario", "replay-price-fit", fit_file) == price_fit
        fitted_scenario = command("scenario", "fire-sale", "--price-fit", fit_file)
        fitted_asset = fitted_scenario["inputs"]["assets"][0]
        assert fitted_asset["calibration"] == price_fit
        assert fitted_asset["price_impact"] == price_fit["robust_fit"]["price_impact"]
        fitted_scenario_file = root / "fitted-fire-sale.json"
        fitted_scenario_file.write_text(json.dumps(fitted_scenario))
        assert command("scenario", "replay-fire-sale", fitted_scenario_file) == fitted_scenario
        price_fit["robust_fit"]["price_impact"] += 0.1
        fit_file.write_text(json.dumps(price_fit))
        command("scenario", "fire-sale", "--price-fit", fit_file, error="differs from its replay")
        print("The price-impact fit withheld a late revision, beat the declared baselines on the synthetic holdout, and traveled with the replayable scenario.")
        legacy_manifest = fixture.parent / "legacy-snapshot" / "export.json"
        declared = json.loads(legacy_manifest.read_text())
        snapshot = declared["snapshot"]
        fingerprint = {key: snapshot[key] for key in ("job_id", "rows", "columns", "datasets")}
        snapshot_id = "sha256:" + sha256(json.dumps(fingerprint, sort_keys=True, separators=(",", ":")).encode()).hexdigest()
        assert snapshot_id == snapshot["snapshot_id"]
        imported_snapshot = command("legacy", "import", legacy_manifest)
        assert imported_snapshot["inserted"] and imported_snapshot["snapshot"]["snapshot_id"] == snapshot_id
        repeat = command("legacy", "import", legacy_manifest)
        assert not repeat["inserted"] and repeat["snapshot"] == imported_snapshot["snapshot"]
        assert not command("legacy", "as-of", snapshot_id, "--cutoff", "2025-01-04T11:59:59Z")["available"]
        legacy_view = command("legacy", "as-of", snapshot_id, "--cutoff", "2025-01-04T12:00:00Z")
        legacy_rows = legacy_view["tables"][0]["rows"]
        assert len(legacy_rows) == 3 and legacy_rows[1]["entities"] == ["B"] and legacy_rows[1]["value"] is None
        parquet_db = root / "parquet.redb"
        parquet_import = command("legacy", "import", parquet_manifest, workspace=parquet_db)
        assert parquet_import["snapshot"]["snapshot_id"] == snapshot_id
        parquet = command("legacy", "as-of", snapshot_id, "--cutoff", "2025-01-04T12:00:00Z", workspace=parquet_db)
        parquet_rows = parquet["tables"][0]["rows"]
        assert len(parquet_rows) == 3 and parquet_rows[1]["entities"] == ["B"] and parquet_rows[1]["value"] is None
        assert parquet_rows[1]["period"] == "2025-01-02T00:00:00.000000031Z"
        exposure = fixture.parent / "legacy-exposure" / "export.json"
        restatement = Path(parquet_manifest).parent / "exposure" / "export.json"
        first = command("legacy", "exposure", "import", exposure)
        later = command("legacy", "exposure", "import", restatement)
        assert first["inserted"] and later["inserted"]
        source = first["source_institution"]
        repeat = command("legacy", "exposure", "import", exposure)
        assert repeat == {**first, "inserted": False}
        assert command("legacy", "exposure", "list") == [source]
        assert not command(
            "legacy", "exposure", "as-of", source, "--cutoff", "2025-01-02T11:59:59Z"
        )["available"]
        first_cutoff = "2025-01-06T12:00:00.000000030Z"
        later_cutoff = "2025-01-06T12:00:00.000000031Z"
        first_matrix = command("legacy", "exposure", "as-of", source, "--cutoff", first_cutoff)["matrix"]
        later_view = command("legacy", "exposure", "as-of", source, "--cutoff", later_cutoff)
        later_matrix = later_view["matrix"]
        assert first_matrix["liabilities"][0] == {"debtor": "A", "creditor": "B", "amount": 15.0}
        assert later_matrix["liabilities"][0] == {"debtor": "A", "creditor": "B", "amount": 21.0}
        assert later_matrix["manifest"]["as_of"] == first_matrix["manifest"]["as_of"] == "2025-01-02T00:00:00Z"
        assert later_matrix["manifest"]["duplicate_edges_aggregated"] == 1
        assert later_matrix["matrix_sha256"] != later_matrix["manifest"]["content_hash"].removeprefix("sha256:")
        conflict = root / "conflict"
        conflict.mkdir()
        modified = json.loads(exposure.read_text())
        modified["unit"] = "EUR"
        (conflict / "export.json").write_text(json.dumps(modified))
        (conflict / "matrix.csv").write_bytes(exposure.with_name("matrix.csv").read_bytes())
        command("legacy", "exposure", "import", conflict / "export.json", error="different exposure evidence")
        job_manifest = fixture.parent / "legacy-job" / "export.json"
        imported_job = command("legacy", "job", "import", job_manifest)
        assert imported_job["inserted"]
        assert command("legacy", "job", "import", job_manifest) == {**imported_job, "inserted": False}
        job_id = imported_job["archive"]["archive_id"]
        assert command("legacy", "job", "list") == [imported_job["archive"]]
        job_view = command("legacy", "job", "show", job_id)
        assert job_view["job"]["status"] == "completed" and job_view["job"]["progress"] == 100
        assert job_view["job"]["result"]["quality_score"] == 0.92
        artifact = job_manifest.with_name("summary.json").read_bytes()
        assert job_view["artifacts"][0]["sha256"] == sha256(artifact).hexdigest()
        bad_job = root / "bad-job"
        bad_job.mkdir()
        bad_manifest = bad_job / "export.json"
        bad_manifest.write_bytes(job_manifest.read_bytes())
        bad_artifact = bad_job / "summary.json"
        bad_artifact.symlink_to(job_manifest.with_name("summary.json"))
        command("legacy", "job", "import", bad_manifest, error="regular export file")
        bad_artifact.unlink()
        bad_artifact.write_bytes(b" " * len(artifact))
        command("legacy", "job", "import", bad_manifest, error="does not match its declared size or SHA-256")
        queued = command("job", "submit", "--example", "--cutoff", "2025-01-06", "--request-key", "example-before")
        assert queued["state"]["status"] == "queued"
        assert queued == command("job", "submit", "--example", "--cutoff", "2025-01-06", "--request-key", "example-before")
        command("job", "submit", "--example", "--cutoff", "2025-01-09", "--request-key", "example-before",
                error="different job inputs")
        cancel_pending = command("job", "submit", "--example", "--cutoff", "2025-01-09")
        assert command("job", "cancel", cancel_pending["id"])["state"]["status"] == "canceled"
        settled = command("job", "work")
        assert [entry["state"]["status"] for entry in settled] == ["canceled", "completed"]
        queued_result_dir = root / "queued-result"
        assert command("job", "result", queued["id"], "--output", queued_result_dir) == early
        assert command("replay", queued_result_dir / "result.json") == early
        report_dir = root / "printable-clearing"
        report = command("report", queued_result_dir / "result.json", "--output", report_dir)
        assert report["scenario_digest"] == early["scenario_digest"]
        assert {path.name for path in report_dir.iterdir()} == {
            "summary.pdf", "clearing.xlsx", "result.json", "result.csv",
        }
        assert command("replay", report_dir / "result.json") == early
        pdf = (report_dir / "summary.pdf").read_bytes()
        assert pdf.startswith(b"%PDF-") and b"(USD 14.000)" in pdf
        assert early["scenario_digest"].encode() in pdf
        with ZipFile(report_dir / "clearing.xlsx") as workbook:
            x = {"x": "http://schemas.openxmlformats.org/spreadsheetml/2006/main"}
            contents = ElementTree.fromstring(workbook.read("xl/workbook.xml"))
            assert [sheet.get("name") for sheet in contents.findall("x:sheets/x:sheet", x)] == [
                "Overview", "Institutions", "Obligations",
            ]
            overview = ElementTree.fromstring(workbook.read("xl/worksheets/sheet1.xml"))
            assert float(overview.find(".//x:c[@r='B3']/x:v", x).text) == 14.0
            links = ElementTree.fromstring(workbook.read("xl/worksheets/sheet3.xml"))
            assert len(links.findall("x:sheetData/x:row", x)) == 1 + len(
                early["inputs"]["network"]["data"]["liabilities"]
            )
        command("report", queued_result_dir / "result.json", "--output", report_dir, error="Publish result folder")
        command("monitor", "threshold", "ecb-estr", "--above", "3")
        backup_file = root / "workspace.beacon-backup"
        restored_db = root / "restored.redb"
        created = command("backup", "create", backup_file)
        assert created["datasets"] == 1 and created["monitoring_histories"] == 1
        assert created["legacy_snapshots"] == 1
        assert created["legacy_exposures"] == 2
        assert created["legacy_jobs"] == 1
        assert created["clearing_jobs"] == 2
        assert created == command("backup", "verify", backup_file)
        assert created == command("backup", "restore", backup_file, restored_db)
        assert command("list", workspace=restored_db) == command("list")
        assert command("as-of", "three-bank-example", "--cutoff", "2099-12-31", workspace=restored_db) == command(
            "as-of", "three-bank-example", "--cutoff", "2099-12-31"
        )
        assert command("monitor", "status", "--feed", "ecb-estr", "--cutoff", "2099-12-31", workspace=restored_db) == command(
            "monitor", "status", "--feed", "ecb-estr", "--cutoff", "2099-12-31"
        )
        assert command("legacy", "as-of", snapshot_id, "--cutoff", "2025-01-04T12:00:00Z", workspace=restored_db) == legacy_view
        assert command(
            "legacy", "exposure", "as-of", source, "--cutoff", later_cutoff, workspace=restored_db
        ) == later_view
        assert command("legacy", "job", "show", job_id, workspace=restored_db) == job_view
        extracted = root / "restored-summary.json"
        assert command("legacy", "job", "extract", job_id, "summary.json", extracted, workspace=restored_db)["saved"]
        assert artifact == extracted.read_bytes()
        command("legacy", "job", "extract", job_id, "summary.json", extracted, workspace=restored_db, error="Save a new file")
        assert command("job", "list", workspace=restored_db) == settled
        assert command("job", "result", queued["id"], workspace=restored_db) == early
        verify_legacy_exports(command, root, fixture.parent, parquet_manifest)
        verify_public_study(command, kernel, root)
        verify_filings(command, root)
        verify_fed_borrowing(command, root)
        verify_local_tools(binary, root, version)
        verify_local_tools(binary, root, version, modern=True)
        monitoring_scope = root / "mcp-monitoring.redb"
        command("monitor", "status", workspace=monitoring_scope)
        verify_local_tools(binary, root, version, monitoring_db=monitoring_scope)
        verify_local_tools(binary, root, version, monitoring_db=monitoring_scope, manage=True)
        saved = command("monitor", "status", "--feed", "ecb-estr", workspace=monitoring_scope)[0]
        assert saved["schedule"]["every_hours"] == 6 and saved["threshold"]["amount"] == 8.5
        verify_assistant_provider(binary, root)
        command("backup", "restore", backup_file, restored_db, error="Choose a new file")
        print("A fresh restored database preserved the certified cutoff and monitoring threshold.")
        print("The legacy snapshot kept its original fingerprint, panel grain, missing value and capture cutoff through backup.")
        print("The fresh app imported Snappy Parquet with the same snapshot ID and a nanosecond timestamp.")
        print("Archived exposure receipts gated the CSV and Snappy Parquet editions at the exact cutoff, including after restore.")
        print("The legacy job kept its original status, settings and exact result-file bytes through backup and restore.")
        print("Durable clearing kept idempotency, cancellation, exact replay and its result across restore.")
        print("The printable report and workbook preserved the clearing totals, directed obligations, and replay evidence.")
        print("Balance sheet ratios and creditor losses matched BEACON 6.2.4 under its historical factor edition.")
        print("The funding shock, positions, margin and amplification matched the pinned spiral.")
        print("Coupled fire sale matched the pinned round path and zero-impact comparison.")
        print("Layered clearing matched BEACON 6.2.4 payments and default causes and replayed exactly.")
        print("Fresh bundle passed import, restart, vintage, idempotence, export, replay and 6.2.4 parity.")
        print("Synthetic vintages: shortfalls of USD 14 and USD 4, with zero residual.")

if __name__ == "__main__":
    main(*(Path(arg) for arg in sys.argv[1:]))
