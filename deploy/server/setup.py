"""Setup command for lorebay-server: preflight checks, files, TLS, install, and start."""

import base64
import contextlib
import errno
import http.server
import json
import os
import platform
import re
import secrets
import shutil
import socket
import subprocess
import sys
import tarfile
import tempfile
import threading
import urllib.error
import urllib.request
from pathlib import Path

from helpers import (
    atomic_copy,
    atomic_symlink,
    atomic_write,
    certificate,
    copy_pair,
    domain_name,
    ensure_dir,
    fail,
    fetch_release_files,
    lock,
    run,
    sync_dir,
    sync_tree,
)

from server.common import (
    ACME_DIR,
    CERTBOT_IMAGE,
    DATA_DIR,
    DOCKER_UID,
    ENV_FILE,
    INSTALLED_BIN,
    LETSENCRYPT_DIR,
    LOCK_FILE,
    RELEASES_DIR,
    RELEASE_LINK,
    ROOT_DIR,
    SERVER_DIR,
    SETTINGS_DIR,
    STATE_FILE,
    SYSTEMD_DIR,
    TLS_DIR,
    compose_command,
    load_state,
    print_setup_link,
    save_state,
    verify_https,
    zipapp_path,
    zipapp_version,
)

MIN_FREE_BYTES = 2 * 1024 * 1024 * 1024
# Mirrors libs/rust/types/src/reserved.rs RESERVED_WORDS plus DEFAULT_ORG_SLUG ("team") from config.rs.
_RESERVED_ADMIN_USERNAMES = frozenset(
    {
        "home",
        "inbox",
        "feed",
        "agents",
        "settings",
        "login",
        "pricing",
        "account",
        "account-deleted",
        "invitations",
        "notifications",
        "sign-in",
        "sign-up",
        "forgot-password",
        "auth",
        "privacy",
        "terms",
        "healthz",
        "readyz",
        "api",
        "mcp",
        "web",
        "previews",
        "oauth",
        "files",
        "new",
        "docs",
        "help",
        "status",
        "about",
        "blog",
        "admin",
        "www",
        "search",
        "explore",
        "join",
        "orgs",
        "spaces",
        "support",
        "security",
        "legal",
        "billing",
        "checkout",
        "download",
        "install",
        "static",
        "assets",
        "public",
        "sign-out",
        "logout",
        "signup",
        "signin",
        "register",
        "users",
        "teams",
        "changelog",
        "contact",
        "lorebay",
    }
)
_DEFAULT_ORG_SLUG = "team"
_UUID_SHAPED_RE = re.compile(
    r"(?:[0-9a-f]{32}|[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})"
)

RENEW_SERVICE = """[Unit]
Description=Renew Lorebay TLS certificate
After=docker.service
Requires=docker.service

[Service]
Type=oneshot
ExecStart=/usr/local/bin/lorebay-server renew
"""

RENEW_TIMER = """[Unit]
Description=Renew Lorebay TLS certificate twice daily

[Timer]
OnCalendar=*-*-* 00,12:00:00
RandomizedDelaySec=1h
Persistent=true

[Install]
WantedBy=timers.target
"""


def _normalize_address(raw):
    value = raw.strip()
    if value.startswith("https://"):
        value = value[len("https://") :]
        if value.endswith("/"):
            value = value[:-1]
    elif "://" in value or "/" in value or ":" in value:
        fail(
            "Supply a web address like lorebay.example.com or https://lorebay.example.com (no other scheme, port, or path)"
        )
    return domain_name(value)


def _validate_admin(raw):
    value = raw.strip()
    if (
        len(value) < 3
        or len(value) > 63
        or not re.fullmatch(r"[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?", value)
    ):
        fail(
            "Supply an admin username of 3 to 63 lowercase ASCII letters, digits, or hyphens, starting and ending with a letter or digit"
        )
    if value == _DEFAULT_ORG_SLUG:
        fail(
            f"Admin username '{value}' is reserved for the default organization; choose another username"
        )
    if value in _RESERVED_ADMIN_USERNAMES:
        fail(f"Admin username '{value}' is reserved; choose another username")
    if _UUID_SHAPED_RE.fullmatch(value):
        fail("Admin username cannot have the shape of a UUID; choose another username")
    return value


