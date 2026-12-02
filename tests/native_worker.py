"""Qualify the exact embedded runtime executable against native SolidCraft geometry."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile

from solidcraft_host import executable


def worker(remote, cli, source, workspace):
    request = json.dumps({"cli": str(cli), "source": source, "workspace": str(workspace)})
    run = subprocess.run([str(remote), "--native-worker"], input=request, capture_output=True,
                         encoding="utf-8", timeout=140, check=True)
    try:
        return json.loads(run.stdout)
    except ValueError as exc:
        raise AssertionError(f"Worker did not return JSON: {run.stdout!r}; {run.stderr!r}") from exc


def measure(cli, design):
    messages = [
        {"jsonrpc":"2.0","id":1,"method":"initialize","params":{
            "protocolVersion":"2025-06-18","capabilities":{},
            "clientInfo":{"name":"native-worker-ci","version":"1"}}},
        {"jsonrpc":"2.0","method":"notifications/initialized"},
        {"jsonrpc":"2.0","id":2,"method":"tools/call","params":{
            "name":"execute","arguments":{"command":"inspect.measure","params":{}}}},
    ]
    args = [str(cli), "mcp", "--headless", "--structured", "--in", str(design),
            "--allow-path", str(design.parent)]
    run = subprocess.run(args, input="".join(json.dumps(m)+"\n" for m in messages),
                         capture_output=True, encoding="utf-8", timeout=60, check=True)
    replies = [json.loads(line) for line in run.stdout.splitlines() if line.strip()]
    matching = [r for r in replies if r.get("id") == 2]
    assert len(matching) == 1, (replies, run.stderr)
    reply = matching[0]["result"]
    assert not reply.get("isError"), reply
    if "structuredContent" in reply:
        return reply["structuredContent"]["result"]
    return json.loads(reply["content"][0]["text"])


def main():
    remote = Path(sys.argv[1]).resolve()
    cli = executable(Path(sys.argv[2]), "solidcraft-cli")
    cases = {
        "box": ("from forge import Box\nprint(\"hello from model\")\nmodel = Box(20,10,5)\n", 1000),
        "parametric_box": (
            "from forge import Box, Parameter, half, midpoint, num\n"
            "width_mm = 60\nwall_mm = 3\ninner_mm = width_mm - 2 * wall_mm\n"
            "height_mm = Parameter('height_mm',10)\nscale_ratio = 2\n"
            "unused_mm = 99\n_count = num(scale_ratio)\n"
            "Box(inner_mm, midpoint(width_mm, inner_mm), half(height_mm)*scale_ratio)\n", 30780),
    }
    evidence = {}
    with tempfile.TemporaryDirectory(prefix="native-worker-ci-") as directory:
        root = Path(directory)
        for name, (source, volume) in cases.items():
            workspace = root / name
            workspace.mkdir()
            reply = worker(remote, cli, source, workspace)
            assert reply["ok"] is True, reply
            if name == "box":
                assert "hello from model" in reply["result"]["log"]["text"], reply
            assert abs(reply["result"]["volumes_mm3"][0] - volume) < .001, reply
            design = workspace / "model.sc"
            assert design.is_file()
            native = measure(cli, design)
            assert native["body_count"] == 1, native
            assert abs(native["bodies"][0]["volume_mm3"] - volume) < .001, native
            evidence[name] = {"worker":reply,"independent_measure":native}
        for name, source in {
            "invalid_dimension":"from forge import Box\nmodel = Box(0,10,5)\n",
            "syntax_error":"from forge import Box\nmodel = Box(\n",
        }.items():
            workspace = root / name
            workspace.mkdir()
            reply = worker(remote, cli, source, workspace)
            assert reply["ok"] is False, reply
            assert not (workspace / "model.sc").exists(), reply
            evidence[name] = reply
    Path("native-headless-evidence.json").write_text(json.dumps(evidence, indent=2), encoding="utf-8")
    print("Embedded runtime + independent native geometry cases passed:", sorted(evidence))


if __name__ == "__main__":
    main()
