import hashlib
import json
import pwd
import sys
from pathlib import Path


def snapshot(*args):
    exclude_db = False
    data_dir = Path("/srv/data")
    paths = []
    iterator = iter(args)
    for arg in iterator:
        if arg == "--exclude-db":
            exclude_db = True
        elif arg == "--data":
            data_dir = Path(next(iterator))
        else:
            paths.append(arg)
    if not paths:
        paths = [
            "/etc/lorebay",
            "/opt/lorebay",
            "/etc/nginx/lorebay-tls",
            "/etc/systemd/system/lorebay.service",
            "/etc/systemd/system/lorebay-web.service",
            "/etc/nginx/conf.d",
            str(data_dir),
        ]
    blobs = data_dir / "blobs/lorebay"
    items = {}
    for name in paths:
        path = Path(name)
        children = sorted(path.rglob("*")) if path.is_dir() else []
        for entry in [path, *children]:
            # A running mark write stages a temporary file before linking it under marks.
            if exclude_db and (
                entry.is_relative_to(blobs / "marks")
                or (entry.parent == blobs / ".writes" and entry.name.startswith(".tmp"))
            ):
                continue
            if exclude_db and entry.parent == data_dir:
                if entry.name.startswith("lorebay.sqlite3-"):
                    continue
                if entry.name == "lorebay.sqlite3":
                    stat = entry.lstat()
                    items[str(entry)] = [stat.st_mode, stat.st_uid, stat.st_gid, stat.st_ino]
                    continue
            if not entry.exists() and not entry.is_symlink():
                continue
            stat = entry.lstat()
            content = None
            if entry.is_symlink():
                content = entry.readlink().as_posix()
            elif entry.is_file():
                content = hashlib.sha256(entry.read_bytes()).hexdigest()
            items[str(entry)] = [stat.st_mode, stat.st_uid, stat.st_gid, content]
    items["user"] = [user.pw_name for user in pwd.getpwall() if user.pw_name == "lorebay"]
    print(json.dumps(items, sort_keys=True))


def tamper(path, archive):
    path = Path(path)
    lines = ["0" * 64 + line[64:] if line.endswith("  " + archive) else line for line in path.read_text().splitlines()]
    path.write_text("\n".join(lines) + "\n")


def hosts(domain, address):
    path = Path("/etc/hosts")
    lines = [line for line in path.read_text().splitlines() if domain not in line.split()[1:]]
    path.write_text("\n".join([*lines, address + " " + domain]) + "\n")


if __name__ == "__main__":
    {"snapshot": snapshot, "tamper": tamper, "hosts": hosts}[sys.argv[1]](*sys.argv[2:])