def _prompt_value(label, flag, default, validate):
    if sys.stdin.isatty():
        suffix = f" [{default}]" if default else ""
        try:
            entered = input(f"{label}{suffix}: ").strip()
        except EOFError:
            entered = ""
        if not entered and default:
            return default
        if not entered:
            fail(f"Missing {flag} (provide {flag} or enter a value)")
        return validate(entered)
    if default:
        return default
    fail(f"Missing {flag} (pass {flag} or run in a terminal)")


def _existing_compose_containers():
    try:
        result = subprocess.run(
            ["docker", "ps", "-a", "-q", "--filter", "label=com.docker.compose.project=lorebay"],
            capture_output=True,
            text=True,
            check=False,
        )
    except FileNotFoundError:
        return []
    if result.returncode != 0:
        return []
    return [line for line in result.stdout.splitlines() if line.strip()]


def _check_host(tls_mode):
    if platform.machine() != "x86_64":
        fail("Supported processor: x86_64 only")
    for args in (("docker", "version"), ("docker", "compose", "version")):
        try:
            result = subprocess.run(args, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        except FileNotFoundError:
            fail("Docker with Compose is required: https://docs.docker.com/engine/install/")
        if result.returncode != 0:
            fail("Docker with Compose is required: https://docs.docker.com/engine/install/")
    try:
        openssl_result = subprocess.run(
            ("openssl", "version"), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL
        )
    except OSError:
        fail("OpenSSL is required; install the openssl package and try again")
    if openssl_result.returncode != 0:
        fail("OpenSSL is required; install the openssl package and try again")
    if tls_mode == "letsencrypt" and not Path("/run/systemd/system").is_dir():
        fail("systemd is required for Let's Encrypt renewal; use --certificate and --key instead")
    probe = ROOT_DIR
    while not probe.exists():
        probe = probe.parent
    free_bytes = shutil.disk_usage(probe).free
    if free_bytes < MIN_FREE_BYTES:
        fail(
            f"Too little free space under {probe} for {ROOT_DIR}: need at least 2 GiB free "
            f"({free_bytes // (1024 * 1024)} MiB available); free space and try again"
        )


def _bind_dual_stack(port):
    try:
        sock = socket.socket(socket.AF_INET6, socket.SOCK_STREAM)
        sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        sock.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 0)
        sock.bind(("::", port))
        return sock, socket.AF_INET6
    except OSError as ipv6_error:
        # Fallback only when IPv6 is disabled on the host; port-in-use errors must still fail.
        if ipv6_error.errno in (
            errno.EAFNOSUPPORT,
            errno.EPROTONOSUPPORT,
            errno.EADDRNOTAVAIL,
        ):
            sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
            sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
            sock.bind(("0.0.0.0", port))
            return sock, socket.AF_INET
        raise


def _check_port_free(port):
    try:
        sock, _ = _bind_dual_stack(port)
        sock.close()
    except OSError as error:
        fail(f"Port {port} is already in use; free port {port} and try again ({error})")


class _Port80Server(http.server.ThreadingHTTPServer):
    allow_reuse_address = True

    def __init__(self, handler_class):
        try:
            probe, family = _bind_dual_stack(80)
            probe.close()
        except OSError as error:
            fail(f"Port 80 is already in use; free port 80 and try again ({error})")
        self.address_family = family
        bind_host = "::" if family == socket.AF_INET6 else "0.0.0.0"
        super().__init__((bind_host, 80), handler_class)

    def server_bind(self):
        if self.address_family == socket.AF_INET6:
            self.socket.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 0)
        super().server_bind()


def _make_challenge_handler(token=None, acme_dir=None):
    class Handler(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            prefix = "/.well-known/acme-challenge/"
            if not self.path.startswith(prefix):
                self.send_response(404)
                self.end_headers()
                return
            name = self.path[len(prefix) :]
            if token is not None and name == token:
                body = token.encode("ascii")
                self.send_response(200)
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)
                return
            if acme_dir is not None and name and "/" not in name and name not in (".", ".."):
                candidate = (acme_dir / ".well-known/acme-challenge" / name).resolve()
                root = (acme_dir / ".well-known/acme-challenge").resolve()
                if candidate.is_file() and candidate.is_relative_to(root):
                    data = candidate.read_bytes()
                    self.send_response(200)
                    self.send_header("Content-Length", str(len(data)))
                    self.end_headers()
                    self.wfile.write(data)
                    return
            self.send_response(404)
            self.end_headers()

        def log_message(self, _format, *_args):
            return

    return Handler


