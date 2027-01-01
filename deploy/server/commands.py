"""Operational commands for lorebay-server: restart, lorebayd passthrough, and renew."""

import argparse
import subprocess
import sys

import replace_certificate
from helpers import fail, output, run

from server.common import (
    ACME_DIR,
    CERTBOT_IMAGE,
    LETSENCRYPT_DIR,
    TLS_DIR,
    compose_command,
    print_setup_link,
    require_done_state,
    verify_https,
)


def run_restart(_args):
    state = require_done_state()
    cmd = compose_command(state)
    check = subprocess.run(
        [*cmd, "run", "--rm", "--no-deps", "-T", "lorebayd", "check", "--config", "/etc/lorebay/lorebayd.json"],
        capture_output=True,
        text=True,
        check=False,
    )
    if check.returncode != 0:
        if check.stdout:
            print(check.stdout, end="", file=sys.stderr)
        if check.stderr:
            print(check.stderr, end="", file=sys.stderr)
        return check.returncode
    run(*cmd, "up", "-d", "--wait", "--force-recreate")
    verify_https(state["address"])
    print_setup_link(state)
    return 0


def run_lorebayd(args):
    state = require_done_state()
    cmd = compose_command(state)
    container = output(*cmd, "ps", "-q", "lorebayd")
    if not container:
        fail("Lorebay isn't running; start it with sudo lorebay-server restart")
    exec_cmd = [*cmd, "exec"]
    if not sys.stdin.isatty():
        exec_cmd.append("-T")
    exec_cmd.extend(["lorebayd", "/usr/local/bin/lorebayd", "--config", "/etc/lorebay/lorebayd.json", *args.args])
    return subprocess.run(exec_cmd, check=False).returncode


def run_renew(_args):
    state = require_done_state()
    if state.get("tls") != "letsencrypt":
        fail(
            "This installation uses its own certificate. Replace it with replace-certificate.py (see Web address and HTTPS)."
        )
    address = state["address"]
    run(
        "docker",
        "run",
        "--rm",
        "--volume",
        f"{LETSENCRYPT_DIR}:/etc/letsencrypt",
        "--volume",
        f"{ACME_DIR}:/var/www/acme",
        CERTBOT_IMAGE,
        "renew",
        "--quiet",
    )
    live_le = LETSENCRYPT_DIR / "live" / address
    cert_path = live_le / "fullchain.pem"
    key_path = live_le / "privkey.pem"
    current_cert = TLS_DIR / "live/certificate.pem"
    if not cert_path.is_file() or not key_path.is_file():
        fail(f"Renewed certificate pair is missing under {live_le}")
    if current_cert.is_file() and cert_path.read_bytes() == current_cert.read_bytes():
        return 0
    nginx_id = output(*compose_command(state), "ps", "-q", "nginx")
    if not nginx_id:
        fail("nginx container is not running")
    replace_certificate.replace(
        argparse.Namespace(
            domain=address,
            certificate=cert_path,
            key=key_path,
            directory=TLS_DIR,
            container=nginx_id,
            nginx_directory=None,
            connect="127.0.0.1",
        )
    )
    return 0
