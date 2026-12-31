#!/usr/bin/env python3
import json
import os
import re
import sys
import tempfile
from pathlib import Path

from helpers import HERE, render, run, without_comments

for source in HERE.parent.rglob("*.py"):
    compile(source.read_bytes(), str(source), "exec")
rendered = render("lorebay.example.com", "/check")
block = re.search(
    r'map "\$request_method:\$uri" \$lorebay_device \{(.*?)\n\}', rendered, re.S,
)
assert block is not None, "Missing device map"
entries = dict(re.findall(
    r'^\s*"([^"\n]+)"\s+(\$lorebay_caller);\s*$', block[1], re.M,
))
assert entries == {"POST:/api/oauth/device": "$lorebay_caller"}, "device"
assert re.search(r'default\s+"";', block[1]), "device"
block = re.search(r"map \$uri \$lorebay_logged_uri \{(.*?)\n\}", rendered, re.S)
assert block is not None, "Missing logged URI map"
rows = re.findall(r"^\s*(\S+)\s+(\S+);\s*$", block[1], re.M)
assert rows == [
    ("default", "$uri"),
    ('"~^/previews/[^/]+/still/[^/]+$"', '"/previews/{token}/still/{width}"'),
    ('"~^/previews/[^/]+/display$"', '"/previews/{token}/display"'),
    ('"~^/previews/[^/]+/pages/[^/]+$"', '"/previews/{token}/pages/{n}"'),
    ('"~^/previews/[^/]+/pages/[^/]+/strip$"', '"/previews/{token}/pages/{n}/strip"'),
    ('"~^/previews/[^/]+/sprite$"', '"/previews/{token}/sprite"'),
    ('"~^/previews/[^/]+/media$"', '"/previews/{token}/media"'),
    ('"~^/previews/[^/]+/live$"', '"/previews/{token}/live"'),
    ('"~^/previews/[^/]+/tab$"', '"/previews/{token}/tab"'),
    ('"~^/previews/[^/]+/tab/renewals$"', '"/previews/{token}/tab/renewals"'),
    ('"~^/previews/"', "unmatched"),
], rows
assert re.search(r"log_format lorebay_redacted [^;]*\$lorebay_logged_uri\b", rendered), "log_format"
assert re.search(r"log_format lorebay_redacted [^;]*\$request_id\b", rendered), "log_format"
for name in ("docker/lorebayd.json", "native/install.py"):
    assert "wrong_codes_per_minute" not in (HERE.parent / name).read_text(), name
dockerfile = (HERE.parent / "docker/Dockerfile").read_text()
assert "&& node .moon/web-notices.mjs\n" in dockerfile, "Dockerfile must run .moon/web-notices.mjs without arguments"
assert (
    "COPY --from=web /repo/apps/app/.next/THIRD-PARTY-NOTICES-WEB.txt /usr/share/doc/lorebayd/\n"
    in dockerfile
), "Dockerfile must copy THIRD-PARTY-NOTICES-WEB.txt"
if "--no-docker" in sys.argv[1:]:
    print("Deployment Python syntax, device map and default wrong-code limit passed; Docker checks skipped")
    raise SystemExit(0)

compose = run(
    "docker", "compose", "--env-file", HERE.parent / "docker/example.env",
    "-f", HERE.parent / "docker/compose.yml", "config", "--format", "json",
    capture_output=True,
    env={**os.environ, "ACTIONS_KEY": "check", "PREVIEWS_GRANT_KEY": "check"},
)
details = json.loads(compose.stdout)
IMAGE = details["services"]["nginx"]["image"]
subnets = [
    entry["subnet"]
    for entry in details["networks"]["default"].get("ipam", {}).get("config", [])
]
config = json.loads((HERE.parent / "docker/lorebayd.json").read_text())
if len(subnets) != 1 or config.get("http", {}).get("trusted_proxies") != subnets:
    raise SystemExit("lorebayd must trust exactly the fixed Compose default subnet")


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
    dump = run(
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
        "-T",
        "-c",
        "/check/nginx.conf",
        capture_output=True,
        text=True,
    )
    locations = {
        name.strip(): body
        for name, body in re.findall(r"\blocation\s+([^{]+)\{([^{}]*)\}", without_comments(dump.stdout))
    }
    upload = "~ ^/api/v1/namespaces/[^/]+/spaces/[^/]+/files/[^/]+/upload$"
    pages = "~* ^/(auth/callback|auth/confirm|forgot-password|notifications/unsubscribe|sign-in|sign-up|web/email-unsubscribes)(/|$)"
    for location in ("^~ /previews/", upload, pages):
        if not re.search(r"\berror_log\s+/dev/null\s+emerg\s*;", locations.get(location, "")):
            raise SystemExit(f"nginx must not log errors in location {location}")
    for location in (upload, "^~ /previews/", pages, "/"):
        header = r"\bproxy_set_header\s+X-Forwarded-For\s+\$remote_addr\s*;"
        if len(re.findall(header, locations.get(location, ""))) != 1:
            raise SystemExit(f"nginx must forward the client address in location {location}")
        request_id = r"\bproxy_set_header\s+X-Request-Id\s+\$request_id\s*;"
        if len(re.findall(request_id, locations.get(location, ""))) != 1:
            raise SystemExit(f"nginx must set X-Request-Id in location {location}")
run("sh", "-n", HERE.parent / "docker/start-nginx.sh")
print("Deployment Python syntax, device map, default wrong-code limit, trusted Compose subnet and nginx forwarded-header checks passed")
