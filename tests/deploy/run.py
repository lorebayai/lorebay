import base64
import getpass
import hashlib
import json
import os
import re
import secrets
import shlex
import shutil
import signal
import socket
import ssl
import subprocess
import sys
import tarfile
import tempfile
import threading
import time
import uuid
from pathlib import Path

from artifacts import NATIVE_ARCHIVES, TARGET, WEB_ARCHIVE

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "deploy/common"))
from helpers import CONNECTION_LIMIT, without_comments


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
LABEL = "io.lorebay.deploy"
VERSION_PATTERN = r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-[0-9A-Za-z]+(?:[.-][0-9A-Za-z]+)*)?"
EXCLUDED_JOURNEYS = {
    "org-rename.test.ts",
    "rule-step-up.test.ts",
    # Excluded until databaseAccounts/own is gated for installed and Docker deploy targets.
    "sign-in-and-security.test.ts",
    "web-adapters.test.ts",
}
POOL_SIZE = 128
JOURNEY_SETTINGS = {
    "tasks": {
        "claim_lease": "10s",
        "quiet": "180s",
        "lapse": "180s",
        "advanced": {"quiet_early": "120s"},
    },
    "requests": {"remind_after": "180s"},
    "emails": {"advanced": {"digest_every": "60s"}},
    "agents": {
        "disconnect_unused_after": "600s",
        "advanced": {"flag_unused_after": "300s", "unused_app_after": "300s"},
    },
    "history": {"advanced": {"ended_sign_ins": "600s"}},
}


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


# nginx writes a request's access log line after it sends the response.
def wait_for_log(read, found):
    deadline = time.monotonic() + 2
    while True:
        logs = read()
        if found(logs) or time.monotonic() >= deadline:
            return logs
        time.sleep(0.1)


