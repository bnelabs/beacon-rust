"""Run a packaged BEACON companion with a local stand-in for the Codex CLI."""

import http.client
import json
import os
from pathlib import Path
import select
import subprocess
import sys
import tempfile
import tomllib
from urllib.parse import urlsplit


ORIGIN = "https://bnelabs.github.io"


def mock_codex(args):
    assert args[:5] == ["--ask-for-approval", "never", "exec", "--ignore-user-config", "--ephemeral"]
    assert args[-1] == "-" and "OPENAI_API_KEY" not in os.environ
    for name in ["shell_tool", "plugins", "hooks", "multi_agent_v2", "view_image"]:
        assert args[args.index(name) - 1] == "--disable"
    assert args[args.index("--sandbox") + 1] == "read-only"
    assert "forced_login_method=\"chatgpt\"" in args
    assert not any(Path.cwd().iterdir())
    settings = tomllib.loads(args[-2])["mcp_servers"]["beacon"]
    assert "run_clearing" in settings["enabled_tools"] and settings["required"]
    assert all(not tool.startswith("monitor_") for tool in settings["enabled_tools"])
    assert sys.stdin.read().endswith("Run the March 2023 study with outside cash in France set to zero.")
    with subprocess.Popen(
        [settings["command"], *settings["args"]],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
    ) as beacon:
        def send(method, params, request_id=None):
            request = {"jsonrpc": "2.0", "method": method, "params": params}
            if request_id is not None:
                request["id"] = request_id
            beacon.stdin.write(json.dumps(request) + "\n")
            beacon.stdin.flush()
            if request_id is None:
                return None
            ready, _, _ = select.select([beacon.stdout], [], [], 10)
            assert ready, method
            response = json.loads(beacon.stdout.readline())
            assert response.get("id") == request_id and "error" not in response, response
            return response["result"]

        initialized = send("initialize", {
            "protocolVersion": "2025-11-25", "capabilities": {},
            "clientInfo": {"name": "hosted-cli-fixture", "version": "1"},
        }, 1)
        assert initialized["serverInfo"]["name"] == "beacon-rust"
        send("notifications/initialized", {})
        clearing = send("tools/call", {
            "name": "run_clearing",
            "arguments": {"public_study": True, "endowment": "FR=0"},
        }, 2)
        result = clearing["structuredContent"]
        assert result["institutions_in_default"] == 8, result
        beacon.stdin.close()
        assert beacon.wait(timeout=5) == 0

    for item in [
        {"type": "command_execution", "command": "omit unrelated events"},
        {"type": "mcp_tool_call", "server": "other", "tool": "run_clearing", "status": "completed"},
        {
            "type": "mcp_tool_call", "server": "beacon", "tool": "run_clearing",
            "status": "completed", "result": {"structured_content": result},
        },
        {"type": "agent_message", "text": "Eight banking systems fall short in this scenario."},
    ]:
        print(json.dumps({"type": "item.completed", "item": item}))


def verify(binary):
    with tempfile.TemporaryDirectory(prefix="beacon-companion-test-") as directory:
        fixture = Path(directory) / "Codex test fixture"
        fixture.write_text(f"#!{sys.executable}\n" + Path(__file__).read_text())
        fixture.chmod(0o700)
        env = {**os.environ, "OPENAI_API_KEY": "synthetic-test-key"}
        with subprocess.Popen(
            [str(binary), "browser-companion", "--codex", str(fixture)],
            stdout=subprocess.PIPE, text=True, env=env,
        ) as server:
            try:
                ready, _, _ = select.select([server.stdout], [], [], 5)
                assert ready, "The companion did not start"
                assert server.stdout.readline().strip() == "BEACON browser companion"
                assert server.stdout.readline().startswith(f"Browser   {ORIGIN}")
                address = urlsplit(server.stdout.readline().removeprefix("Address   ").strip())
                code = server.stdout.readline().removeprefix("Code      ").strip()
                assert address.hostname == "127.0.0.1" and len(code) == 64

                def request(method, path, extra=None, data=None):
                    connection = http.client.HTTPConnection(address.hostname, address.port, timeout=30)
                    try:
                        headers = {"Origin": ORIGIN, "Authorization": f"Bearer {code}", **(extra or {})}
                        body = None if data is None else json.dumps(data).encode()
                        if body is not None:
                            headers["Content-Type"] = "application/json"
                        connection.request(method, path, body, headers)
                        response = connection.getresponse()
                        payload = response.read()
                        return response.status, response.getheaders(), json.loads(payload) if payload else None
                    finally:
                        connection.close()

                status, headers, _ = request("OPTIONS", "/run", {
                    "Access-Control-Request-Method": "POST",
                    "Access-Control-Request-Headers": "authorization,content-type",
                    "Access-Control-Request-Private-Network": "true",
                })
                assert status == 204 and ("Access-Control-Allow-Origin", ORIGIN) in headers
                assert ("Access-Control-Allow-Private-Network", "true") in headers
                status, headers, _ = request("GET", "/status", {"Origin": "https://example.org"})
                assert status == 403 and ("Access-Control-Allow-Origin", ORIGIN) not in headers
                assert request("GET", "/status", {"Host": "example.org"})[0] == 403
                assert request("GET", "/status", {"Authorization": "Bearer " + "0" * 64})[0] == 401
                status, _, scope = request("GET", "/status")
                assert status == 200 and scope["assistant"] == "Codex"
                assert scope["version"] == 1 and not scope["workspace"] and not scope["fitting_files"]
                assert "run_clearing" in scope["tools"]
                assert request("POST", "/run", data={"task": "hello", "path": "/any"})[0] == 400
                assert request("POST", "/run", data={"task": "x" * 4097})[0] == 400
                status, _, result = request("POST", "/run", data={
                    "task": "Run the March 2023 study with outside cash in France set to zero."
                })
                assert status == 200, result
                assert result["answer"].startswith("Eight banking systems")
                assert len(result["calls"]) == 1 and result["calls"][0]["completed"]
                assert result["calls"][0]["result"]["institutions_in_default"] == 8
                assert result["calls"][0]["result"]["scenario_digest"] == (
                    "97337a20f01d64509d87964e8c99375b6e113a0382eb3044fb579d5f6099ae0b"
                ), result
            finally:
                server.terminate()
                server.wait(timeout=5)

    print("The fresh bundle's localhost companion rejected untrusted requests and returned the exact BIS clearing result through MCP.")


if __name__ == "__main__":
    if sys.argv[1] == "--ask-for-approval":
        mock_codex(sys.argv[1:])
    else:
        verify(Path(sys.argv[1]).resolve())
