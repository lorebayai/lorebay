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
    ('"~^/previews/"', "unmatched"),
], rows
assert re.search(r"log_format lorebay_redacted [^;]*\$lorebay_logged_uri\b", rendered), "log_format"
for name in ("docker/lorebayd.json", "native/install.py"):
    assert "device_verification_rate_limit" not in (HERE.parent / name).read_text(), name
notices_check = (
    "import assert from 'node:assert/strict'; "
    "import { mkdtempSync, mkdirSync, readdirSync, rmSync, writeFileSync } from 'node:fs'; "
    "import { join } from 'node:path'; "
    "import { tmpdir } from 'node:os'; "
    "import { checkPackage, generateWebNotices, loadAllowed } from './.moon/web-notices.mjs'; "
    "const policy = loadAllowed('.'); "
    "const d = mkdtempSync(join(tmpdir(), 'wn-')); "
    "try { "
    "for (const name of ['nonfont', 'codefont', 'busboy', 'noticeonly', 'fastjwt', 'emptylic', 'badapp']) "
    "mkdirSync(join(d, name)); "
    "writeFileSync(join(d, 'codefont/a.ttf'), ''); "
    "writeFileSync(join(d, 'codefont/index.js'), ''); "
    "writeFileSync(join(d, 'codefont/OFL.txt'), 'SIL OPEN FONT LICENSE'); "
    "writeFileSync(join(d, 'busboy/LICENSE'), 'Copyright Brian White. All rights reserved.\\n\\nPermission is hereby granted, free of charge, to any person obtaining a copy of this software.'); "
    "writeFileSync(join(d, 'noticeonly/NOTICE'), 'Custom notice'); "
    "writeFileSync(join(d, 'fastjwt/LICENSE'), 'Licensed under the Apache License, Version 2.0'); "
    "writeFileSync(join(d, 'emptylic/LICENSE'), '   \\n'); "
    "assert.throws(() => checkPackage(new Map(), policy, { label: 'bad-gpl', lic: 'GPL-3.0', pkgDir: d }), /Disallowed license GPL-3\\.0 for bad-gpl/); "
    "assert.throws(() => checkPackage(new Map(), policy, { label: 'no-lic', lic: '', pkgDir: d }), /No license declared for no-lic/); "
    "assert.throws(() => checkPackage(new Map(), policy, { label: 'empty-lic', lic: 'MIT', pkgDir: join(d, 'emptylic') }), /Empty LICENSE for empty-lic/); "
    "assert.throws(() => checkPackage(new Map(), policy, { label: 'nonfont-ofl', lic: 'OFL-1.1', pkgDir: join(d, 'nonfont') }), /Disallowed license OFL-1\\.1 for nonfont-ofl/); "
    "assert.throws(() => checkPackage(new Map(), policy, { label: 'code-ofl', lic: 'OFL-1.1', pkgDir: join(d, 'codefont') }), /Disallowed license OFL-1\\.1 for code-ofl/); "
    "assert.throws(() => checkPackage(new Map(), policy, { label: 'sharp', lic: 'Apache-2.0', pkgDir: d }), /Unused package must not be shipped: sharp/); "
    "assert.throws(() => checkPackage(new Map(), policy, { label: '@img/sharp-linux-x64', lic: 'Apache-2.0', pkgDir: d }), /Unused package must not be shipped: @img\\/sharp-linux-x64/); "
    "const e = new Map(); "
    "checkPackage(e, policy, { label: 'mit-pkg', lic: 'MIT', pkgDir: join(d, 'nonfont') }); "
    "checkPackage(e, policy, { label: 'mit0-pkg', lic: 'MIT-0', pkgDir: join(d, 'nonfont') }); "
    "checkPackage(e, policy, { label: 'next/dist/compiled/busboy', lic: '', pkgDir: join(d, 'busboy') }); "
    "checkPackage(e, policy, { label: 'notice-pkg', lic: 'MIT', pkgDir: join(d, 'noticeonly') }); "
    "checkPackage(e, policy, { label: 'fastjwt-pkg', lic: 'Apache-2.0', pkgDir: join(d, 'fastjwt') }); "
    "assert.match(e.get('mit-pkg@').text, /FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT/); "
    "assert.match(e.get('mit0-pkg@').text, /FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT/); "
    "assert.doesNotMatch(e.get('mit0-pkg@').text, /subject to the following conditions/); "
    "assert.equal(e.get('next/dist/compiled/busboy@').lic, 'MIT'); "
    "assert.match(e.get('notice-pkg@').text, /FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT/); "
    "assert.match(e.get('notice-pkg@').text, /Custom notice/); "
    "assert.match(e.get('fastjwt-pkg@').text, /TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION/); "
    "assert.throws(() => generateWebNotices({ root: '.', appDir: join(d, 'badapp'), out: join(d, 'out.txt') }), /Missing directory/); "
    "const nextStore = readdirSync('node_modules/.pnpm').find((x) => x.startsWith('next@')); "
    "for (const rel of ['.next/standalone/node_modules/.pnpm', '.next/standalone/apps/app/.next/server', '.next/static']) "
    "mkdirSync(join(d, 'badapp', rel), { recursive: true }); "
    "assert.throws(() => generateWebNotices({ root: '.', appDir: join(d, 'badapp'), out: join(d, 'out.txt') }), /Empty directory/); "
    "const ns = join(d, 'badapp/.next/standalone/node_modules/.pnpm', nextStore, 'node_modules/next/dist/compiled/next-server'); "
    "mkdirSync(ns, { recursive: true }); "
    "writeFileSync(join(ns, 'app-page-turbo.runtime.prod.js'), ''); "
    "writeFileSync(join(d, 'badapp/.next/standalone/apps/app/.next/server/a.js'), ''); "
    "writeFileSync(join(d, 'badapp/.next/static/b.js'), ''); "
    "assert.throws(() => generateWebNotices({ root: '.', appDir: join(d, 'badapp'), out: join(d, 'out.txt') }), /No compiled refs/); "
    "writeFileSync(join(d, 'badapp/.next/standalone/apps/app/.next/server/a.js'), 'next/dist/compiled/bytes'); "
    "writeFileSync(join(d, 'badapp/.next/static/b.js'), 'next/dist/compiled/process'); "
    "assert.throws(() => generateWebNotices({ root: '.', appDir: join(d, 'badapp'), out: join(d, 'out.txt') }), /Missing directory: .*server\\/app/); "
    "mkdirSync(join(d, 'badapp/.next/standalone/node_modules/.pnpm/swc/node_modules/@swc/core-linux-x64-gnu'), { recursive: true }); "
    "assert.throws(() => generateWebNotices({ root: '.', appDir: join(d, 'badapp'), out: join(d, 'out.txt') }), /Build-only package in the standalone output: @swc\\/core-linux-x64-gnu/); "
    "} finally { rmSync(d, { recursive: true, force: true }); }"
)
run("node", "--input-type=module", "-e", notices_check, cwd=HERE.parents[1])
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
    capture_output=True, env={**os.environ, "ACTIONS_KEY": "check"},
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
    if not re.search(r"\berror_log\s+/dev/null\s+emerg\s*;", locations.get("^~ /previews/", "")):
        raise SystemExit("nginx must not log errors for preview paths")
    for location in (
        "~ ^/api/v1/namespaces/[^/]+/spaces/[^/]+/files/[^/]+/upload$",
        "^~ /previews/",
        "/",
    ):
        header = r"\bproxy_set_header\s+X-Forwarded-For\s+\$remote_addr\s*;"
        if len(re.findall(header, locations.get(location, ""))) != 1:
            raise SystemExit(f"nginx must forward the client address in location {location}")
run("sh", "-n", HERE.parent / "docker/start-nginx.sh")
print("Deployment Python syntax, device map, default wrong-code limit, trusted Compose subnet and nginx forwarded-header checks passed")