def _serve_port_80(token=None, acme_dir=None):
    server = _Port80Server(_make_challenge_handler(token=token, acme_dir=acme_dir))
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    return server, thread


def _check_ports_and_address(address):
    _check_port_free(443)
    token = secrets.token_urlsafe(24)
    server, thread = _serve_port_80(token=token)
    try:
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
        url = f"http://{address}/.well-known/acme-challenge/{token}"
        try:
            with opener.open(url, timeout=5) as response:
                body = response.read().decode("ascii", "replace")
                if response.status != 200 or body != token:
                    fail(
                        f"http://{address}/ did not return the expected check token. Point the DNS name {address} at this server, wait for DNS to propagate, and try again."
                    )
        except (urllib.error.URLError, OSError) as error:
            fail(
                f"http://{address}/ did not reach this server on port 80 ({error}). Point the DNS name {address} at this server, wait for DNS to propagate, and try again."
            )
    finally:
        server.shutdown()
        server.server_close()
        thread.join(timeout=5)


def _extract_bundle(archive_path, destination):
    dest_root = destination.resolve()
    with tarfile.open(archive_path, "r:gz") as archive:
        members = archive.getmembers()
        for member in members:
            name = member.name.rstrip("/")
            if not name or member.name.startswith("/") or any(p in ("", ".", "..") for p in name.split("/")):
                fail(f"Deployment bundle contains an unsafe path: {member.name}")
            if member.islnk():
                fail(f"Deployment bundle contains an unsupported link: {member.name}")
            if member.issym():
                link = member.linkname
                if not link or link.startswith("/"):
                    fail(f"Deployment bundle contains an unsafe symlink: {member.name}")
                target = (dest_root / Path(name).parent / link).resolve()
                if not target.is_relative_to(dest_root):
                    fail(f"Deployment bundle contains an escaping symlink: {member.name}")
            elif not (member.isfile() or member.isdir()):
                fail(f"Deployment bundle contains an unsupported entry: {member.name}")
        extract_kwargs = {"filter": "data"} if hasattr(tarfile, "data_filter") else {}
        archive.extractall(destination, **extract_kwargs)
    if not (destination / "deploy/docker/compose.yml").is_file():
        fail("Deployment bundle is missing deploy/docker/compose.yml")


def _is_complete_release(release_dir):
    return (
        release_dir.is_dir()
        and (release_dir / "deploy/docker/compose.yml").is_file()
        and (release_dir / "lorebay-server").is_file()
    )


def _install_release_dir(release_dir, archive_path):
    if _is_complete_release(release_dir):
        return release_dir
    ensure_dir(RELEASES_DIR, 0o755)
    partial_dir = RELEASES_DIR / f"{release_dir.name}.partial"
    shutil.rmtree(partial_dir, ignore_errors=True)
    if release_dir.is_dir():
        shutil.rmtree(release_dir, ignore_errors=True)
    else:
        release_dir.unlink(missing_ok=True)
    partial_dir.mkdir(mode=0o755)
    try:
        _extract_bundle(archive_path, partial_dir)
        script_copy = partial_dir / "lorebay-server"
        shutil.copyfile(zipapp_path(), script_copy)
        script_copy.chmod(0o755)
        sync_tree(partial_dir)
        os.replace(partial_dir, release_dir)
        sync_dir(RELEASES_DIR)
    finally:
        shutil.rmtree(partial_dir, ignore_errors=True)
    return release_dir


