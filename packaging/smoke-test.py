#!/usr/bin/env python3
"""Start a built app, check that its window really draws, save a picture of it and quit it.

    packaging/smoke-test.py <program> <picture.png>

Uses the app's own control channel (docs/control-protocol.md) and a throwaway data folder.
"""

import json
import os
import pathlib
import secrets
import socket
import subprocess
import sys
import tempfile
import time

program, picture = pathlib.Path(sys.argv[1]).resolve(), pathlib.Path(sys.argv[2]).resolve()
picture.parent.mkdir(parents=True, exist_ok=True)
with socket.socket() as s:
    s.bind(("127.0.0.1", 0))
    port = s.getsockname()[1]
token = secrets.token_hex(32)

print(subprocess.run([program, "--version"], check=True, capture_output=True, text=True, timeout=60).stdout.strip())

with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as data:
    log = open(picture.with_suffix(".log"), "w")
    app = subprocess.Popen(
        [program, "--empty", "--data-dir", data, "--control", str(port)],
        env={**os.environ, "FILMCRAFT_CONTROL_TOKEN": token},
        stdout=log,
        stderr=subprocess.STDOUT,
    )

    def call(method, **params):
        with socket.create_connection(("127.0.0.1", port), timeout=70) as c:
            c.sendall((json.dumps({"id": 1, "token": token, "method": method, "params": params}) + "\n").encode())
            reply = json.loads(c.makefile().readline())
        if not reply.get("ok"):
            raise RuntimeError(f"{method}: {reply}")
        return reply.get("result")

    try:
        deadline = time.time() + 120
        while True:
            if app.poll() is not None:
                sys.exit(f"the app stopped by itself, exit code {app.returncode}")
            try:
                call("ui.inspect")
                break
            except (OSError, ValueError, RuntimeError) as e:
                if time.time() > deadline:
                    sys.exit(f"the app never answered: {e}")
                time.sleep(1)
        time.sleep(5)
        call("ui.screenshot", path=str(picture))
        time.sleep(5)
        if app.poll() is not None:
            sys.exit(f"the app stopped after opening, exit code {app.returncode}")
        size = picture.stat().st_size
        if size < 10_000:
            sys.exit(f"the window looks empty: the picture is only {size} bytes")
        print(f"OK: the window opened and drew itself ({size} byte picture)")
    finally:
        app.kill()
        app.wait()
        log.close()
        print(picture.with_suffix(".log").read_text(errors="replace")[-3000:])
