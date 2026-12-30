import hashlib
import json
import socket
import ssl
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path


SETTINGS = json.load(sys.stdin)
ORIGIN = SETTINGS["origin"]
CA = "/inputs/authority.pem"
STATE = Path("/work/state.json")
CONTEXT = ssl.create_default_context(cafile=CA)


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def persist():
    state = json.loads(STATE.read_text())
    request = urllib.request.Request(
        state["download"],
        headers={"Authorization": "Bearer " + state["token"]},
    )
    digest = hashlib.sha256()
    received = 0
    with urllib.request.urlopen(request, context=CONTEXT, timeout=60) as response:
        require(response.status == 200, f"Download returned {response.status}")
        while chunk := response.read(65536):
            digest.update(chunk)
            received += len(chunk)
    require(
        (received, digest.hexdigest()) == (state["size"], state["sha256"]),
        "Persistent file bytes changed",
    )
    print("PASS restart_preserves_sign_in_and_file_bytes", flush=True)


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
    with urllib.request.urlopen(ORIGIN + "/readyz", context=CONTEXT, timeout=20) as response:
        status = json.load(response)["status"]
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
    namespace_req = urllib.request.Request(
        f"{ORIGIN}/api/v1/namespaces/journeys",
        headers={"Authorization": "Bearer " + state["token"]},
    )
    with urllib.request.urlopen(namespace_req, context=CONTEXT, timeout=20) as response:
        namespace_id = json.load(response)["id"]
    mcp_path = f"/mcp/journeys/{namespace_id}"
    mcp_headers = {
        "Authorization": "Bearer " + state["token"],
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
    exact = prefix + b" " * (11345536 - len(prefix) - len(suffix)) + suffix
    require(len(exact) == 11345536, "Unexpected exact MCP payload length")
    request = urllib.request.Request(
        ORIGIN + mcp_path, exact, {"Content-Type": "application/json"} | mcp_headers, method="POST",
    )
    with urllib.request.urlopen(request, context=CONTEXT, timeout=60) as response:
        require(response.status == 200, f"Exact MCP payload returned {response.status}")
        payload = json.load(response)
        require("result" in payload and not payload["result"].get("isError"), "Unexpected MCP answer")
    over = open_partial_post(mcp_path, 11 * 1024 * 1024 + 1, body_prefix=b"", headers=mcp_headers)
    try:
        status, head, rest = read_http_head(over)
        require(status == 413, f"Over-cap body returned {status}, expected 413")
        require("nginx" in (head + rest.decode(errors="replace")).lower(), "Expected nginx 413 response")
    finally:
        over.close()
    print(f"PASS body_cap_accepts_{len(exact)}_and_rejects_{11 * 1024 * 1024 + 1}_with_413", flush=True)


try:
    Path("/work").mkdir(exist_ok=True)
    globals()[SETTINGS["operation"]]()
except Exception as error:
    print("FAIL " + type(error).__name__ + ": " + str(error), flush=True)
    sys.exit(1)