def _write_env_file(address):
    if ENV_FILE.is_file():
        entries = {}
        for line in ENV_FILE.read_text(encoding="utf-8").splitlines():
            if "=" in line and not line.lstrip().startswith("#"):
                key, value = line.split("=", 1)
                entries[key] = value
        entries["DOMAIN"] = address
        entries.setdefault("DATA_DIRECTORY", str(DATA_DIR))
        entries.setdefault("SETTINGS_DIRECTORY", str(SETTINGS_DIR))
        entries.setdefault("CERTIFICATE_DIRECTORY", str(TLS_DIR))
        entries.setdefault("HASH_KEY", secrets.token_hex(32))
        entries.setdefault("PREVIEWS_GRANT_KEY", secrets.token_hex(32))
        entries.setdefault("ACTIONS_KEY", base64.b64encode(secrets.token_bytes(32)).decode("ascii"))
    else:
        entries = {
            "DOMAIN": address,
            "DATA_DIRECTORY": str(DATA_DIR),
            "SETTINGS_DIRECTORY": str(SETTINGS_DIR),
            "CERTIFICATE_DIRECTORY": str(TLS_DIR),
            "HASH_KEY": secrets.token_hex(32),
            "PREVIEWS_GRANT_KEY": secrets.token_hex(32),
            "ACTIONS_KEY": base64.b64encode(secrets.token_bytes(32)).decode("ascii"),
        }
    content = "".join(f"{key}={value}\n" for key, value in entries.items())
    atomic_write(ENV_FILE, content, mode=0o600)


def _install_certificate(args, address, resuming, prev_tls):
    ensure_dir(TLS_DIR, 0o700)
    live_cert = TLS_DIR / "live/certificate.pem"
    live_key = TLS_DIR / "live/key.pem"
    tls_mode = "own" if args.certificate else "letsencrypt"
    if resuming and prev_tls == tls_mode and live_cert.is_file() and live_key.is_file():
        try:
            certificate(live_cert, live_key, address)
            return
        except (SystemExit, subprocess.CalledProcessError):
            pass
    for name in ("live", "next"):
        (TLS_DIR / name).unlink(missing_ok=True)
    shutil.rmtree(TLS_DIR / "pair-initial", ignore_errors=True)
    if tls_mode == "own":
        copy_pair(args.certificate, args.key, TLS_DIR / "pair-initial")
    else:
        ensure_dir(LETSENCRYPT_DIR, 0o700)
        ensure_dir(ACME_DIR, 0o755)
        server, thread = _serve_port_80(acme_dir=ACME_DIR)
        try:
            run(
                "docker",
                "run",
                "--rm",
                "--volume",
                f"{LETSENCRYPT_DIR}:/etc/letsencrypt",
                "--volume",
                f"{ACME_DIR}:/var/www/acme",
                CERTBOT_IMAGE,
                "certonly",
                "--webroot",
                "-w",
                "/var/www/acme",
                "-d",
                address,
                "--agree-tos",
                "--register-unsafely-without-email",
                "--non-interactive",
                "--keep-until-expiring",
            )
        finally:
            server.shutdown()
            server.server_close()
            thread.join(timeout=5)
        live_le = LETSENCRYPT_DIR / "live" / address
        copy_pair(live_le / "fullchain.pem", live_le / "privkey.pem", TLS_DIR / "pair-initial")
    atomic_symlink("pair-initial", TLS_DIR / "live")


def _install_self(tls_mode):
    INSTALLED_BIN.parent.mkdir(parents=True, exist_ok=True)
    atomic_copy(zipapp_path(), INSTALLED_BIN, mode=0o755)
    if tls_mode == "letsencrypt":
        atomic_write(SYSTEMD_DIR / "lorebay-server-renew.service", RENEW_SERVICE, mode=0o644)
        atomic_write(SYSTEMD_DIR / "lorebay-server-renew.timer", RENEW_TIMER, mode=0o644)
        run("systemctl", "daemon-reload")
        run("systemctl", "enable", "--now", "lorebay-server-renew.timer")


def run_setup(args):
    try:
        with lock(LOCK_FILE):
            return _run_setup_locked(args)
    except BlockingIOError:
        fail("Another lorebay-server setup is already running")


