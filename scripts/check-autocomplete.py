#!/usr/bin/env python3
"""Verifies rust-analyzer LSP autocomplete inside `ui!` (Milestone 3).

Starts `rust-analyzer` on the workspace, opens a scratch test file via LSP
`didOpen`/`didChange`, requests completions at marked cursor positions, and
asserts every expected suggestion appears.
"""

import json
import os
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PROBE_FILE = ROOT / "crates" / "reactive_quest_core" / "tests" / "syntax.rs"


def find_rust_analyzer() -> str:
    if env_ra := os.environ.get("RUST_ANALYZER"):
        return env_ra
    # Prefer a working `rust-analyzer` on PATH, then fall back to VS Code's bundled server.
    try:
        res = subprocess.run(
            ["rust-analyzer", "--version"], capture_output=True, text=True, timeout=5
        )
        if res.returncode == 0:
            return "rust-analyzer"
    except Exception:
        pass
    vscode_exts = Path.home() / ".vscode" / "extensions"
    candidates = sorted(vscode_exts.glob("rust-lang.rust-analyzer-*/server/rust-analyzer"))
    if candidates:
        return str(candidates[-1])
    raise RuntimeError(
        "Could not find a working `rust-analyzer`. Set RUST_ANALYZER or install the rust-analyzer component."
    )


class LspClient:
    def __init__(self, root: Path):
        ra = find_rust_analyzer()
        self.proc = subprocess.Popen(
            [ra],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            cwd=str(root),
        )
        self.req_id = 0
        self.version = 1

    def send(self, msg: dict):
        body = json.dumps(msg).encode("utf-8")
        header = f"Content-Length: {len(body)}\r\n\r\n".encode("ascii")
        self.proc.stdin.write(header + body)
        self.proc.stdin.flush()

    def recv(self, timeout: float = 30.0) -> dict | None:
        import select

        deadline = time.monotonic() + timeout
        buf = b""
        while b"\r\n\r\n" not in buf:
            rem = deadline - time.monotonic()
            if rem <= 0:
                return None
            r, _, _ = select.select([self.proc.stdout], [], [], rem)
            if not r:
                return None
            chunk = os.read(self.proc.stdout.fileno(), 1)
            if not chunk:
                return None
            buf += chunk
        header = buf.decode("ascii")
        length = 0
        for line in header.split("\r\n"):
            if line.lower().startswith("content-length:"):
                length = int(line.split(":", 1)[1].strip())
        body = b""
        while len(body) < length:
            rem = deadline - time.monotonic()
            if rem <= 0:
                return None
            r, _, _ = select.select([self.proc.stdout], [], [], rem)
            if not r:
                return None
            chunk = os.read(self.proc.stdout.fileno(), length - len(body))
            if not chunk:
                return None
            body += chunk
        return json.loads(body.decode("utf-8"))

    def request(self, method: str, params: dict, timeout: float = 60.0) -> dict:
        self.req_id += 1
        rid = self.req_id
        self.send({"jsonrpc": "2.0", "id": rid, "method": method, "params": params})
        while True:
            msg = self.recv(timeout=timeout)
            if msg is None:
                raise TimeoutError(f"timed out waiting for response to {method}")
            if msg.get("id") == rid:
                return msg

    def notify(self, method: str, params: dict):
        self.send({"jsonrpc": "2.0", "method": method, "params": params})

    def wait_quiescent(self):
        """Wait for rust-analyzer to report `quiescent: true` after workspace load."""
        deadline = time.monotonic() + 90.0
        while time.monotonic() < deadline:
            msg = self.recv(timeout=1.0)
            if msg is None:
                continue
            method = msg.get("method")
            if method == "experimental/serverStatus":
                params = msg.get("params", {})
                if params.get("quiescent"):
                    return
            elif "id" in msg and "method" in msg:
                self.send({"jsonrpc": "2.0", "id": msg["id"], "result": None})
        raise TimeoutError("rust-analyzer did not become quiescent")

    def close(self):
        try:
            self.request("shutdown", {}, timeout=5.0)
            self.notify("exit", {})
        except Exception:
            pass
        self.proc.terminate()
        self.proc.wait(timeout=5)


CASES = [
    ("label_prop_after_text", 'Label("Hi", fo|)', "font_size"),
    ("label_prop_single_char", 'Label("Hi", f|)', "font_size"),
    ("label_prop_after_named", 'Label("Hi", color: RED, fo|)', "font_size"),
    ("column_prop", "Column(ga|)", "gap"),
    ("row_prop", "Row(ju|)", "justify"),
    ("panel_prop", "Panel(ra|)", "radius"),
    ("button_handler", 'PrimaryButton("+1", on_c|)', "on_click"),
    ("component_second_positional", 'StatBar("Accuracy", si|)', "size_var"),
    ("component_optional_after_named", 'StatBar("Accuracy", 62.0, color: RED, ma|)', "max"),
    ("component_shared_prop_after_named", 'Card("Title", width: 10, gr|)', "grow"),
    ("value_local_var", 'Label("Hi", font_size: si|)', "size_var"),
    ("element_name", "Col|", "Column"),
]


def main() -> int:
    orig_text = PROBE_FILE.read_text()
    uri = PROBE_FILE.as_uri()
    client = LspClient(ROOT)
    try:
        client.request(
            "initialize",
            {
                "processId": os.getpid(),
                "rootUri": ROOT.as_uri(),
                "capabilities": {
                    "textDocument": {"completion": {"completionItem": {"snippetSupport": False}}},
                    "window": {"workDoneProgress": True},
                    "experimental": {"serverStatusNotification": True},
                },
                "initializationOptions": {
                    "procMacro": {"enable": True},
                    "cargo": {"buildScripts": {"enable": True}},
                },
            },
        )
        client.notify("initialized", {})
        client.notify(
            "textDocument/didOpen",
            {"textDocument": {"uri": uri, "languageId": "rust", "version": 1, "text": orig_text}},
        )
        client.wait_quiescent()

        failures = []
        for name, snippet, expected in CASES:
            marker_pos = snippet.index("|")
            clean_snippet = snippet.replace("|", "")
            probe_fn = (
                "\nfn __autocomplete_probe() -> impl View {\n"
                "    let size_var = 9.0f32;\n"
                f"    ui! {{ {clean_snippet} }}\n"
                "}\n"
            )
            full_text = orig_text + probe_fn
            lines = full_text.splitlines()
            target_line = len(lines) - 2  # the `    ui! { ... }` line
            target_col = len("    ui! { ") + marker_pos

            client.version += 1
            client.notify(
                "textDocument/didChange",
                {
                    "textDocument": {"uri": uri, "version": client.version},
                    "contentChanges": [{"text": full_text}],
                },
            )
            resp = client.request(
                "textDocument/completion",
                {
                    "textDocument": {"uri": uri},
                    "position": {"line": target_line, "character": target_col},
                },
            )
            result = resp.get("result")
            if isinstance(result, dict):
                items = result.get("items", [])
            elif isinstance(result, list):
                items = result
            else:
                items = []
            labels = [item.get("label", "").split("(")[0].strip() for item in items]
            ok = expected in labels
            status = "PASS" if ok else "FAIL"
            print(f"[{status}] {name}: `{snippet}` -> expected `{expected}`")
            if not ok:
                failures.append((name, expected, labels[:15]))

        if failures:
            print("\nFailures:")
            for name, expected, sample in failures:
                print(f"  {name}: missing `{expected}`, got sample: {sample}")
            return 1
        print(f"\nAll {len(CASES)} autocomplete checks passed.")
        return 0
    finally:
        client.close()


if __name__ == "__main__":
    sys.exit(main())
