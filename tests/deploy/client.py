import hashlib
import json
import os
import socket
import ssl
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

from playwright.sync_api import sync_playwright


# TODO(#468): run the @lorebay/e2e journeys from this client image.
sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "common"))
from clients import Agent, Clients, require
from journeys import run_journeys


SETTINGS = json.load(sys.stdin)
ORIGIN = SETTINGS["origin"]
PEOPLE = SETTINGS["people"]
CA = "/inputs/authority.pem"
STATE = Path("/work/state.json")
CLIENTS = Clients(ORIGIN, PEOPLE, "/work", authority=CA, chromium="/usr/bin/chromium")
CONTEXT = CLIENTS.context
api = CLIENTS.api
cli = CLIENTS.cli


def login(person, wrong=False, origin=None, home=None, refused=False):
    print(
        "BEGIN cli_sign_in device" + (" refusal" if refused else ""), flush=True
    )
    return CLIENTS.login(person, wrong, origin, home, refused)


def download(file, agent):
    return CLIENTS.download(agent.call("get_file_url", file_id=file)["download"], agent.token)


def journeys():
    people = {int(number): group for number, group in SETTINGS["journey_people"].items()}
    run_journeys(ORIGIN, people, Path("/work/journeys"), authority=CA, chromium="/usr/bin/chromium",
                 credentials=CLIENTS.secrets)


def large():
    login(0)
    space = cli("space", "create", "Streaming and persistence")
    agent = Agent(CLIENTS, 0, "Deployment probe")
    state = {"space": space["slug"], "agent": agent.token}
    task = agent.call("start_task", space_id=space["id"], title="Large file persistence")
    size = 100_000_000
    payload = Path("/work/large.bin")
    try:
        with payload.open("wb") as stream:
            stream.write(os.urandom(65536))
            stream.truncate(size)
        with payload.open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        registered = agent.call("upload_file", task_id=task["task_id"], name="large.bin",
                                description="Streaming probe", size=size)
        with payload.open("rb") as stream:
            CLIENTS.upload(registered, stream, agent.token)
        file = agent.call("upload_file", store_id=registered["id"], sent=size)
        require(file["size"] == size, "Large file size changed")
        require(download(file["id"], agent) == (size, digest), "Large file bytes changed")
        STATE.write_text(json.dumps(state | {"file": file["id"], "size": size, "sha256": digest}))
        STATE.chmod(0o600)
        print(f"PASS large_file_round_trips {size} bytes SHA256 {digest}", flush=True)
    finally:
        payload.unlink(missing_ok=True)


def persist():
    state = json.loads(STATE.read_text())
    require(cli("space", "show", state["space"])["slug"] == state["space"], "Space did not persist")
    require(
        download(state["file"], Agent(CLIENTS, 0, "Deployment probe", token=state["agent"]))
        == (state["size"], state["sha256"]),
        "Persistent file bytes changed",
    )
    print("PASS restart_preserves_sign_in_space_and_file_bytes", flush=True)


def revoke():
    state = json.loads(STATE.read_text())
    name = "Deployment probe"
    require(name in json.dumps(cli("agent", "list")), "Agent sign-in is missing")
    cli("agent", "revoke", name, "--yes")
    Agent(CLIENTS, 0, name, token=state["agent"]).call("list_spaces", http_status=401)
    cli("logout")
    print("PASS revoked_agent_is_refused_and_person_logs_out", flush=True)


def rate():
    codes = []
    for _ in range(SETTINGS["attempts"]):
        request = urllib.request.Request(
            ORIGIN + "/api/oauth/device",
            urllib.parse.urlencode({
                "client_id": "lorebay-cli" if SETTINGS["valid"] else "unknown-client",
            }).encode(),
            {"Content-Type": "application/x-www-form-urlencoded"},
        )
        try:
            response = urllib.request.urlopen(request, context=CONTEXT, timeout=20)
        except urllib.error.HTTPError as error:
            response = error
        with response:
            codes.append(response.status)
            if response.status == 200:
                device = json.load(response)
                require(bool(device.get("device_code") and device.get("user_code")),
                        "Device request did not return authorization codes")
    print(json.dumps(codes))