def _run_setup_locked(args):
    state = load_state()
    resuming = False
    prev_tls = None
    if state is not None:
        status = state.get("status")
        if status == "done":
            print(f"Lorebay is already set up in {ROOT_DIR}.")
            return 0
        if status != "started":
            fail(f"Unrecognized setup state in {STATE_FILE}")
        resuming = True
        prev_tls = state.get("tls")
    else:
        if (DATA_DIR / "lorebay.sqlite3").is_file():
            print(f"Lorebay is already set up in {ROOT_DIR}.")
            return 0
        if ROOT_DIR.exists() or ROOT_DIR.is_symlink():
            fail(f"An existing installation is at {ROOT_DIR}; refusing to touch it")
        for path in (
            Path("/etc/lorebay"),
            SYSTEMD_DIR / "lorebay.service",
            SYSTEMD_DIR / "lorebay-web.service",
        ):
            if path.exists() or path.is_symlink():
                fail(f"A native Lorebay installation exists at {path}; refusing to touch it")
        if _existing_compose_containers():
            fail("Existing containers for Compose project lorebay were found; refusing to touch them")

    if bool(args.certificate) != bool(args.key):
        fail("Supply both --certificate and --key, or neither for Let's Encrypt")
    if args.archives and not args.archives.is_dir():
        fail(f"Archives directory does not exist: {args.archives}")
    tls_mode = "own" if args.certificate else "letsencrypt"
    address = (
        _normalize_address(args.address)
        if args.address is not None
        else _prompt_value("Web address", "--address", state.get("address") if resuming else None, _normalize_address)
    )
    admin = (
        _validate_admin(args.admin)
        if args.admin is not None
        else _prompt_value("Your user name", "--admin", state.get("admin") if resuming else None, _validate_admin)
    )

    _check_host(tls_mode)
    if tls_mode == "own":
        for path in (args.certificate, args.key):
            if not path.is_file():
                fail(f"Required certificate input file is missing: {path}")
        try:
            certificate(args.certificate, args.key, address)
        except FileNotFoundError:
            fail("openssl is required to validate --certificate and --key")
        except subprocess.CalledProcessError:
            fail("Certificate or private key could not be validated by openssl")

    if not (resuming and _existing_compose_containers()):
        _check_ports_and_address(address)

    version_tag = f"v{zipapp_version()}"
    release_dir = RELEASES_DIR / version_tag
    with contextlib.ExitStack() as stack:
        archive_path = None
        if not (resuming and _is_complete_release(release_dir)):
            tmp = Path(stack.enter_context(tempfile.TemporaryDirectory(prefix="lorebay-server-")))
            fetch_release_files(("lorebay-deploy.tar.gz",), tmp, version_tag, archives=args.archives)
            archive_path = tmp / "lorebay-deploy.tar.gz"
            verify_dir = tmp / "verify"
            verify_dir.mkdir(mode=0o755)
            _extract_bundle(archive_path, verify_dir)

        ensure_dir(ROOT_DIR, 0o755)
        new_state = {"status": "started", "address": address, "admin": admin, "tls": tls_mode}
        save_state(new_state)
        ensure_dir(SERVER_DIR, 0o755)
        _write_env_file(address)
        release_dir = _install_release_dir(release_dir, archive_path)
    ensure_dir(SETTINGS_DIR, 0o755)
    config = json.loads((release_dir / "deploy/docker/lorebayd.json").read_text(encoding="utf-8"))
    config["server_admins"] = [{"name": admin, "username": admin}]
    atomic_write(SETTINGS_DIR / "lorebayd.json", json.dumps(config, indent=2) + "\n", mode=0o644)
    atomic_symlink(str(release_dir), RELEASE_LINK)
    created_data = not DATA_DIR.exists()
    DATA_DIR.mkdir(mode=0o700, exist_ok=True)
    os.chown(DATA_DIR, DOCKER_UID, DOCKER_UID)
    DATA_DIR.chmod(0o700)
    if created_data:
        sync_dir(DATA_DIR)
        sync_dir(SERVER_DIR)

    _install_certificate(args, address, resuming, prev_tls)
    _install_self(tls_mode)

    print("Starting Lorebay...", flush=True)
    run(*compose_command(new_state), "up", "-d", "--wait")
    verify_https(address)
    print(f"Lorebay is running at https://{address}.", flush=True)
    print_setup_link(new_state)
    new_state["status"] = "done"
    save_state(new_state)
    print("Open it to choose your password.", flush=True)
    return 0
