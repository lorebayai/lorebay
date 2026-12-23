import platform


ARCHITECTURE = {"arm64": "aarch64", "amd64": "x86_64"}.get(platform.machine(), platform.machine())
TARGET = f"{ARCHITECTURE}-unknown-linux-musl"
WEB_ARCHIVE = "lorebay-web-x86_64-unknown-linux-gnu.tar.gz"
NATIVE_ARCHIVES = tuple(f"{name}-{TARGET}.tar.gz" for name in ("lorebay", "lorebayd")) + (
    (WEB_ARCHIVE,) if ARCHITECTURE == "x86_64" else ()
)
