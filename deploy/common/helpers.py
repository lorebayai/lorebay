import contextlib
import fcntl
import fnmatch
import hashlib
import os
import re
import shutil
import socket
import ssl
import stat
import subprocess
import tempfile
import time
import uuid
from pathlib import Path

HERE = Path(__file__).resolve().parent
TLS = Path("/etc/nginx/lorebay-tls")
# Stay above the server default client share of 512 open answers.
CONNECTION_LIMIT = 640


def run(*args, **kwargs):
    kwargs.setdefault("check", True)
    return subprocess.run([str(a) for a in args], **kwargs)


def output(*args):
    return run(*args, capture_output=True, text=True).stdout.strip()


def fail(message):
    raise SystemExit(message)


def digest(path):
    with path.open("rb") as handle:
        return hashlib.file_digest(handle, "sha256").hexdigest()


def fetch_release_files(
    names,
    directory,
    version,
    *,
    archives=None,
    release_url=None,
    check_source=None,
):
    for name in (*names, "SHA256SUMS"):
        destination = directory / name
        if archives:
            source = archives / name
            try:
                descriptor = os.open(
                    source, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK
                )
            except OSError:
                fail(
                    f"Local release input must be a readable regular file without symlinks: {source}"
                )
            with os.fdopen(descriptor, "rb") as handle:
                metadata = os.fstat(handle.fileno())
                if not stat.S_ISREG(metadata.st_mode):
                    fail(f"Local release input must be a regular file: {source}")
                if check_source is not None:
                    check_source(metadata, source)
                with destination.open("wb") as target:
                    shutil.copyfileobj(handle, target)
        else:
            base = (
                release_url
                or f"https://github.com/lorebayai/lorebay/releases/download/{version}"
            )
            if not base.startswith("https://"):
                fail("Release downloads require HTTPS")
            run(
                "curl",
                "--fail",
                "--silent",
                "--show-error",
                "--location",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "--output",
                destination,
                f"{base.rstrip('/')}/{name}",
            )
    checksums = (directory / "SHA256SUMS").read_text()
    for name in names:
        matches = re.findall(
            rf"^([a-fA-F0-9]{{64}}) [ *]{re.escape(name)}$",
            checksums,
            flags=re.M,
        )
        if len(matches) != 1 or digest(directory / name) != matches[0].lower():
            fail("Release SHA256SUMS checksum mismatch or missing archive entry")


