#!/usr/bin/env python3
import json
import os
import re
import sys
import tempfile
from pathlib import Path

from helpers import HERE, render, run

for source in HERE.parent.rglob("*.py"):
    compile(source.read_bytes(), str(source), "exec")
rendered = render("lorebay.example.com", "/check")
for name, endpoint in [("registration", "register"), ("device", "device")]:
    block = re.search(
        rf'map "\$request_method:\$uri" \$lorebay_{name} \{{(.*?)\n\}}',
        rendered, re.S,
    )
    assert block is not None, f"Missing {name} map"
    entries = dict(re.findall(
        r'^\s*"([^"\n]+)"\s+(\$lorebay_caller);\s*$', block[1], re.M,
    ))
    assert entries == {f"POST:/api/oauth/{endpoint}": "$lorebay_caller"}, name
    assert re.search(r'default\s+"";', block[1]), name
if "--no-docker" in sys.argv[1:]:
    print("Deployment Python syntax and registration/device maps passed; Docker checks skipped")
    raise SystemExit(0)

compose = run(
    "docker", "compose", "--env-file", HERE.parent / "docker/example.env",
    "-f", HERE.parent / "docker/compose.yml", "config", "--format", "json",
    capture_output=True, env={**os.environ, "ACTIONS_KEY": "check"},
)
IMAGE = json.loads(compose.stdout)["services"]["nginx"]["image"]


with tempfile.TemporaryDirectory(prefix="lorebay-nginx-") as temporary:
    directory = Path(temporary)
    run(
        "openssl",
        "req",
        "-x509",
        "-newkey",
        "rsa:2048",
        "-nodes",
        "-days",
        "1",
        "-subj",
        "/CN=lorebay.example.com",
        "-addext",
        "subjectAltName=DNS:lorebay.example.com",
        "-keyout",
        directory / "key.pem",
        "-out",
        directory / "certificate.pem",
        capture_output=True,
    )
    (directory / "site.conf").write_text(rendered)
    (directory / "live").symlink_to(".")
    (directory / "nginx.conf").write_text(
        "pid /tmp/nginx.pid;\nerror_log stderr;\nevents {}\nhttp {\n"
        "access_log off;\ninclude /check/site.conf;\n"
        "server { listen 443 ssl default_server; listen [::]:443 ssl default_server;"
        " ssl_reject_handshake on; }\n}\n"
    )
    run(
        "docker",
        "run",
        "--rm",
        "--network",
        "none",
        "--entrypoint",
        "nginx",
        "--mount",
        f"type=bind,source={directory},target=/check,readonly",
        IMAGE,
        "-t",
        "-c",
        "/check/nginx.conf",
    )
run("sh", "-n", HERE.parent / "docker/start-nginx.sh")
print("Deployment Python syntax, registration/device maps and pinned nginx configuration checks passed")