def open_partial_post(path, length, body_prefix=b"{", headers=None, content_type="application/json"):
    parsed = urllib.parse.urlsplit(ORIGIN)
    port = parsed.port or 443
    raw = socket.create_connection((parsed.hostname, port), timeout=20)
    stream = CONTEXT.wrap_socket(raw, server_hostname=parsed.hostname)
    lines = [
        f"POST {path} HTTP/1.1",
        f"Host: {parsed.netloc}",
        f"Content-Type: {content_type}",
        f"Content-Length: {length}",
    ]
    for name, value in (headers or {}).items():
        lines.append(f"{name}: {value}")
    stream.sendall(("\r\n".join(lines) + "\r\n\r\n").encode() + body_prefix)
    return stream


def read_http_head(stream):
    chunks = []
    while b"\r\n\r\n" not in b"".join(chunks):
        chunk = stream.recv(4096)
        if not chunk:
            break
        chunks.append(chunk)
    head, rest = b"".join(chunks).split(b"\r\n\r\n", 1)
    status = int(head.splitlines()[0].split()[1])
    return status, head.decode(errors="replace"), rest


def hold_until_released():
    held_flag = Path("/work/held")
    release_flag = Path("/work/release")
    held_flag.write_text("1")
    deadline = time.monotonic() + 30
    while not release_flag.exists():
        require(time.monotonic() < deadline, "Timed out waiting for release signal")
        time.sleep(0.05)


def conn_hold():
    held = []
    try:
        for _ in range(SETTINGS["limit"]):
            held.append(open_partial_post("/unknown", 100))
        excess = open_partial_post("/unknown", 100)
        try:
            status, _, _ = read_http_head(excess)
            require(status == 429, f"Excess concurrent connection returned {status}, expected 429")
        finally:
            excess.close()
        hold_until_released()
    finally:
        for stream in held:
            stream.close()


def readyz_check():
    status = api("GET", "/readyz")["status"]
    require(status == "ok", f"Unexpected /readyz response: {status}")


def slow_body():
    held = [
        open_partial_post(
            "/api/oauth/token", 100, body_prefix=b"x=", content_type="application/x-www-form-urlencoded"
        )
        for _ in range(3)
    ]
    held += [open_partial_post("/api/v1/namespaces/team/spaces/probe/files/probe/upload/nested", 100) for _ in range(3)]
    try:
        hold_until_released()
        held[0].sendall(b"1" * 98)
        status, _, _ = read_http_head(held[0])
        require(status == 400, f"Completed credential slow body returned {status}, expected lorebayd 400")
        held[3].sendall(b'"x":1}' + b" " * 93)
        nested_status, _, _ = read_http_head(held[3])
        require(nested_status == 404, f"Completed nested file slow body returned {nested_status}, expected 404")
    finally:
        for stream in held:
            stream.close()


def wrong_host_file():
    parsed = urllib.parse.urlsplit(ORIGIN)
    raw = socket.create_connection((parsed.hostname, parsed.port or 443), timeout=20)
    stream = CONTEXT.wrap_socket(raw, server_hostname=parsed.hostname)
    try:
        stream.sendall(
            b"GET /api/v1/namespaces/team/spaces/probe/files/probe/content?store=wrong-host-marker HTTP/1.1\r\n"
            b"Host: wrong.test\r\nConnection: close\r\n\r\n"
        )
        status, _, _ = read_http_head(stream)
        require(status == 404, f"Wrong-Host file request returned {status}, expected 404")
    finally:
        stream.close()


def preview_refusal():
    try:
        urllib.request.urlopen(f"{ORIGIN}/previews/preview-token-marker/display", context=CONTEXT, timeout=20)
    except urllib.error.HTTPError as error:
        require(error.code in (403, 501), f"Preview request returned {error.code}")
    else:
        require(False, "Preview request with no grant was served")


