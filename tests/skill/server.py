import json
import os
import ssl
import subprocess
import tempfile
import threading
import time
import urllib.error
import urllib.request
from contextlib import contextmanager
from pathlib import Path


@contextmanager
def managed_server(options, origin, authority):
    if options.start_server is None:
        yield
        return
    configuration = json.loads(options.start_server.resolve(strict=True).read_text())
    if configuration.get("bases", {}).get("web", "").rstrip("/") != origin.rstrip("/"):
        raise ValueError("Managed server bases.web must match the suite origin")
    if options.database_url is not None:
        configuration["database_url"] = options.database_url
    environment = {key: value for key, value in os.environ.items() if not key.startswith("LOREBAY__")}
    with tempfile.TemporaryDirectory(prefix="lorebay-skill-server-") as temporary:
        path = Path(temporary) / "server.json"
        with open(path, "x", opener=lambda name, flags: os.open(name, flags, 0o600)) as output:
            json.dump(configuration, output)
        child = subprocess.Popen([str(options.server.resolve(strict=True)), "--config", str(path)],
                                 env=environment, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        readers = [threading.Thread(target=drain, args=(stream,), daemon=True)
                   for stream in (child.stdout, child.stderr)]
        for reader in readers:
            reader.start()
        try:
            wait_ready(child, origin, authority)
            yield
        finally:
            if child.poll() is None:
                child.terminate()
            try:
                child.wait(timeout=15)
            except subprocess.TimeoutExpired:
                child.kill()
                child.wait(timeout=10)
            for reader in readers:
                reader.join(timeout=5)
            child.stdout.close()
            child.stderr.close()
            if child.returncode != 0:
                raise RuntimeError("Managed server did not stop cleanly")


def drain(stream):
    for _line in stream:
        pass


def wait_ready(child, origin, authority):
    context = ssl.create_default_context(cafile=authority) if authority else ssl.create_default_context()
    deadline = time.monotonic() + 30
    while child.poll() is None:
        try:
            with urllib.request.urlopen(origin.rstrip("/") + "/readyz", timeout=1, context=context) as response:
                if response.status == 200:
                    return
        except (OSError, urllib.error.URLError):
            pass
        if time.monotonic() >= deadline:
            raise RuntimeError("Managed server readiness did not arrive")
        time.sleep(0.1)
    raise RuntimeError("Managed server exited before readiness")


def mcp_address(origin, namespace, namespace_id, authority):
    context = ssl.create_default_context(cafile=authority) if authority else ssl.create_default_context()
    with urllib.request.urlopen(origin.rstrip("/") + "/v1/discovery", timeout=10, context=context) as response:
        base = json.load(response)["bases"]["mcp"].rstrip("/")
        return f"{base}/{namespace}/{namespace_id}"