class Suite:
    def __init__(self):
        self.prefix = "lorebay-deploy-" + uuid.uuid4().hex[:12]
        self.data = Path("/srv") / self.prefix
        self.data_owned = False
        self.environment = dict(os.environ)
        self.secrets = []
        self.containers = []
        self.networks = []
        self.images = []
        self.compose_args = None
        self.compose_data = None
        self.compose_settings = None
        self.compose_users = None
        self.compose_healthy_at = None
        self.port = None
        self.stage = "configuration"
        self.password = secrets.token_urlsafe(24)
        self.usernames = [f"person-{index}" for index in range(1, POOL_SIZE + 1)]
        self.pool = list(self.usernames)
        self.secrets.append(self.password)
        self.domain = "deploy.lorebay.test"
        self.server_admins = [{"name": "Server admin", "username": "server-admin"}]
        self.results = ROOT / "target/deploy-results"
        if self.results.exists():
            shutil.rmtree(self.results)
        parent = Path("/tmp") / getpass.getuser() / "lorebay"
        self.created_parents = [p for p in (parent.parent, parent) if not p.exists()]
        parent.mkdir(parents=True, exist_ok=True)
        self.root = Path(tempfile.mkdtemp(prefix=self.prefix + "-", dir=parent))
        self.bundle = self.root / "bundle"
        self.release = self.root / "release"
        self.release.mkdir()
        self.origin = "https://" + self.domain

    def clean_text(self, value):
        for secret in self.secrets:
            value = value.replace(secret, "<redacted>")
        value = re.sub(r"eyJ[A-Za-z0-9_.-]+", "<access-token>", value)
        value = re.sub(r"\$argon2\S+", "<password-hash>", value)
        value = re.sub(r"((?:https?://[^/\s]+)?/[^\s?\"']+)\?[^\s\"']+", r"\1?<redacted>", value)
        return value

    def say(self, value):
        value = self.clean_text(value)
        print(value, flush=True)

    def run(self, *args, check=True, input=None, timeout=600, env=None):
        result = subprocess.run(
            [str(arg) for arg in args],
            input=input,
            text=True,
            capture_output=True,
            timeout=timeout,
            env=env or self.environment,
        )
        if check and result.returncode:
            raise RuntimeError(
                f"Command failed ({result.returncode}): {list(map(str, args[:5]))}\n{result.stdout}\n{result.stderr}"
            )
        return result

    def docker(self, *args, **kwargs):
        return self.run("docker", *args, **kwargs)

    def execute(self, name, *args, **kwargs):
        return self.docker("exec", "-i", name, *args, **kwargs)

    def copy(self, source, name, destination):
        self.docker("cp", source, f"{name}:{destination}")

    def container(self, suffix, image, *args, command=None):
        name = self.prefix + "-" + suffix
        self.containers.append(name)
        self.docker("run", "-d", "--name", name, "--label", f"{LABEL}={self.prefix}", *args, image, *(command or []))
        return name

    def network(self, suffix):
        name = self.prefix + "-" + suffix
        self.networks.append(name)
        self.docker("network", "create", "--label", f"{LABEL}={self.prefix}", name)
        return name

    def image_present(self, image):
        return self.docker("image", "inspect", image, check=False).returncode == 0

    def pull(self, image):
        if not self.image_present(image):
            self.images.append(image)
            self.docker("pull", image)

    def build(self, role, base=None):
        image = self.prefix + ":" + (base.replace(":", "-") if base else role)
        self.images.append(image)
        args = ["build", "--label", f"{LABEL}={self.prefix}", "-t", image, "-f", HERE / ("Dockerfile." + role)]
        context = ROOT if role == "client" else HERE
        if base:
            self.pull(base)
            args += ["--build-arg", "BASE=" + base]
        self.say("Building isolated " + image)
        self.docker(*args, context, timeout=1800)
        return image

    def compose(self, *args, **kwargs):
        return self.run(*self.compose_args, *args, **kwargs)

    def address(self, name, network):
        details = json.loads(self.docker("inspect", name).stdout)[0]
        return details["NetworkSettings"]["Networks"][network]["IPAddress"]

    def curl_https(self, path, *extra):
        return self.run(
            "curl",
            "--silent",
            "--show-error",
            "--noproxy",
            "*",
            "--max-time",
            "5",
            "--cacert",
            self.root / "authority.pem",
            "--resolve",
            f"{self.domain}:{self.port}:127.0.0.1",
            *extra,
            f"https://{self.domain}:{self.port}{path}",
            check=False,
            timeout=15,
        )

    def ready(self):
        for _ in range(120):
            result = self.curl_https("/readyz", "--fail")
            if result.returncode == 0:
                require(json.loads(result.stdout)["status"] == "ok", "Unexpected readiness response")
                return
            time.sleep(1)
        raise RuntimeError("HTTPS readiness did not arrive")

    def sign_in_ready(self):
        for _ in range(120):
            result = self.curl_https("/sign-in", "--output", "/dev/null", "--write-out", "%{http_code}")
            if result.returncode == 0 and result.stdout.strip() == "200":
                return
            time.sleep(1)
        raise RuntimeError("Sign-in page did not become ready")

    def choose_port(self):
        with socket.socket() as listener:
            listener.bind(("127.0.0.1", 0))
            self.port = listener.getsockname()[1]

    def fingerprint(self, authority=None):
        context = ssl.create_default_context(cafile=str(authority or self.root / "authority.pem"))
        with socket.create_connection(("127.0.0.1", self.port), timeout=10) as connection:
            with context.wrap_socket(connection, server_hostname=self.domain) as tls:
                return hashlib.sha256(tls.getpeercert(binary_form=True)).hexdigest()

    def release_files(self):
        self.stage = "release_files"
        self.local_files(ROOT / "target")
        self.verify_files()
        self.local_image()
        self.extract_archives()
        self.say("PASS release_files_pass_integrity_checks")

    def local_files(self, directory):
        archives = directory / "release-archives" / TARGET
        self.local_image_path = directory / "release-images" / TARGET / "image"
        for name in (*NATIVE_ARCHIVES, "lorebay-deploy.tar.gz", "lorebay-server", "SHA256SUMS"):
            shutil.copyfile(archives / name, self.release / name)
        self.version = None
        self.say("Local release: qualifying native build output " + TARGET)

    def verify_files(self):
        sums = {}
        for line in (self.release / "SHA256SUMS").read_text().splitlines():
            match = re.fullmatch(r"([a-fA-F0-9]{64}) [ *]([^/]+)", line)
            require(match is not None, "Malformed release checksum entry")
            digest, name = match.groups()
            require(name not in sums and name not in (".", ".."), "Duplicate or invalid release checksum entry")
            sums[name] = digest.lower()
        expected = set(NATIVE_ARCHIVES) | {"lorebay-deploy.tar.gz", "lorebay-server"}
        require(expected <= sums.keys(), "SHA256SUMS is missing required release files")
        for name in sorted(expected):
            with (self.release / name).open("rb") as stream:
                require(hashlib.file_digest(stream, "sha256").hexdigest() == sums[name], f"Checksum mismatch: {name}")

    def local_image(self):
        stored = self.local_image_path
        digest = (stored.parent / "digest.txt").read_text().strip()
        actual = "sha256:" + hashlib.sha256((stored / "manifest.json").read_bytes()).hexdigest()
        require(digest == actual, "Local image manifest does not match its recorded digest")
        before = set(self.docker("image", "ls", "-aq", "--no-trunc").stdout.split())
        local = self.prefix + ":local"
        self.images.append(local)
        self.run("skopeo", "copy", "--format", "v2s2", "dir:" + str(stored), "docker-daemon:" + local)
        self.server_image = json.loads(self.docker("image", "inspect", local).stdout)[0]["Id"]
        if self.server_image not in before:
            self.images.insert(len(self.images) - 1, self.server_image)
        self.say("PASS local_native_files_and_recorded_image_digest_match")

    def extract_archives(self):
        self.bundle.mkdir()
        with tarfile.open(self.release / "lorebay-deploy.tar.gz") as archive:
            archive.extractall(self.bundle, filter="data")
        for name in ("lorebay", "lorebayd"):
            destination = self.root / name
            destination.mkdir()
            with tarfile.open(self.release / f"{name}-{TARGET}.tar.gz") as archive:
                archive.extractall(destination, filter="data")
        (self.root / "lorebay/lorebay").chmod(0o755)
        cli_version = self.run(self.root / "lorebay/lorebay", "--version").stdout.strip()
        require(re.fullmatch("lorebay " + VERSION_PATTERN, cli_version), "Invalid CLI archive version")
        self.version = "v" + cli_version.split()[1]
        require(
            self.run(self.root / "lorebayd/lorebayd", "--version").stdout.strip() == "lorebayd " + self.version[1:],
            "Server archive version differs from target",
        )

    def sign_certificate(self, cert_name, key_file, domain):
        csr = self.root / f"{cert_name}.csr"
        ext = self.root / f"{cert_name}.ext"
        ext.write_text(
            "basicConstraints=critical,CA:FALSE\n"
            "keyUsage=critical,digitalSignature\n"
            "extendedKeyUsage=serverAuth\n"
            f"subjectAltName=DNS:{domain}\n"
        )
        try:
            self.run(
                "openssl",
                "req",
                "-new",
                "-newkey",
                "rsa:2048",
                "-nodes",
                "-subj",
                "/CN=" + domain,
                "-keyout",
                self.root / key_file,
                "-out",
                csr,
            )
            self.run(
                "openssl",
                "x509",
                "-req",
                "-in",
                csr,
                "-CA",
                self.root / "authority.pem",
                "-CAkey",
                self.root / "authority.key",
                "-CAcreateserial",
                "-days",
                "1",
                "-extfile",
                ext,
                "-out",
                self.root / f"{cert_name}.pem",
            )
        finally:
            csr.unlink(missing_ok=True)
            ext.unlink(missing_ok=True)
            (self.root / "authority.srl").unlink(missing_ok=True)

    def prepare(self):
        self.stage = "environment"
        self.client_image = self.build("client")
        self.server_images = {base: self.build("server", base) for base in ("debian:12", "ubuntu:26.04")}
        self.run("sudo", "-n", "mkdir", "-m", "0755", self.data)
        self.data_owned = True
        password_hash = self.run(
            self.root / "lorebayd/lorebayd", "hash-password", input=self.password + "\n"
        ).stdout.strip()
        self.secrets.append(password_hash)
        users = [
            {"username": username, "password_hash": password_hash}
            for username in (*self.usernames, "server-admin")
        ]
        (self.root / "users.yaml").write_text(json.dumps(users))
        (self.root / "users.yaml").chmod(0o600)
        self.run(
            "openssl",
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-days",
            "1",
            "-subj",
            "/CN=Lorebay Deployment Authority",
            "-addext",
            "basicConstraints=critical,CA:TRUE",
            "-addext",
            "keyUsage=critical,keyCertSign",
            "-addext",
            "subjectKeyIdentifier=hash",
            "-keyout",
            self.root / "authority.key",
            "-out",
            self.root / "authority.pem",
        )
        self.sign_certificate("leaf", "key.pem", self.domain)
        (self.root / "certificate.pem").write_text(
            (self.root / "leaf.pem").read_text() + (self.root / "authority.pem").read_text()
        )
        (self.root / "leaf.pem").unlink()
        self.sign_certificate("replacement", "replacement.key", self.domain)
        self.run(
            "openssl",
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-days",
            "1",
            "-subj",
            "/CN=other.example.com",
            "-addext",
            "subjectAltName=DNS:other.example.com",
            "-keyout",
            self.root / "other.key",
            "-out",
            self.root / "other.pem",
        )
        for name in (
            "authority.pem", "certificate.pem", "key.pem", "replacement.pem", "replacement.key",
            "other.pem", "other.key",
        ):
            (self.root / name).chmod(0o600)
        self.say("PASS isolated_environment_built " + self.prefix)

    def client(self, suffix, network, server):
        address = self.address(server, network)
        return self.container(
            suffix,
            self.client_image,
            "--network",
            network,
            "--add-host",
            f"{self.domain}:{address}",
            "--mount",
            f"type=bind,source={self.root / 'authority.pem'},target=/inputs/authority.pem,readonly",
            "--mount",
            f"type=bind,source={self.root / 'lorebay/lorebay'},target=/usr/local/bin/lorebay,readonly",
        )

    def clients(self, network, server):
        self.client_network, self.client_server = network, server
        clients = [self.client(f"{self.method}-client-{index}", network, server) for index in range(2)]
        for name in clients:
            self.execute(name, "mkdir", "-p", "/work")
            self.copy(HERE / "fixtures.py", name, "/fixtures.py")
        self.client_a, self.client_b = clients
        require(self.address(clients[0], network) != self.address(clients[1], network), "Clients share an address")

    def drive(self, operation, client=None, **options):
        settings = {"operation": operation, "origin": self.origin} | options
        result = self.execute(client or self.client_a, "python3", "-B", "/driver.py", input=json.dumps(settings))
        self.say(result.stdout.strip())
        return result.stdout

    def while_holding(self, operation, client, action, **options):
        settings = {"operation": operation, "origin": self.origin} | options
        self.execute(client, "rm", "-f", "/work/held", "/work/release")
        process = subprocess.Popen(
            ["docker", "exec", "-i", client, "python3", "-B", "/driver.py"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            env=self.environment,
        )
        assert process.stdin is not None
        try:
            process.stdin.write(json.dumps(settings))
            process.stdin.close()
            process.stdin = None
            deadline = time.monotonic() + 30
            while self.execute(client, "test", "-f", "/work/held", check=False).returncode != 0:
                if process.poll() is not None:
                    stdout, stderr = process.communicate(timeout=5)
                    raise RuntimeError(f"{operation} fixture exited early ({process.returncode}): {stdout}\n{stderr}")
                require(time.monotonic() < deadline, f"{operation} fixture did not reach held state")
                time.sleep(0.1)
            action()
            self.execute(client, "touch", "/work/release")
            stdout, stderr = process.communicate(timeout=30)
            require(process.returncode == 0, f"{operation} check failed: {stdout}\n{stderr}")
        finally:
            if process.poll() is None:
                process.kill()
                process.communicate(timeout=10)
            self.execute(client, "rm", "-f", "/work/held", "/work/release", check=False)

    def upstream_established(self):
        table = self.execute(self.nginx, "cat", "/proc/net/tcp").stdout.splitlines()[1:]
        return sum(
            1
            for line in table
            if len(fields := line.split()) >= 4 and fields[2].endswith(":1F90") and fields[3] == "01"
        )

    def nginx_policy_checks(self):
        self.stage = self.method + ": nginx policy"
        rendered = without_comments(self.execute(self.nginx, "nginx", "-T").stdout)
        has_limit_conn = re.search(r"^\s*limit_conn\b", rendered, re.M) is not None
        if self.method == "compose":
            require(not has_limit_conn, "Compose nginx configuration must not set limit_conn")
            self.say("PASS compose_omits_limit_conn")
            return
        require(has_limit_conn, "Native nginx configuration is missing limit_conn")
        path = "/etc/nginx/conf.d/lorebay.conf"
        original = self.execute(self.nginx, "cat", path).stdout
        limited = original.replace(f"limit_conn lorebay_connections {CONNECTION_LIMIT};",
                                   "limit_conn lorebay_connections 5;")
        require(limited != original, "Native caller limit is missing")
        try:
            self.execute(self.nginx, "sh", "-c", 'printf "%s" "$1" > "$2"', "sh", limited, path)
            self.execute(self.nginx, "systemctl", "restart", "nginx")
            self.while_holding("conn_hold", self.client_b,
                               lambda: self.drive("readyz_check", client=self.client_a), limit=5)
        finally:
            self.execute(self.nginx, "sh", "-c", 'printf "%s" "$1" > "$2"', "sh", original, path)
            self.execute(self.nginx, "systemctl", "restart", "nginx")
        self.say("PASS native_limit_conn_refuses_excess_and_serves_other_caller limit=5")

    def upload_mode_checks(self):
        self.stage = self.method + ": upload modes"
        if self.method == "compose":
            data = self.compose_data
            owner, mode_format = "65532:65532", "%u:%g %a"

            def run(*args):
                return self.run("sudo", "-n", *args)
        else:
            data = Path("/srv/data")
            owner, mode_format = "lorebay:lorebay", "%U:%G %a"

            def run(*args):
                return self.execute(self.native, *args)

        directories = run("stat", "-c", mode_format, data / "blobs").stdout.splitlines()
        require(
            directories == [f"{owner} 700"],
            f"Upload directory modes are not private: {directories}",
        )
        modes = run(
            "find", data / "blobs", "-type", "d", "-exec", "stat", "-c", mode_format, "{}", "+"
        ).stdout.splitlines()
        require(all(line == f"{owner} 700" for line in modes), f"Blob directory modes are not private: {modes}")
        self.say("PASS upload_directories_have_private_modes " + self.method)
        non_files = run("find", data / "blobs", "!", "-type", "f", "!", "-type", "d").stdout.splitlines()
        require(not non_files, f"Unexpected non-regular entry in blobs: {non_files}")
        files = run(
            "find", data / "blobs", "-type", "f", "-exec", "stat", "-c", mode_format, "{}", "+"
        ).stdout.splitlines()
        require(
            bool(files) and all(line == f"{owner} 600" for line in files),
            f"Stored file modes are not private: {files}",
        )
        self.say("PASS blobs_have_private_modes " + self.method)

    def edge_checks(self):
        self.nginx_policy_checks()
        self.stage = self.method + ": per-caller limits"
        first = json.loads(self.drive("rate", client=self.client_b, attempts=25, valid=False))
        second = json.loads(self.drive("rate", attempts=1, valid=True))
        require(429 in first and second == [200], "Rate limits do not separate callers")
        self.say("PASS per_caller_limits_refuse_one_client_and_accept_another")

        self.stage = self.method + ": edge refusals and access logs"
        self.drive("wrong_host_file")
        self.drive("preview_refusal")
        if self.method == "compose":
            remaining = 10 - (time.monotonic() - self.compose_healthy_at)
            if remaining > 0:
                time.sleep(remaining)
            loopback_readyz = re.compile(r'^(?:127\.\d+\.\d+\.\d+|::1)\s+-\s+[^\n]*"GET /readyz HTTP/', re.M)

            def readyz_lines(text):
                return [line for line in text.splitlines() if re.search(r'"GET /readyz HTTP/1\.1" 200\b', line)]

            before_logs = self.docker("logs", self.nginx).stdout
            require(not loopback_readyz.search(before_logs), "Compose access log recorded loopback GET /readyz")
            before_readyz = readyz_lines(before_logs)
            self.drive("readyz_check", client=self.client_a)
            logs = wait_for_log(
                lambda: self.docker("logs", self.nginx).stdout,
                lambda text: len(readyz_lines(text)) > len(before_readyz),
            )
            after_readyz = readyz_lines(logs)
            require(not loopback_readyz.search(logs), "Compose access log recorded loopback GET /readyz")
            client_ip = self.address(self.client_a, self.compose_network)
            added = after_readyz[len(before_readyz):]
            require(
                len(added) == 1 and added[0].startswith(client_ip + " "),
                f"Expected one client GET /readyz log line from {client_ip}: {added}",
            )
            self.say("PASS compose_access_log_omits_loopback_readyz_and_logs_client_readyz")
        else:
            logs = self.execute(self.native, "cat", "/var/log/nginx/access.log").stdout
        require('"GET /previews/{token}/display HTTP/1.1"' in logs, "Preview access log missing")
        require("preview-token-marker" not in logs, "Preview token leaked into access log")
        require("wrong-host-marker" not in logs, "Wrong-host query leaked into access log")
        self.say("PASS access_log_omits_preview_tokens " + self.method)

        self.stage = self.method + ": slow body"
        before = self.upstream_established()

        def verify_no_upstream():
            time.sleep(0.5)
            samples = [self.upstream_established() for _ in range(2)]
            require(
                min(samples) <= before,
                f"Slow requests opened extra upstream connections: before={before} samples={samples}",
            )

        self.while_holding("slow_body", self.client_a, verify_no_upstream)
        self.say("PASS slow_body_buffered_without_upstream_connection")

    def write_pool(self, container):
        payload = json.dumps({"password": self.password, "usernames": self.pool})
        self.execute(
            container,
            "sh",
            "-c",
            "mkdir -p /pool/claims && cat > /pool/pool.json && chmod 0600 /pool/pool.json",
            input=payload,
        )

    def consume_claims(self, container):
        claimed = set(self.execute(container, "ls", "-1", "/pool/claims").stdout.splitlines())
        self.pool = [name for name in self.pool if name not in claimed]

    def save_test_results(self, client, name):
        check = self.execute(
            client,
            "sh",
            "-c",
            'test -d /repo/tests/e2e/test-results && [ -n "$(ls -A /repo/tests/e2e/test-results)" ]',
            check=False,
        )
        if check.returncode != 0:
            return
        destination = self.results / self.method / name
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.rmtree(destination, ignore_errors=True)
        result = self.docker("cp", f"{client}:/repo/tests/e2e/test-results", destination, check=False)
        if result.returncode == 0:
            self.say(f"Saved failed test results to {destination.relative_to(ROOT)}")
        else:
            self.say(f"Failed to copy test results from {client}: {result.stderr.strip()}")

    def run_playwright(self, client, project, spec, extra_env=None):
        env_args = [part for k, v in (extra_env or {}).items() for part in ("-e", f"{k}={v}")]
        try:
            result = self.docker(
                "exec",
                "-i",
                *env_args,
                client,
                "pnpm",
                "--filter",
                "@lorebay/e2e",
                "exec",
                "playwright",
                "test",
                "--config",
                "installed.config.ts",
                f"--project={project}",
                spec,
                timeout=600,
            )
        except Exception:
            try:
                self.save_test_results(client, Path(spec).name)
            except Exception as error:
                self.say(f"Failed to save test results from {client}: {error}")
            raise
        self.say(result.stdout.strip())
        self.consume_claims(client)

    def journey_checks(self):
        journeys_dir = HERE.parent / "e2e/src/journeys"
        all_files = {p.name for p in journeys_dir.glob("*.test.ts")}
        files = sorted(all_files - EXCLUDED_JOURNEYS)
        require(bool(files) and EXCLUDED_JOURNEYS <= all_files, "Unexpected journey file set")
        seen_ips = {self.address(c, self.client_network) for c in (self.client_a, self.client_b)}
        journey_clients = []
        try:
            for index, filename in enumerate(files):
                self.stage = f"{self.method}: journey {filename}"
                client = self.client(f"{self.method}-journey-{index}", self.client_network, self.client_server)
                journey_clients.append(client)
                ip = self.address(client, self.client_network)
                require(bool(ip) and ip not in seen_ips, "Journey containers reused an address")
                seen_ips.add(ip)
                self.write_pool(client)
                self.run_playwright(client, "core", "src/journeys/" + filename)
                self.execute(client, "rm", "-rf", "/pool")
        finally:
            for client in journey_clients:
                self.docker("rm", "-f", "-v", client, check=False)
                if client in self.containers:
                    self.containers.remove(client)
        self.say(f"PASS all_{len(files)}_journeys " + self.method)

    def large_file_check(self):
        self.stage = self.method + ": large file"
        directories = (
            ["/var/lib/nginx/body", "/var/lib/nginx/proxy"]
            if self.method != "compose"
            else ["/var/cache/nginx/client_temp", "/var/cache/nginx/proxy_temp"]
        )

        def sizes():
            output = self.execute(self.nginx, "du", "-sb", *directories).stdout
            return [int(line.split()[0]) for line in output.splitlines()]

        baseline = sizes()
        samples = []
        errors = []
        stop = threading.Event()

        def sample():
            while not stop.is_set():
                try:
                    samples.append(sizes())
                except Exception as error:
                    errors.append(error)
                    break
                stop.wait(0.1)

        self.write_pool(self.client_a)
        thread = threading.Thread(target=sample)
        thread.start()
        try:
            self.run_playwright(self.client_a, "host", "src/installed/install.test.ts")
        finally:
            stop.set()
            thread.join(timeout=30)
            self.execute(self.client_a, "rm", "-rf", "/pool", check=False)
        require(not thread.is_alive() and not errors and bool(samples), "nginx sampling failed")
        samples.append(sizes())
        require(
            all(all(size <= before for size, before in zip(row, baseline)) for row in samples),
            "nginx temporary storage grew",
        )
        maximum = [max(row[i] for row in samples) for i in range(len(baseline))]
        self.say(
            f"PASS nginx_streams_without_temporary_growth baseline={baseline} maximum={maximum} samples={len(samples)}"
        )

    def upload_log_checks(self):
        self.stage = self.method + ": upload access logs"
        if self.method == "compose":
            logs = self.docker("logs", self.nginx).stdout
        else:
            logs = self.execute(self.native, "cat", "/var/log/nginx/access.log").stdout
        require(
            re.search(
                r'"POST /api/v1/namespaces/[^"?\s]+/spaces/[^"?\s]+/files/[^"?\s]+'
                r'/upload HTTP/1\.1" (200|201)\b',
                logs,
            ) is not None,
            "Upload access log missing",
        )
        require(
            re.search(
                r'"GET /api/v1/namespaces/[^"?\s]+/spaces/[^"?\s]+/files/[^"?\s]+'
                r'/content HTTP/1\.1" 200\b',
                logs,
            ) is not None,
            "Download access log missing",
        )
        require(
            all(marker not in logs for marker in (
                "store=", "offset=", "sent=", "wrong-host-marker", "Bearer ", "Authorization"
            )),
            "Upload query or Authorization value leaked into access log",
        )
        self.say("PASS access_log_omits_query_strings " + self.method)

    def signed_in_checks(self):
        self.pool = list(self.usernames)
        self.journey_checks()
        self.large_file_check()
        self.upload_mode_checks()
        self.upload_log_checks()
        self.stage = self.method + ": body cap"
        self.drive("body_cap")

    def diagnostics(self):
        for name in self.containers:
            if self.docker("container", "inspect", name, check=False).returncode == 0:
                output = self.docker("logs", "--tail", "30", name, check=False)
                self.say(f"Diagnostics {name}:\n{output.stdout}\n{output.stderr}")
        if hasattr(self, "native"):
            result = self.execute(
                self.native, "journalctl", "-u", "lorebay", "-u", "lorebay-web", "-n", "30", "--no-pager", check=False
            )
            self.say(result.stdout)
        if self.compose_args:
            result = self.compose("logs", "--no-color", "--tail", "30", check=False)
            self.say(f"Compose diagnostics:\n{result.stdout}\n{result.stderr}")

    def audit(self, files=False):
        private = [self.password.encode()]

        def check_log(raw, message):
            require(not any(secret.encode() in raw for secret in self.secrets), message)
            require(re.search(rb"eyJ[A-Za-z0-9_.-]{20,}", raw) is None, message)

        for name in self.containers:
            if self.docker("container", "inspect", name, check=False).returncode:
                continue
            logs = self.docker("logs", name, check=False)
            raw = (logs.stdout + logs.stderr).encode()
            check_log(raw, "Credential found in container logs: " + name)
        if hasattr(self, "native"):
            raw = self.execute(
                self.native, "journalctl", "-u", "lorebay", "-u", "lorebay-web", "--no-pager", check=False
            ).stdout.encode()
            check_log(raw, "Credential found in service journal")
        if self.compose_args:
            logs = self.compose("logs", "--no-color", check=False)
            require(logs.returncode == 0, "Cannot inspect Compose service logs")
            raw = (logs.stdout + logs.stderr).encode()
            check_log(raw, "Credential found in Compose logs")
        if files:
            overlap = max(map(len, private))
            for path in self.root.rglob("*"):
                if not path.is_file() or path.is_symlink():
                    continue
                with path.open("rb") as stream:
                    previous = b""
                    while chunk := stream.read(1024 * 1024):
                        raw = previous + chunk
                        require(not any(secret in raw for secret in private), "Credential stored in a suite file")
                        previous = raw[-overlap:]
        self.say("PASS logs_contain_no_test_password")

    def cleanup(self):
        failures = []
        if self.compose_args:
            result = self.compose("down", "--volumes", "--remove-orphans", check=False)
            if result.returncode:
                failures.append("Compose down: " + result.stderr)
        for name in reversed(self.containers):
            self.docker("rm", "-f", "-v", name, check=False)
        for name in reversed(self.networks):
            self.docker("network", "rm", name, check=False)
        for image in reversed(self.images):
            self.docker("image", "rm", image, check=False)
        if self.data_owned and self.data.exists():
            self.run("sudo", "-n", "rm", "-rf", "--", self.data)
        shutil.rmtree(self.root)
        for path in reversed(self.created_parents):
            if path.exists() and not any(path.iterdir()):
                path.rmdir()
        remaining = {}
        for kind in ("container", "network", "volume", "image"):
            result = self.docker(kind, "ls", "-q", "--filter", f"label={LABEL}={self.prefix}")
            remaining[kind] = result.stdout.split()
        remaining["images"] = [image for image in self.images if self.image_present(image)]
        remaining["paths"] = [str(path) for path in (self.root, self.data) if path.exists()]
        self.say("Cleanup listing: " + json.dumps(remaining, sort_keys=True))
        require(not failures and not any(remaining.values()), "Cleanup incomplete: " + "; ".join(failures))
        self.say("PASS cleanup_leaves_no_owned_resource")

    def install_command(self, **changes):
        options = {
            "version": self.version,
            "domain": self.domain,
            "users": "/srv/inputs/users.yaml",
            "certificate": "/srv/inputs/certificate.pem",
            "key": "/srv/inputs/key.pem",
            "data": "/srv/data",
            "archives": "/srv/archives",
            "org-slug": "journeys",
            "org-name": "Journeys",
            "admin": "server-admin",
        } | changes
        return [
            "python3",
            "-B",
            "/srv/bundle/deploy/native/install.py",
            "install",
            *(part for key, value in options.items() for part in ("--" + key, str(value))),
        ]

    def native_snapshot(self, name, exclude_db=False):
        args = [
            "python3",
            "-B",
            "/srv/fixtures.py",
            "snapshot",
            "--data",
            "/srv/data",
            "/etc/lorebay",
            "/opt/lorebay",
            "/etc/nginx/lorebay-tls",
            "/etc/systemd/system/lorebay.service",
            "/etc/systemd/system/lorebay-web.service",
            "/etc/nginx/conf.d",
            "/srv/data",
        ]
        if exclude_db:
            args.append("--exclude-db")
        return json.loads(self.execute(name, *args).stdout)

    def refusal(self, name, message, exclude_db=False, **changes):
        before = self.native_snapshot(name, exclude_db=exclude_db)
        result = self.execute(name, *self.install_command(**changes), check=False)
        require(
            result.returncode != 0 and message in result.stdout + result.stderr,
            "Installer did not refuse correctly: " + result.stdout + result.stderr,
        )
        after = self.native_snapshot(name, exclude_db=exclude_db)
        changed = sorted(k for k in before.keys() | after.keys() if before.get(k) != after.get(k))
        require(not changed, "Refused install changed managed state: " + ", ".join(changed))
        self.say("PASS native_install_refuses " + message)

    def native_inputs(self, name):
        self.execute(name, "mkdir", "-p", "/srv/inputs", "/srv/archives", "/srv/bundle")
        self.copy(str(self.bundle) + "/.", name, "/srv/bundle/")
        self.copy(HERE / "fixtures.py", name, "/srv/fixtures.py")
        for filename in ("SHA256SUMS", f"lorebayd-{TARGET}.tar.gz", WEB_ARCHIVE):
            self.copy(self.release / filename, name, "/srv/archives/" + filename)
        for key, filename in (
            ("certificate.pem", "certificate.pem"),
            ("key.pem", "key.pem"),
            ("authority.pem", "authority.pem"),
            ("users.yaml", "users.yaml"),
            ("replacement.pem", "replacement.pem"),
            ("replacement.key", "replacement.key"),
            ("other.pem", "other.pem"),
            ("other.key", "other.key"),
        ):
            self.copy(self.root / key, name, "/srv/inputs/" + filename)
        self.execute(name, "chown", "-R", "root:root", "/srv/inputs", "/srv/archives", "/srv/bundle")
        self.execute(name, "chmod", "0700", "/srv/inputs")
        self.execute(
            name,
            "sh",
            "-c",
            "chmod 0600 /srv/inputs/*; chmod 0644 /srv/archives/*; chmod 0755 /srv/archives /srv/bundle",
        )

    def native_checks(self, base):
        self.method = "native-" + base.split(":")[0]
        self.stage = self.method + ": install"
        self.say("BEGIN " + self.stage)
        network, name = self.native_start(base)
        self.native_refusals(name)
        if base == "debian:12":
            self.native_interrupted_install(name)
        self.native_install(name, base)
        self.execute(
            name,
            "python3",
            "-c",
            (
                "import json, sys; from pathlib import Path; "
                "p = Path('/etc/lorebay/lorebayd.json'); "
                "c = json.loads(p.read_text()); "
                "c.update(json.loads(sys.argv[1])); "
                "p.write_text(json.dumps(c, indent=2) + '\\n')"
            ),
            json.dumps(JOURNEY_SETTINGS),
        )
        self.execute(
            name,
            "python3",
            "-c",
            "with open('/etc/lorebay/web.env', 'a') as f: f.write('WEB__FORMS__DECISION_PRESS_DELAY=0ms\\n')",
        )
        self.execute(name, "systemctl", "restart", "lorebay", "lorebay-web")
        self.ready()
        self.sign_in_ready()
        self.clients(network, name)
        self.edge_checks()
        self.signed_in_checks()
        self.certificate_checks()
        self.native_persistence(name)
        config = json.loads(self.execute(name, "cat", "/etc/lorebay/lorebayd.json").stdout)
        self.secrets.append(config["previews"]["grant_key"])
        require(
            re.fullmatch(r"[0-9a-f]{64}", config["identity"]["hash_key"]) is not None
            and re.fullmatch(r"[0-9a-f]{64}", config["previews"]["grant_key"]) is not None
            and config["http"]["trusted_proxies"] == ["127.0.0.1/32"]
            and self.execute(name, "stat", "-c", "%U:%G %a", "/etc/lorebay/lorebayd.json").stdout.strip()
            == "root:lorebay 640"
            and self.execute(name, "stat", "-c", "%U:%G %a", "/etc/lorebay/web.env").stdout.strip()
            == "root:root 600",
            "Native config must have private hash and preview grant keys and trust loopback nginx",
        )
        self.say("PASS native_config_preserves_private_hash_key_and_trusted_proxy")
        self.native_removal(name, base)

    def native_start(self, base):
        network = self.network(self.method)
        self.choose_port()
        name = self.container(
            self.method,
            self.server_images[base],
            "--network",
            network,
            "--privileged",
            "--cgroupns=private",
            "--security-opt",
            "label=disable",
            "--tmpfs",
            "/run",
            "--tmpfs",
            "/run/lock",
            "--tmpfs",
            "/tmp:exec",
            "--add-host",
            f"{self.domain}:127.0.0.1",
            "-p",
            f"127.0.0.1:{self.port}:443",
        )
        self.native = self.nginx = name
        for _ in range(60):
            status = self.execute(name, "systemctl", "is-system-running", check=False).stdout.strip()
            if status in ("running", "degraded"):
                break
            time.sleep(1)
        require(status in ("running", "degraded"), "systemd did not boot")
        self.native_inputs(name)
        if base == "debian:12":
            self.execute(name, "apt-get", "update")
            self.execute(name, "apt-get", "install", "-y", "--no-upgrade", "nginx")
            other = (
                "server { listen 443 ssl; listen [::]:443 ssl; server_name other.example.com; "
                "ssl_certificate /srv/inputs/other.pem; ssl_certificate_key /srv/inputs/other.key; "
                "location / { return 200 'other site'; } }\n"
            )
            self.execute(name, "sh", "-c", "cat > /etc/nginx/conf.d/other.conf", input=other)
            self.execute(name, "systemctl", "restart", "nginx")
        return network, name

    def native_refusals(self, name):
        self.refusal(name, "Required input file is missing", users="/srv/inputs/missing.yaml")
        self.refusal(name, "outside /tmp and /var/tmp", data="/tmp/refused-data")
        self.execute(name, "mkdir", "-m", "0777", "/srv/open")
        self.refusal(name, "parent must be owned by root and not writable", data="/srv/open/data")
        self.execute(name, "sh", "-c", "mkdir -p /srv/other-data && touch /srv/other-data/existing")
        self.refusal(name, "Data directory is not empty", data="/srv/other-data")
        self.execute(name, "cp", "-a", "/srv/archives", "/srv/tampered")
        self.execute(
            name, "python3", "-B", "/srv/fixtures.py", "tamper", "/srv/tampered/SHA256SUMS", f"lorebayd-{TARGET}.tar.gz"
        )
        self.refusal(name, "checksum mismatch or missing archive entry", archives="/srv/tampered")
        self.execute(name, "cp", "-a", "/srv/archives", "/srv/bad-web")
        self.execute(
            name,
            "python3",
            "-c",
            (
                "import hashlib, io, tarfile; from pathlib import Path; "
                "d = Path('/srv/bad-web'); p = d / '" + WEB_ARCHIVE + "'; "
                "t = tarfile.open(p, 'w:gz'); "
                "i = tarfile.TarInfo('web/apps/app/server.js'); i.mode = 0o4755; i.size = 0; "
                "t.addfile(i, io.BytesIO(b'')); t.close(); "
                "h = hashlib.sha256(p.read_bytes()).hexdigest(); s = d / 'SHA256SUMS'; "
                "s.write_text('\\n'.join(f'{h}  " + WEB_ARCHIVE + "' "
                "if l.endswith('  " + WEB_ARCHIVE + "') else l for l in s.read_text().splitlines()) + '\\n')"
            ),
        )
        self.refusal(name, "Web release archive", archives="/srv/bad-web")
        self.execute(
            name,
            "python3",
            "-c",
            (
                "import hashlib, io, tarfile; from pathlib import Path; "
                "d = Path('/srv/bad-web'); p = d / '" + WEB_ARCHIVE + "'; "
                "t = tarfile.open(p, 'w:gz'); "
                "i = tarfile.TarInfo('web/apps/app/server.js'); i.mode = 0o644; i.size = 0; "
                "t.addfile(i, io.BytesIO(b'')); t.close(); "
                "h = hashlib.sha256(p.read_bytes()).hexdigest(); s = d / 'SHA256SUMS'; "
                "s.write_text('\\n'.join(f'{h}  " + WEB_ARCHIVE + "' "
                "if l.endswith('  " + WEB_ARCHIVE + "') else l for l in s.read_text().splitlines()) + '\\n')"
            ),
        )
        self.refusal(name, "Web release archive must contain THIRD-PARTY-NOTICES-WEB.txt", archives="/srv/bad-web")
        self.execute(name, "mv", "/usr/local/bin/node", "/usr/local/bin/node.real")
        try:
            cases = (
                ("", "Node.js 26 is required; install it for all users"),
                (
                    "printf '#!/bin/sh\\necho v18.20.4\\n' > /usr/local/bin/node && chmod 0755 /usr/local/bin/node",
                    "Node.js 26 is required; /usr/local/bin/node is v18.20.4",
                ),
                (
                    "printf '#!/bin/sh\\necho v27.0.0\\n' > /usr/local/bin/node && chmod 0755 /usr/local/bin/node",
                    "Node.js 26 is required; /usr/local/bin/node is v27.0.0",
                ),
                (
                    "rm -f /usr/local/bin/node && mkdir -m 0700 /root/private-node "
                    "&& cp -p /usr/local/bin/node.real /root/private-node/node "
                    "&& chmod 0755 /root/private-node/node "
                    "&& ln -s /root/private-node/node /usr/local/bin/node",
                    "An unprivileged user cannot run /usr/local/bin/node:",
                ),
                (
                    "rm -f /usr/local/bin/node && mkdir -m 0755 /tmp/node-test "
                    "&& cp -p /usr/local/bin/node.real /tmp/node-test/node "
                    "&& chmod 0755 /tmp/node-test/node "
                    "&& ln -s /tmp/node-test/node /usr/local/bin/node",
                    "Node.js executable and its ancestors must be owned by root and not writable by group or others:",
                ),
                (
                    "ln -s /usr/local/bin/node.real /tmp/node-test/hop "
                    "&& ln -sfn /tmp/node-test/hop /usr/local/bin/node",
                    "Node.js executable and its ancestors must be owned by root and not writable by group or others:",
                ),
            )
            for setup, message in cases:
                if setup:
                    self.execute(name, "sh", "-c", setup)
                self.refusal(name, message)
        finally:
            self.execute(
                name,
                "sh",
                "-c",
                "rm -rf /root/private-node /tmp/node-test && mv -f /usr/local/bin/node.real /usr/local/bin/node",
                check=False,
            )

    def native_interrupted_install(self, name):
        before = self.native_snapshot(name)
        # The first curl runs after the services start, so the signals always land mid-install.
        # Two are sent because a second signal must not end the rollback.
        wrapper = '#!/bin/sh\nrm "$0"\nkill -HUP "$PPID"\nkill -HUP "$PPID"\nexec sleep 30\n'
        setup = "mkdir /tmp/interrupt-bin && cat > /tmp/interrupt-bin/curl && chmod 0755 /tmp/interrupt-bin/curl"
        self.execute(name, "sh", "-c", setup, input=wrapper)
        try:
            script = "PATH=/tmp/interrupt-bin:$PATH exec " + shlex.join(self.install_command())
            result = self.execute(name, "sh", "-c", script, check=False)
            fired = self.execute(name, "test", "!", "-e", "/tmp/interrupt-bin/curl", check=False).returncode == 0
        finally:
            self.execute(name, "rm", "-rf", "/tmp/interrupt-bin", check=False)
        require(
            result.returncode == 129 and fired,
            f"Interrupted install exited {result.returncode}: {result.stdout}{result.stderr}",
        )
        after = self.native_snapshot(name)
        changed = sorted(k for k in before.keys() | after.keys() if before.get(k) != after.get(k))
        require(not changed, "Interrupted install changed host state: " + ", ".join(changed))
        self.say("PASS native_install_rolls_back_on_sighup")

    def native_install(self, name, base):
        installed = self.execute(name, *self.install_command())
        self.say(installed.stdout.strip())
        self.ready()
        request = '"GET /readyz HTTP/1.1" 200'
        access = wait_for_log(
            lambda: self.execute(name, "cat", "/var/log/nginx/access.log").stdout,
            lambda text: request in text,
        )
        require(request in access, "Native client request is missing from the access log")
        self.say("PASS native_logs_client_requests " + base)
        require(
            "nothing changed" in self.execute(name, *self.install_command()).stdout,
            "Identical install was not idempotent",
        )
        self.refusal(name, "Another version is installed", exclude_db=True, version="v0.0.0")
        require(
            self.execute(name, "stat", "-c", "%U:%G %a", "/srv/data").stdout.strip() == "lorebay:lorebay 700",
            "Native data ownership is not private",
        )
        require(
            self.execute(name, "stat", "-c", "%a", "/srv/data/lorebay.sqlite3").stdout.strip() == "600",
            "Native database mode is not private",
        )
        listeners = self.execute(name, "ss", "-ltn").stdout.splitlines()[1:]
        app = [
            address
            for line in listeners
            if len(fields := line.split()) >= 4
            and (address := fields[3]).rsplit(":", 1)[-1] in {"8080", "8081", "8082", "8083"}
        ]
        require(
            len(app) == 4 and set(app) == {
                "127.0.0.1:8080", "127.0.0.1:8081", "127.0.0.1:8082", "127.0.0.1:8083",
            },
            f"Native services must bind four loopback listeners: {app}",
        )
        require(
            self.execute(name, "test", "-f", "/opt/lorebay/THIRD-PARTY-NOTICES-WEB.txt", check=False).returncode == 0,
            "Native install must install THIRD-PARTY-NOTICES-WEB.txt",
        )
        self.docker("run", "--rm", "--entrypoint", "test", self.server_image,
                    "-s", "/usr/share/doc/lorebayd/THIRD-PARTY-NOTICES-WEB.txt")
        self.say("PASS native_install_serves_https_with_private_modes_and_loopback_listener " + base)

    def native_persistence(self, name):
        self.stage = self.method + ": persistence"
        self.execute(name, "systemctl", "restart", "lorebay", "lorebay-web")
        self.ready()
        self.sign_in_ready()
        journal = self.execute(name, "journalctl", "-u", "lorebay-web", "--no-pager").stdout
        require("Failed with result" not in journal, "lorebay-web did not stop cleanly")
        self.drive("persist")
        self.docker("restart", name)
        self.ready()
        self.sign_in_ready()
        address = self.address(name, self.client_network)
        for client in (self.client_a, self.client_b):
            self.execute(client, "python3", "-B", "/fixtures.py", "hosts", self.domain, address)
        self.drive("persist")

    def native_removal(self, name, base):
        self.stage = self.method + ": removal"
        self.execute(name, "systemctl", "stop", "lorebay")
        inputs = self.execute(name, "sh", "-c", "sha256sum /srv/inputs/*").stdout
        before = self.execute(name, "sh", "-c", "find /srv/data -type f -exec sha256sum {} + | sort").stdout
        self.execute(name, "curl", "-fsS", "http://127.0.0.1/")
        if base == "debian:12":
            self.other_site(name)
        self.execute(name, "python3", "-B", "/srv/bundle/deploy/native/install.py", "uninstall")
        after = self.execute(name, "sh", "-c", "find /srv/data -type f -exec sha256sum {} + | sort").stdout
        require(before == after, "Uninstall changed kept data")
        require(
            inputs == self.execute(name, "sh", "-c", "sha256sum /srv/inputs/*").stdout,
            "Uninstall changed supplied inputs",
        )
        self.execute(
            name,
            "sh",
            "-c",
            "test ! -e /etc/lorebay && test ! -e /opt/lorebay "
            "&& test ! -e /etc/systemd/system/lorebay.service "
            "&& test ! -e /etc/systemd/system/lorebay-web.service "
            "&& ! getent passwd lorebay && test $(stat -c %U /srv/data) = root",
        )
        self.execute(name, "curl", "-fsS", "http://127.0.0.1/")
        if base == "debian:12":
            self.other_site(name)
        self.say("PASS native_uninstall_keeps_data_inputs_and_other_nginx_sites " + base)
        self.audit()
        for container in (self.client_a, self.client_b, name):
            self.docker("rm", "-f", "-v", container)
        del self.native

    def other_site(self, name):
        result = self.execute(
            name,
            "curl",
            "-fsS",
            "--cacert",
            "/srv/inputs/other.pem",
            "--resolve",
            "other.example.com:443:127.0.0.1",
            "https://other.example.com/",
        )
        require(result.stdout == "other site", "Other nginx site stopped serving")

    def certificate_checks(self):
        self.stage = self.method + ": certificates"
        if self.method == "compose":
            command = [
                "python3",
                "-B",
                self.bundle / "deploy/common/replace-certificate.py",
                "--domain",
                self.domain,
                "--directory",
                self.root / "tls",
                "--container",
                self.nginx,
                "--connect",
                self.address(self.nginx, self.compose_network),
            ]

            def replace(certificate, key, check=True):
                return self.run(
                    *command, "--certificate", self.root / certificate, "--key", self.root / key, check=check
                )

            def restart():
                self.compose("restart", "nginx")
                self.ready()

            def reload():
                self.execute(self.nginx, "nginx", "-s", "reload")
        else:

            def replace(certificate, key, check=True):
                return self.execute(
                    self.native,
                    "python3",
                    "-B",
                    "/opt/lorebay/deploy/common/replace-certificate.py",
                    "--domain",
                    self.domain,
                    "--certificate",
                    "/srv/inputs/" + certificate,
                    "--key",
                    "/srv/inputs/" + key,
                    check=check,
                )

            def restart():
                self.execute(self.native, "systemctl", "restart", "nginx")
                self.ready()

            def reload():
                self.execute(self.native, "systemctl", "reload", "nginx")

        original = self.fingerprint()
        for certificate, key, diagnostic in (
            ("other.pem", "other.key", "domain"),
            ("certificate.pem", "other.key", "key"),
        ):
            result = replace(certificate, key, check=False)
            require(
                result.returncode != 0 and diagnostic in (result.stdout + result.stderr).lower(),
                "Invalid certificate was not rejected",
            )
            require(self.fingerprint() == original, "Rejected certificate changed live TLS")
            reload()
            require(self.fingerprint() == original, "Rejected pair replaced TLS after reload")
            restart()
            require(self.fingerprint() == original, "Rejected pair replaced TLS after restart")
            self.say("PASS certificate_rejection_keeps_live_pair_after_reload_and_restart " + diagnostic)

        def expect_fingerprint(digest, message):
            # Exiting nginx workers can still accept connections briefly after a reload.
            deadline = time.monotonic() + 5
            while self.fingerprint() != digest:
                require(time.monotonic() < deadline, message)
                time.sleep(0.1)

        replace("replacement.pem", "replacement.key")
        expected = hashlib.sha256(ssl.PEM_cert_to_DER_cert((self.root / "replacement.pem").read_text())).hexdigest()
        require(expected != original, "Replacement certificate was not served")
        expect_fingerprint(expected, "Replacement certificate was not served")
        replace("certificate.pem", "key.pem")
        self.ready()
        expect_fingerprint(original, "Supplied certificate was not restored")
        self.say("PASS certificate_replacement_serves_new_pair_and_restores_supplied_pair")

    def compose_checks(self):
        self.method = "compose"
        self.stage = "compose: start and refusals"
        self.say("BEGIN " + self.stage)
        self.choose_port()
        data = self.compose_inputs()
        self.compose_configuration(data)
        self.compose_missing_sources()
        self.compose_unreadable_users()
        self.compose_start(data)
        self.edge_checks()
        self.signed_in_checks()
        self.certificate_checks()
        self.compose_persistence()
        self.compose_removal(data)

    def compose_inputs(self):
        data = self.data / "data"
        settings = self.data / "settings"
        users = settings / "users.yaml"
        self.run("sudo", "-n", "mkdir", "-m", "0700", data)
        self.run("sudo", "-n", "mkdir", "-m", "0755", settings)
        self.run("sudo", "-n", "cp", self.root / "users.yaml", users)
        self.run("sudo", "-n", "chown", "65532:65532", data, users)
        self.run("sudo", "-n", "chmod", "0400", users)
        self.compose_settings = settings
        self.compose_users = users
        access = self.container(
            "compose-access",
            self.client_image,
            "--network",
            "none",
            "--user",
            "65532:65532",
            "--mount",
            f"type=bind,source={users},target=/inputs/users.yaml,readonly",
            "--mount",
            f"type=bind,source={data},target=/data",
            command=["sh", "-c", "test -r /inputs/users.yaml && test -w /data"],
        )
        require(self.docker("wait", access).stdout.strip() == "0", "Service UID cannot access the bind-mounted inputs")
        self.docker("rm", "-v", access)
        self.say("PASS compose_bind_mounts_allow_service_access_with_private_ancestors")
        return data

    def compose_configuration(self, data):
        tls = self.root / "tls"
        (tls / "initial").mkdir(parents=True)
        tls.chmod(0o700)
        for name in ("certificate.pem", "key.pem"):
            shutil.copyfile(self.root / name, tls / "initial" / name)
            (tls / "initial" / name).chmod(0o600)
        (tls / "live").symlink_to("initial")
        config = json.loads((self.bundle / "deploy/docker/lorebayd.json").read_text())
        config["server_admins"] = self.server_admins
        config["users_file"] = "/etc/lorebay/users.yaml"
        config["org"] = {"slug": "journeys", "name": "Journeys"}
        config.update(JOURNEY_SETTINGS)
        config_file = self.root / "lorebayd.json"
        config_file.write_text(json.dumps(config))
        self.run("sudo", "-n", "cp", config_file, self.compose_settings / "lorebayd.json")
        self.run("sudo", "-n", "chmod", "0644", self.compose_settings / "lorebayd.json")
        actions_key = base64.b64encode(secrets.token_bytes(32)).decode()
        self.secrets.append(actions_key)
        previews_grant_key = secrets.token_hex(32)
        self.secrets.append(previews_grant_key)
        env = self.root / "compose.env"
        env.write_text(
            f"HASH_KEY={secrets.token_hex(32)}\n"
            f"ACTIONS_KEY={actions_key}\nDOMAIN={self.domain}\n"
            f"PREVIEWS_GRANT_KEY={previews_grant_key}\n"
            f"HTTPS_PORT=127.0.0.1:{self.port}\nHTTPS_SUFFIX=\n"
            f"DATA_DIRECTORY={data}\nSETTINGS_DIRECTORY={self.compose_settings}\n"
            f"CERTIFICATE_DIRECTORY={tls}\n"
        )
        app_override = {
            "image": self.server_image,
            "pull_policy": "never",
            "labels": {LABEL: self.prefix},
        }
        override = self.root / "compose.json"
        override.write_text(
            json.dumps(
                {
                    "services": {
                        "lorebayd": app_override,
                        "web": app_override | {"environment": {"WEB__FORMS__DECISION_PRESS_DELAY": "0ms"}},
                        "nginx": {"labels": {LABEL: self.prefix}},
                    },
                    "networks": {"default": {"labels": {LABEL: self.prefix}}},
                }
            )
        )
        self.compose_args = [
            "docker",
            "compose",
            "--project-name",
            self.prefix,
            "--env-file",
            str(env),
            "-f",
            str(self.bundle / "deploy/docker/compose.yml"),
            "-f",
            str(override),
        ]

    def compose_missing_sources(self):
        details = json.loads(self.compose("config", "--format", "json").stdout)
        self.pull(details["services"]["nginx"]["image"])
        for variable in ("DATA_DIRECTORY", "SETTINGS_DIRECTORY", "CERTIFICATE_DIRECTORY"):
            missing = self.root / ("missing-" + variable.lower())
            result = self.compose("up", "-d", env=self.environment | {variable: str(missing)}, check=False)
            require(
                result.returncode != 0 and not missing.exists() and "does not exist" in result.stderr,
                "Missing bind source was not refused: " + result.stderr,
            )
            self.audit()
            self.compose("down", "--volumes", "--remove-orphans")
            self.say("PASS compose_refuses_missing_bind_source " + variable)

    def compose_unreadable_users(self):
        refusal = self.root / "refusal.json"
        refusal.write_text(json.dumps({"services": {"lorebayd": {"restart": "no"}}}))
        self.run("sudo", "-n", "chmod", "0000", self.compose_users)
        try:
            self.run(*self.compose_args, "-f", refusal, "up", "-d", "lorebayd")
            app = self.compose("ps", "-a", "-q", "lorebayd").stdout.strip()
            for _ in range(30):
                status = json.loads(self.docker("inspect", app).stdout)[0]["State"]
                if not status["Running"]:
                    break
                time.sleep(1)
            require(not status["Running"] and status["ExitCode"] != 0, "Unreadable users file did not stop the server")
            logs = self.compose("logs", "--no-color", "lorebayd").stdout
            require("/etc/lorebay/users.yaml" in logs, "Unreadable users diagnostic omits the input")
            self.say("PASS compose_refuses_unreadable_users_file")
        finally:
            try:
                self.audit()
            finally:
                self.run("sudo", "-n", "chmod", "0400", self.compose_users)
                self.compose("down", "--volumes", "--remove-orphans")

    def compose_start(self, data):
        self.compose("up", "-d", "--wait", "--wait-timeout", "120")
        self.compose_healthy_at = time.monotonic()
        self.compose_data = data
        self.ready()
        app = self.compose("ps", "-q", "lorebayd").stdout.strip()
        self.nginx = self.compose("ps", "-q", "nginx").stdout.strip()
        inspect = json.loads(self.docker("inspect", app).stdout)[0]
        require(
            not inspect["HostConfig"]["PortBindings"] and inspect["Config"]["User"] == "65532:65532",
            "Application has a host port or incorrect user",
        )
        self.compose_network = next(iter(inspect["NetworkSettings"]["Networks"]))
        self.networks.append(self.compose_network)
        require(
            self.run("sudo", "-n", "stat", "-c", "%u:%g %a", data).stdout.strip() == "65532:65532 700",
            "Compose data is not private",
        )
        require(
            self.run("sudo", "-n", "stat", "-c", "%a", data / "lorebay.sqlite3").stdout.strip() == "600",
            "Compose database is not private",
        )
        publications = json.loads(self.docker("inspect", self.nginx).stdout)[0]["HostConfig"]["PortBindings"]
        require(
            publications == {"443/tcp": [{"HostIp": "127.0.0.1", "HostPort": str(self.port)}]},
            "nginx publication is not loopback-only",
        )
        self.say("PASS compose_serves_https_with_private_modes_and_no_application_host_port")
        self.clients(self.compose_network, self.nginx)

    def compose_persistence(self):
        self.stage = "compose: persistence"
        for operation in (("restart",), ("up", "-d", "--force-recreate", "--wait", "--wait-timeout", "120"), ("down",)):
            self.audit()
            self.compose(*operation)
            if operation == ("down",):
                self.compose("up", "-d", "--wait", "--wait-timeout", "120")
            self.ready()
            self.nginx = self.compose("ps", "-q", "nginx").stdout.strip()
            address = self.address(self.nginx, self.compose_network)
            for client in (self.client_a, self.client_b):
                self.execute(client, "python3", "-B", "/fixtures.py", "hosts", self.domain, address)
            self.drive("persist")

    def compose_removal(self, data):
        self.stage = "compose: removal"
        self.compose("stop")
        self.audit()
        before = self.run("sudo", "-n", "find", data, "-type", "f", "-exec", "sha256sum", "{}", "+").stdout
        self.compose("down", "--volumes", "--remove-orphans")
        self.compose_args = None
        after = self.run("sudo", "-n", "find", data, "-type", "f", "-exec", "sha256sum", "{}", "+").stdout
        require(
            sorted(before.splitlines()) == sorted(after.splitlines()) and bool(after.strip()),
            "Compose removal changed kept data",
        )
        self.say("PASS compose_removal_keeps_data_bytes")
        for name in (self.client_a, self.client_b):
            self.docker("rm", "-f", "-v", name)

    def setup_snapshot(self, host):
        args = [
            "python3",
            "-B",
            "/srv/fixtures.py",
            "snapshot",
            "--exclude-db",
            "--data",
            "/srv/lorebay/server/data",
            "/srv/lorebay",
            "/usr/local/bin/lorebay-server",
            "/srv/lorebay/server/data",
        ]
        return json.loads(self.execute(host, *args).stdout)

    def setup_container_states(self, host):
        out = self.execute(
            host,
            "sh",
            "-c",
            "docker ps -aq | sort | xargs -r docker inspect --format '{{.Id}} {{.State.StartedAt}}'",
        ).stdout.strip()
        return sorted(out.splitlines())

    def setup_load_images(self, host):
        compose_text = (self.bundle / "deploy/docker/compose.yml").read_text()
        match_app = re.search(r"^\s*image:\s*(ghcr\.io/lorebayai/lorebayd:\S+)", compose_text, re.M)
        match_nginx = re.search(r"^\s*image:\s*(nginx:\S+)", compose_text, re.M)
        require(match_app and match_nginx, "Could not parse images from compose.yml")
        app_ref, nginx_ref = match_app.group(1), match_nginx.group(1)
        self.pull(nginx_ref)
        local_ref = f"{self.prefix}:local"
        save = subprocess.Popen(
            ["docker", "save", local_ref, nginx_ref],
            stdout=subprocess.PIPE,
            env=self.environment,
        )
        load = subprocess.run(
            ["docker", "exec", "-i", host, "docker", "load"],
            stdin=save.stdout,
            capture_output=True,
            text=True,
            timeout=600,
            env=self.environment,
        )
        if save.stdout:
            save.stdout.close()
        require(save.wait(timeout=60) == 0 and load.returncode == 0, f"Image load failed: {load.stderr}")
        self.execute(host, "docker", "tag", local_ref, app_ref)
        self.execute(host, "docker", "image", "rm", local_ref, check=False)

    def setup_start_host(self):
        self.method = "setup"
        network = self.network("setup")
        host_image = self.build("docker-host")
        host = self.container(
            "setup-host",
            host_image,
            "--network",
            network,
            "--privileged",
            "--cgroupns=private",
            "--security-opt",
            "label=disable",
            "--tmpfs",
            "/run",
            "--tmpfs",
            "/run/lock",
            "--tmpfs",
            "/tmp:exec",
        )
        deadline = time.monotonic() + 90
        while time.monotonic() < deadline:
            sys_state = self.execute(host, "systemctl", "is-system-running", check=False).stdout.strip()
            dv = self.execute(host, "docker", "version", check=False).returncode
            dcv = self.execute(host, "docker", "compose", "version", check=False).returncode
            if sys_state in ("running", "degraded") and dv == 0 and dcv == 0:
                break
            time.sleep(0.5)
        else:
            raise RuntimeError("docker-host systemd or Docker daemon did not start")
        self.setup_load_images(host)
        self.execute(host, "mkdir", "-p", "/srv/archives", "/srv/inputs")
        self.copy(self.release / "lorebay-server", host, "/srv/lorebay-server")
        self.execute(host, "chmod", "0755", "/srv/lorebay-server")
        for filename in ("lorebay-deploy.tar.gz", "SHA256SUMS"):
            self.copy(self.release / filename, host, "/srv/archives/" + filename)
        for filename in ("authority.pem", "certificate.pem", "key.pem", "replacement.pem", "replacement.key"):
            self.copy(self.root / filename, host, "/srv/inputs/" + filename)
        self.copy(HERE / "fixtures.py", host, "/srv/fixtures.py")
        self.execute(host, "python3", "-B", "/srv/fixtures.py", "hosts", self.domain, "127.0.0.1")
        return network, host

    def setup_refusal_443(self, host):
        hold_py = (
            "import os, pathlib, socket; "
            "s = socket.socket(); s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1); "
            "s.bind(('0.0.0.0', 443)); s.listen(1); "
            "pathlib.Path('/tmp/hold443.pid').write_text(str(os.getpid())); "
            "import signal; signal.pause()"
        )
        self.execute(host, "sh", "-c", f"python3 -c {shlex.quote(hold_py)} >/dev/null 2>&1 &")
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline:
            ready = self.execute(
                host,
                "python3",
                "-c",
                "import socket; s=socket.create_connection(('127.0.0.1', 443), 1); s.close()",
                check=False,
            ).returncode
            if ready == 0:
                break
            time.sleep(0.1)
        require(ready == 0, "Hold listener on 443 did not start")
        try:
            self.setup_expect_refusal(host, "/srv/archives", "443", "held port 443")
        finally:
            pid = self.execute(host, "cat", "/tmp/hold443.pid", check=False).stdout.strip()
            if pid:
                self.execute(host, "kill", pid, check=False)
                deadline = time.monotonic() + 30
                while time.monotonic() < deadline:
                    if self.execute(host, "kill", "-0", pid, check=False).returncode != 0:
                        break
                    state = self.execute(host, "ps", "-o", "stat=", "-p", pid, check=False).stdout.strip()
                    if not state or state.startswith("Z"):
                        break
                    time.sleep(0.1)
                else:
                    raise RuntimeError("Hold listener on port 443 did not exit")
            self.execute(host, "rm", "-f", "/tmp/hold443.pid", check=False)
        self.say("PASS setup_refuses_port_443_and_leaves_nothing")

    def setup_expect_refusal(self, host, archives, expected, description, admin="server-admin", own_cert=True):
        cert_args = (
            ("--certificate", "/srv/inputs/certificate.pem", "--key", "/srv/inputs/key.pem") if own_cert else ()
        )
        res = self.execute(
            host,
            "python3",
            "-B",
            "/srv/lorebay-server",
            "setup",
            "--archives",
            archives,
            "--address",
            self.domain,
            "--admin",
            admin,
            *cert_args,
            check=False,
        )
        require(
            res.returncode != 0 and expected in res.stdout + res.stderr,
            f"Setup did not refuse {description}: {res.stdout}{res.stderr}",
        )
        require(
            self.execute(host, "test", "!", "-e", "/srv/lorebay", check=False).returncode == 0,
            f"Refused setup ({description}) created /srv/lorebay",
        )

    def setup_refusal_checksum(self, host):
        self.execute(host, "cp", "-a", "/srv/archives", "/srv/tampered")
        try:
            self.execute(
                host,
                "python3",
                "-B",
                "/srv/fixtures.py",
                "tamper",
                "/srv/tampered/SHA256SUMS",
                "lorebay-deploy.tar.gz",
            )
            self.setup_expect_refusal(host, "/srv/tampered", "SHA256SUMS", "tampered SHA256SUMS")
        finally:
            self.execute(host, "rm", "-rf", "/srv/tampered", check=False)
        self.say("PASS setup_refuses_tampered_checksum_and_leaves_nothing")

    def setup_refusal_admin(self, host):
        for admin, expected in (
            ("admin", "reserved"),
            ("team", "default organization"),
            ("ab", "3 to 63"),
            ("01942c6b-8b7a-7000-8000-000000000001", "UUID"),
        ):
            self.setup_expect_refusal(
                host,
                "/srv/archives",
                expected,
                f"invalid admin username {admin}",
                admin=admin,
            )
        self.say("PASS setup_refuses_invalid_admin_usernames_and_leaves_nothing")

    def setup_refusal_openssl(self, host):
        self.execute(host, "mv", "/usr/bin/openssl", "/usr/bin/openssl.real")
        try:
            self.setup_expect_refusal(
                host,
                "/srv/archives",
                "OpenSSL",
                "missing openssl in Let's Encrypt mode",
                own_cert=False,
            )
        finally:
            self.execute(host, "mv", "-f", "/usr/bin/openssl.real", "/usr/bin/openssl", check=False)
        self.say("PASS setup_refuses_missing_openssl_and_leaves_nothing")

    def setup_interrupted_and_rerun(self, host):
        inner = (
            "echo SETUP_SID=$(ps -o sid= -p $$); "
            "exec python3 -B /srv/lorebay-server setup --archives /srv/archives "
            "--certificate /srv/inputs/certificate.pem --key /srv/inputs/key.pem"
        )
        proc = subprocess.Popen(
            ["docker", "exec", "-i", host, "script", "-qec", f"sh -c {shlex.quote(inner)}", "/dev/null"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            env=self.environment,
        )
        assert proc.stdin and proc.stdout
        proc.stdin.write(f"{self.domain}\nserver-admin\n")
        proc.stdin.flush()
        sid = None
        started = False
        deadline = time.monotonic() + 60
        try:
            while time.monotonic() < deadline:
                line = proc.stdout.readline()
                if not line:
                    break
                m = re.search(r"SETUP_SID=(\d+)", line)
                if m:
                    sid = m.group(1)
                if "Starting Lorebay..." in line:
                    started = True
                    break
            require(sid and started, "Setup did not reach start step during interrupt test")
            self.execute(host, "pkill", "-TERM", "-s", sid, check=False)
        finally:
            proc.stdin.close()
            proc.wait(timeout=15)
        deadline = time.monotonic() + 30
        while time.monotonic() < deadline:
            if self.execute(host, "pgrep", "-f", "lorebay-server|docker compose", check=False).returncode != 0:
                break
            time.sleep(0.1)
        else:
            raise RuntimeError("Interrupted setup processes did not exit")
        self.say("PASS setup_interrupted_on_start")

        rerun_cmd = (
            "python3 -B /srv/lorebay-server setup --archives /srv/archives "
            "--certificate /srv/inputs/certificate.pem --key /srv/inputs/key.pem"
        )
        rerun = self.execute(
            host,
            "script",
            "-qec",
            rerun_cmd,
            "/dev/null",
            input=f"{self.domain}\nserver-admin\n",
            timeout=600,
        )
        out = rerun.stdout + rerun.stderr
        require("Web address" in out and "Your user name" in out, "Setup prompts did not match")
        running_line = f"Lorebay is running at https://{self.domain}."
        hint_line = "Open it to choose your password."
        require(running_line in out and hint_line in out, "Setup rerun did not finish")
        links = re.findall(rf"https://{re.escape(self.domain)}/sign-in/setup\?code=\S+", out)
        require(len(links) == 1, f"Expected one setup link in output, got {len(links)}")
        setup_link = links[0]
        require(
            out.index(running_line) < out.index(setup_link) < out.index(hint_line),
            "Setup output lines out of order",
        )
        self.secrets.append(setup_link)
        self.say(out.strip())
        return setup_link, out

    def setup_checks(self):
        self.stage = "setup: checks"
        self.say("BEGIN " + self.stage)
        network, host = self.setup_start_host()
        try:
            self.setup_refusal_443(host)
            self.setup_refusal_checksum(host)
            self.setup_refusal_admin(host)
            self.setup_refusal_openssl(host)
            setup_link, setup_out = self.setup_interrupted_and_rerun(host)
            self.execute(host, "lorebay-server", "lorebayd", "--version")
            self.execute(host, "lorebay-server", "lorebayd", "restore", "status")
            self.say("PASS setup_installed_cli_and_lorebayd_passthrough")

            client = self.client("setup-client", network, host)
            try:
                self.write_pool(client)
                self.run_playwright(client, "host", "src/installed/setup.test.ts", extra_env={"SETUP_LINK": setup_link})
                self.execute(client, "rm", "-rf", "/pool")
            finally:
                self.docker("rm", "-f", "-v", client, check=False)
                if client in self.containers:
                    self.containers.remove(client)
            self.say("PASS setup_signed_in_server_admin_over_https")

            for path, expected in (
                ("/srv/lorebay/server/lorebay.env", "0:0 600"),
                ("/srv/lorebay/tls", "0:0 700"),
                ("/srv/lorebay/tls/live/key.pem", "0:0 600"),
                ("/srv/lorebay/server/data", "65532:65532 700"),
            ):
                actual = self.execute(host, "stat", "-c", "%u:%g %a", path).stdout.strip()
                require(actual == expected, f"Mode/owner mismatch on {path}: {actual}")
            release_target = self.execute(host, "readlink", "/srv/lorebay/server/release").stdout.strip()
            require(
                release_target == f"/srv/lorebay/releases/{self.version}",
                f"Unexpected release symlink target: {release_target}",
            )
            require(
                self.execute(
                    host, "test", "-x", f"/srv/lorebay/releases/{self.version}/lorebay-server", check=False
                ).returncode
                == 0,
                "Release folder is missing lorebay-server",
            )
            require(
                self.execute(host, "test", "-f", "/srv/lorebay/state", check=False).returncode == 0
                and self.execute(host, "test", "!", "-e", "/srv/lorebay/server/state", check=False).returncode == 0,
                "Setup state must live outside /srv/lorebay/server",
            )
            env_text = self.execute(host, "cat", "/srv/lorebay/server/lorebay.env").stdout
            for line in env_text.splitlines():
                key, _, val = line.partition("=")
                if key in ("HASH_KEY", "PREVIEWS_GRANT_KEY", "ACTIONS_KEY") and val:
                    self.secrets.append(val)
            logs_result = self.execute(
                host,
                "sh",
                "-c",
                "docker compose --project-name lorebay --env-file /srv/lorebay/server/lorebay.env "
                "-f /srv/lorebay/server/release/deploy/docker/compose.yml logs --no-color",
            )
            compose_logs = logs_result.stdout + logs_result.stderr
            for secret in self.secrets:
                if secret == setup_link:
                    require(compose_logs.count(secret) == 1 and setup_out.count(secret) == 1, "Setup link leaked")
                else:
                    require(secret not in setup_out and secret not in compose_logs, "Secret leaked in setup or logs")
            self.say("PASS setup_secrets_private_and_unleaked")

            before_snap = self.setup_snapshot(host)
            before_states = self.setup_container_states(host)
            second = self.execute(host, "lorebay-server", "setup")
            require("Lorebay is already set up in /srv/lorebay." in second.stdout, "Second setup was not idempotent")
            require(self.setup_snapshot(host) == before_snap, "Second setup modified host files")
            require(self.setup_container_states(host) == before_states, "Second setup restarted containers")
            self.execute(host, "mv", "/srv/lorebay/state", "/tmp/lorebay-state.bak")
            try:
                no_state = self.execute(host, "lorebay-server", "setup")
                require(
                    "Lorebay is already set up in /srv/lorebay." in no_state.stdout,
                    "Existing DB without state was not treated as already set up",
                )
                require(
                    self.setup_container_states(host) == before_states,
                    "Setup without state restarted containers",
                )
            finally:
                self.execute(host, "mv", "/tmp/lorebay-state.bak", "/srv/lorebay/state")
            require(self.setup_snapshot(host) == before_snap, "Setup without state modified host files")
            self.say("PASS second_setup_changes_nothing")

            orig_cfg = self.execute(host, "cat", "/srv/lorebay/server/settings/lorebayd.json").stdout
            bad_cfg = json.loads(orig_cfg)
            bad_cfg["org"] = {"slug": "Bad Slug!"}
            self.execute(
                host, "sh", "-c", "cat > /srv/lorebay/server/settings/lorebayd.json", input=json.dumps(bad_cfg)
            )
            bad_restart = self.execute(host, "lorebay-server", "restart", check=False)
            require(
                bad_restart.returncode != 0 and "org.slug" in bad_restart.stdout + bad_restart.stderr,
                "Restart did not refuse invalid org.slug",
            )
            require(self.setup_container_states(host) == before_states, "Refused restart changed containers")
            ready = self.execute(
                host,
                "curl",
                "-fsS",
                "--cacert",
                "/srv/inputs/certificate.pem",
                "--resolve",
                f"{self.domain}:443:127.0.0.1",
                f"https://{self.domain}/readyz",
            )
            require(json.loads(ready.stdout)["status"] == "ok", "Server stopped answering after refused restart")
            self.execute(host, "sh", "-c", "cat > /srv/lorebay/server/settings/lorebayd.json", input=orig_cfg)
            self.execute(host, "lorebay-server", "restart")
            self.execute(
                host,
                "curl",
                "-fsS",
                "--cacert",
                "/srv/inputs/certificate.pem",
                "--resolve",
                f"{self.domain}:443:127.0.0.1",
                f"https://{self.domain}/readyz",
            )
            self.say("PASS setup_restart_refuses_bad_config_and_recovers")
            self.execute(
                host,
                "lorebay-server",
                "replace-certificate",
                "/srv/inputs/replacement.pem",
                "/srv/inputs/replacement.key",
            )
            self.execute(
                host,
                "curl",
                "-fsS",
                "--cacert",
                "/srv/inputs/authority.pem",
                "--resolve",
                f"{self.domain}:443:127.0.0.1",
                f"https://{self.domain}/readyz",
            )
            self.say("PASS setup_replace_certificate")
        finally:
            self.docker("rm", "-f", "-v", host, check=False)
            if host in self.containers:
                self.containers.remove(host)
            self.docker("network", "rm", network, check=False)
            if network in self.networks:
                self.networks.remove(network)


def main():
    if len(sys.argv) != 1:
        print("Usage: python3 -B tests/deploy/run.py", file=sys.stderr)
        return 2
    started = time.monotonic()
    suite = None
    failed = False
    try:
        suite = Suite()
        suite.say("BEGIN deployment suite " + suite.prefix)
        suite.release_files()
        suite.prepare()
        suite.compose_checks()
        suite.setup_checks()
        for base in ("debian:12", "ubuntu:26.04"):
            suite.native_checks(base)
    except (Exception, KeyboardInterrupt) as error:
        failed = True
        if suite:
            suite.say(f"FAIL stage={suite.stage}: {type(error).__name__}: {error}")
            try:
                suite.diagnostics()
            except Exception as diagnostic:
                suite.say("Diagnostics unavailable: " + str(diagnostic))
        else:
            print("FAIL configuration: " + str(error), file=sys.stderr)
    finally:
        if suite:
            try:
                suite.audit(files=True)
            except Exception as error:
                failed = True
                suite.say("FAIL credential audit: " + str(error))
            try:
                suite.cleanup()
            except Exception as error:
                failed = True
                suite.say("FAIL cleanup: " + str(error))
            suite.say(f"SUMMARY {'FAILED' if failed else 'PASSED'} duration={time.monotonic() - started:.1f}s")
    return 1 if failed else 0


if __name__ == "__main__":

    def interrupted(*_args):
        raise KeyboardInterrupt("Interrupted")

    signal.signal(signal.SIGTERM, interrupted)
    sys.exit(main())
