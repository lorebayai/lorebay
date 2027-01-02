"""Shared paths, state, Compose invocation, and HTTPS readiness for lorebay-server."""

import json
import socket
import ssl
import time
import zipfile
from pathlib import Path

from helpers import atomic_write, fail, leaf_der, output

ROOT_DIR = Path("/srv/lorebay")
SERVER_DIR = ROOT_DIR / "server"
RELEASES_DIR = ROOT_DIR / "releases"
RELEASE_LINK = SERVER_DIR / "release"
STATE_FILE = ROOT_DIR / "state"
ENV_FILE = SERVER_DIR / "lorebay.env"
SETTINGS_DIR = SERVER_DIR / "settings"
DATA_DIR = SERVER_DIR / "data"
TLS_DIR = ROOT_DIR / "tls"
LETSENCRYPT_DIR = ROOT_DIR / "letsencrypt"
ACME_DIR = ROOT_DIR / "acme"
LOCK_FILE = Path("/run/lock/lorebay-server.lock")
INSTALLED_BIN = Path("/usr/local/bin/lorebay-server")
SYSTEMD_DIR = Path("/etc/systemd/system")
CERTBOT_IMAGE = (
    "certbot/certbot:v5.12.1"
    "@sha256:413b8d8eecba42541b89c2e0fa9bcc858ac110447371a7f4fd79b789283344dc"
)
DOCKER_UID = 65532


def zipapp_path():
    return Path(__file__).resolve().parents[1]


def zipapp_version():
    archive = zipapp_path()
    if zipfile.is_zipfile(archive):
        with zipfile.ZipFile(archive) as handle:
            return handle.read("version").decode("utf-8").strip()
    fail("lorebay-server must run from its built zipapp")


def load_state():
    if not STATE_FILE.is_file():
        return None
    try:
        return json.loads(STATE_FILE.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        fail(f"Could not read {STATE_FILE}: {error}")


def require_done_state():
    state = load_state()
    if not state or state.get("status") != "done":
        fail("Lorebay is not set up yet; run sudo lorebay-server setup")
    return state


def save_state(state):
    atomic_write(STATE_FILE, json.dumps(state, indent=2) + "\n", mode=0o600)


def compose_command(state):
    command = [
        "docker",
        "compose",
        "--project-name",
        "lorebay",
        "--env-file",
        str(ENV_FILE),
        "-f",
        str(RELEASE_LINK / "deploy/docker/compose.yml"),
    ]
    if state.get("tls") == "letsencrypt":
        command.extend(["-f", str(RELEASE_LINK / "deploy/docker/acme.yml")])
    return command


def verify_https(address, timeout=60):
    """Verify 127.0.0.1:443 serves the live leaf certificate and answers 200 on GET /readyz."""
    expected = leaf_der(TLS_DIR / "live/certificate.pem")
    context = ssl._create_unverified_context()
    deadline = time.monotonic() + timeout
    last_error = "no response"
    request = (
        f"GET /readyz HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"
    ).encode("ascii")
    while time.monotonic() < deadline:
        try:
            with socket.create_connection(("127.0.0.1", 443), timeout=5) as conn:
                with context.wrap_socket(conn, server_hostname=address) as client:
                    if client.getpeercert(binary_form=True) != expected:
                        last_error = "served certificate does not match live pair"
                    else:
                        client.sendall(request)
                        chunks = []
                        while chunk := client.recv(4096):
                            chunks.append(chunk)
                        status_line = (
                            b"".join(chunks).split(b"\r\n", 1)[0].decode("ascii", "replace")
                        )
                        parts = status_line.split(" ", 2)
                        if len(parts) >= 2 and parts[1] == "200":
                            return
                        last_error = f"unexpected HTTP status: {status_line}"
        except OSError as error:
            last_error = str(error)
        time.sleep(0.2)
    fail(f"Lorebay did not answer over HTTPS at https://{address}/readyz: {last_error}")


def print_setup_link(state):
    logs = output(*compose_command(state), "logs", "--no-color", "--no-log-prefix", "lorebayd")
    matches = [line.strip() for line in logs.splitlines() if line.startswith("Setup link for Server admin ")]
    if matches:
        print(matches[-1], flush=True)