def sync_file(path):
    fd = os.open(path, os.O_RDONLY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def sync_dir(path):
    fd = os.open(path, os.O_RDONLY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def sync_tree(root):
    for dirpath, _dirnames, filenames in os.walk(root, topdown=False):
        for name in filenames:
            entry = Path(dirpath) / name
            if not entry.is_symlink() and entry.is_file():
                sync_file(entry)
        sync_dir(dirpath)


def ensure_dir(path, mode=0o755):
    created = not path.exists()
    path.mkdir(mode=mode, exist_ok=True)
    path.chmod(mode)
    if created:
        sync_dir(path)
        sync_dir(path.parent)


def atomic_write(path, content, mode=0o644):
    handle = tempfile.NamedTemporaryFile(
        mode="w", dir=path.parent, prefix=f".{path.name}-", delete=False
    )
    temp_path = Path(handle.name)
    try:
        with handle:
            handle.write(content)
            handle.flush()
            os.fsync(handle.fileno())
            os.fchmod(handle.fileno(), mode)
        os.replace(temp_path, path)
        sync_dir(path.parent)
    finally:
        temp_path.unlink(missing_ok=True)


def atomic_copy(source, destination, mode=0o644):
    handle = tempfile.NamedTemporaryFile(
        mode="wb",
        dir=destination.parent,
        prefix=f".{destination.name}-",
        delete=False,
    )
    temp_path = Path(handle.name)
    try:
        with handle, Path(source).open("rb") as src:
            shutil.copyfileobj(src, handle)
            handle.flush()
            os.fsync(handle.fileno())
            os.fchmod(handle.fileno(), mode)
        os.replace(temp_path, destination)
        sync_dir(destination.parent)
    finally:
        temp_path.unlink(missing_ok=True)


def atomic_symlink(target, link):
    temp_link = link.parent / f".{link.name}-{uuid.uuid4().hex}"
    try:
        temp_link.symlink_to(target)
        os.replace(temp_link, link)
    finally:
        temp_link.unlink(missing_ok=True)
    sync_dir(link.parent)


def domain_name(value):
    if len(value) > 253 or not re.fullmatch(
        r"(?=.{1,253}$)(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+"
        r"[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?",
        value,
    ):
        fail("Supply a lowercase DNS domain without a port or scheme")
    return value


def input_path(value):
    path = Path(value)
    resolved = path.resolve()
    if not path.is_absolute() or any(
        not re.fullmatch(r"/[A-Za-z0-9_./-]+", candidate)
        for candidate in (value, str(resolved))
    ):
        fail(
            "Input and resolved paths must be absolute and contain only letters, digits, /, ., _, -"
        )
    return resolved


@contextlib.contextmanager
def lock(path):
    with path.open("a") as handle:
        fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
        yield


def certificate(certificate_path, key_path, domain):
    try:
        run(
            "openssl",
            "x509",
            "-in",
            certificate_path,
            "-noout",
            "-checkend",
            "0",
            "-checkhost",
            domain,
            stdout=subprocess.DEVNULL,
        )
        run(
            "openssl",
            "pkey",
            "-in",
            key_path,
            "-passin",
            "pass:",
            "-check",
            "-noout",
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        cert_key = output("openssl", "x509", "-in", certificate_path, "-pubkey", "-noout")
        private_key = output(
            "openssl", "pkey", "-in", key_path, "-passin", "pass:", "-pubout"
        )
        if cert_key != private_key:
            fail("Certificate and private key do not match")
        # x509 -checkhost reports a mismatch on stdout without a failing exit status.
        if "does match certificate" not in output(
            "openssl", "x509", "-in", certificate_path, "-noout", "-checkhost", domain
        ):
            fail("Certificate does not cover the domain")
    except FileNotFoundError:
        fail("openssl is required to validate certificates")


def copy_pair(cert, key, directory):
    directory.mkdir(mode=0o700)
    for source, name in ((cert, "certificate.pem"), (key, "key.pem")):
        destination = directory / name
        shutil.copyfile(source, destination)
        destination.chmod(0o600)
    sync_tree(directory)
    sync_dir(directory.parent)


def leaf_der(cert):
    leaf = re.search(
        r"-----BEGIN CERTIFICATE-----.*?-----END CERTIFICATE-----",
        Path(cert).read_text(),
        re.S,
    ).group()
    return ssl.PEM_cert_to_DER_cert(leaf)


def served_certificate(cert, domain, connect="127.0.0.1"):
    expected = leaf_der(cert)
    context = ssl._create_unverified_context()
    last_error = None
    # Reload returns before nginx's master accepts the new configuration.
    for _ in range(50):
        try:
            with socket.create_connection((connect, 443), timeout=2) as connection:
                with context.wrap_socket(connection, server_hostname=domain) as client:
                    if client.getpeercert(binary_form=True) == expected:
                        return
        except OSError as error:
            last_error = error
        time.sleep(0.1)
    fail(f"nginx did not serve the staged certificate: {last_error}")


def render(
    domain,
    tls=TLS,
    upstream="127.0.0.1:8080",
    connection_limit=CONNECTION_LIMIT,
):
    text = (HERE / "nginx.conf.in").read_text()
    limit = (
        f"limit_conn_status 429;\n    limit_conn lorebay_connections {connection_limit};"
        if connection_limit
        else ""
    )
    for name, value in {
        "DOMAIN": domain,
        "TLS": tls,
        "UPSTREAM": upstream,
        "ACCESS_LOG": "access_log /var/log/nginx/access.log lorebay_redacted;",
        "CONNECTION_LIMIT": limit,
    }.items():
        text = text.replace(f"@{name}@", str(value))
    return text


def nginx_files(command):
    dump = output(*command, "-T")
    sections = re.split(r"^# configuration file (.+):\n", dump, flags=re.M)
    files = dict(zip(sections[1::2], sections[2::2]))
    if not files:
        fail("nginx -T did not expose its configuration files")
    return files


def without_comments(text):
    return re.sub(
        r'"(?:\\.|[^"\\])*"|\'(?:\\.|[^\'\\])*\'|#[^\n]*',
        lambda m: "" if m[0].startswith("#") else m[0],
        text,
    )


def staged_nginx(command, directory, visible_directory, tls, staged):
    files = nginx_files(command)
    root = next(iter(files))
    directory.mkdir(mode=0o700)
    names = {
        name: str(visible_directory / str(index)) for index, name in enumerate(files)
    }
    replacements = 0
    for index, content in enumerate(files.values()):

        def include(match):
            pattern = match[1].strip("\"'")
            if not pattern.startswith("/"):
                pattern = str(Path(root).parent / pattern)
            matches = [names[n] for n in files if fnmatch.fnmatchcase(n, pattern)]
            if not matches and not any(c in pattern for c in "*?["):
                fail(f"Cannot stage nginx include: {pattern}")
            return "\n".join(f"include {n};" for n in matches)

        content = without_comments(content)
        content = re.sub(r"\binclude\s+([^;\s]+)\s*;", include, content)
        replacements += content.count(f"{tls}/live/")
        content = content.replace(f"{tls}/live/", f"{tls}/{staged}/")
        (directory / str(index)).write_text(content)
    if replacements < 2:
        fail("nginx must reference the managed live certificate and key")
    run(*command, "-t", "-c", names[root])