def body_cap():
    state = json.loads(STATE.read_text())
    mcp_headers = {
        "Authorization": "Bearer " + state["agent"],
        "Accept": "application/json, text/event-stream",
        "MCP-Protocol-Version": "2026-07-28",
        "Mcp-Method": "tools/list",
        "Connection": "close",
    }
    meta = (
        '"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28",'
        '"io.modelcontextprotocol/clientInfo":{"name":"Deployment probe","version":"1"},'
        '"io.modelcontextprotocol/clientCapabilities":{}}'
    )
    prefix = f'{{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{{{meta}'.encode()
    suffix = b"}}"
    exact = prefix + b" " * (6356992 - len(prefix) - len(suffix)) + suffix
    require(len(exact) == 6356992, "Unexpected exact MCP payload length")
    request = urllib.request.Request(
        CLIENTS.mcp, exact, {"Content-Type": "application/json"} | mcp_headers, method="POST",
    )
    with urllib.request.urlopen(request, context=CONTEXT, timeout=60) as response:
        require(response.status == 200, f"Exact MCP payload returned {response.status}")
        payload = json.load(response)
        require("result" in payload and not payload["result"].get("isError"), "Unexpected MCP answer")
    over = open_partial_post(urllib.parse.urlsplit(CLIENTS.mcp).path, 7 * 1024 * 1024 + 1, body_prefix=b"",
                             headers=mcp_headers)
    try:
        status, head, rest = read_http_head(over)
        require(status == 413, f"Over-cap body returned {status}, expected 413")
        require("nginx" in (head + rest.decode(errors="replace")).lower(), "Expected nginx 413 response")
    finally:
        over.close()
    print(f"PASS body_cap_accepts_{len(exact)}_and_rejects_{7 * 1024 * 1024 + 1}_with_413", flush=True)


def trust():
    with sync_playwright() as driver:
        for trusted in (False, True):
            environment = os.environ | {"HOME": "/root" if trusted else "/untrusted"}
            browser = driver.chromium.launch(
                executable_path="/usr/bin/chromium", args=["--no-sandbox"], env=environment
            )
            try:
                page = browser.new_page()
                try:
                    response = page.goto(ORIGIN + "/readyz")
                except Exception as error:
                    require(
                        not trusted and "ERR_CERT_AUTHORITY_INVALID" in str(error), "Unexpected browser TLS failure"
                    )
                else:
                    require(trusted and response.status == 200, "Browser accepted an untrusted authority")
            finally:
                browser.close()
    print("PASS browser_requires_supplied_authority", flush=True)


def loopback():
    process = subprocess.Popen(
        [
            "ssh",
            "-i",
            "/work/ssh-key",
            "-o",
            "StrictHostKeyChecking=accept-new",
            "-o",
            "ExitOnForwardFailure=yes",
            "-N",
            "-L",
            "8080:127.0.0.1:8080",
            "root@" + SETTINGS["server"],
        ],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
    )
    try:
        for _ in range(30):
            try:
                with urllib.request.urlopen("http://127.0.0.1:8080/readyz", timeout=2) as response:
                    require(response.status == 200, "Forwarded readiness failed")
                break
            except OSError:
                time.sleep(0.2)
        require(process.poll() is None, "SSH forwarding failed")
        if SETTINGS["loopback_origin"]:
            login(0, origin="http://127.0.0.1:8080", home="/work/loopback")
            cli("space", "list", home="/work/loopback")
            cli("logout", home="/work/loopback")
            login(0, home="/work/domain-refused", refused=True)
        else:
            login(0, home="/work/domain-restored")
            cli("logout", home="/work/domain-restored")
            login(0, origin="http://127.0.0.1:8080", home="/work/loopback-refused", refused=True)
        print("PASS sign_in_accepts_only_configured_origin_over_ssh_forward", flush=True)
    finally:
        process.terminate()
        process.communicate(timeout=10)


try:
    Path("/work").mkdir(exist_ok=True)
    globals()[SETTINGS["operation"]]()
except Exception as error:
    print("FAIL " + type(error).__name__ + ": " + CLIENTS.redact(str(error)), flush=True)
    sys.exit(1)
finally:
    CLIENTS.close()
