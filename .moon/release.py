import hashlib
import json
import os
import platform
import re
import shutil
import subprocess
import sys
import tarfile
import tomllib
from pathlib import Path

from release_tools import build_server_script, install_tools


ROOT = Path(__file__).resolve().parent.parent
TARGETS = tomllib.loads((ROOT / "deny.toml").read_text())["graph"]["targets"]
EXECUTABLES = {"apps/cli": "lorebay", "services/daemon": "lorebayd"}


def run(*args, **kwargs):
    return subprocess.run(args, check=True, text=True, **kwargs)


def workspace_version():
    return tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]


def version():
    tag = os.environ["GITHUB_REF_NAME"]
    number = workspace_version()
    if not re.fullmatch(r"v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-[0-9A-Za-z]+(?:[.-][0-9A-Za-z]+)*)?", tag):
        raise SystemExit(f"Invalid release tag: {tag}")
    if tag != f"v{number}":
        raise SystemExit(f"Tag {tag} does not match workspace version {number}")
    run("bash", ".moon/check-skill-plugin.sh", "--check-version")
    print(f"Release version: {number}")
    return number


def deny(project):
    tools = install_tools()
    manifest = ROOT / project / "Cargo.toml"
    metadata = json.loads(run("cargo", "metadata", "--locked", "--format-version", "1", "--manifest-path", str(manifest), capture_output=True).stdout)
    # cargo-deny lacks a build-dependency filter; notices and checks share the normal graph.
    for node in metadata["resolve"]["nodes"]:
        node["deps"] = [d for d in node["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
        for dependency in node["deps"]:
            dependency["dep_kinds"] = [k for k in dependency["dep_kinds"] if k["kind"] is None]
        node["dependencies"] = [d["pkg"] for d in node["deps"]]
    for package in metadata["packages"]:
        package["dependencies"] = [d for d in package["dependencies"] if d["kind"] is None]
    directory = ROOT / "target" / "release-metadata" / project
    directory.mkdir(parents=True, exist_ok=True)
    graph = directory / "normal.json"
    graph.write_text(json.dumps(metadata))
    arguments = [tools["cargo-deny"], "--manifest-path", str(manifest), "--metadata-path", str(graph), "--config", str(ROOT / "deny.toml"), "--exclude-dev", "--locked", "check", "all"]
    if project == "apps/cli":
        # The shared policy includes allowances for dependencies outside the CLI graph.
        arguments.extend(("--allow", "license-not-encountered", "--allow", "advisory-not-detected"))
    run(*arguments)


def build(project):
    target = os.environ["RELEASE_TARGET"]
    if target not in TARGETS or not target.startswith(platform.machine().replace("arm64", "aarch64")):
        raise SystemExit(f"Release builds need a native Linux runner for {target}")
    environment = dict(os.environ)
    environment[f"CARGO_TARGET_{target.upper().replace('-', '_')}_LINKER"] = "musl-gcc"
    environment[f"CC_{target.replace('-', '_')}"] = "musl-gcc"
    if os.environ.get("GITHUB_REF_TYPE") == "tag":
        # A released server installs the plugin of its own tag; other builds name a ref or use `main`.
        environment["LOREBAY_SOURCE_REF"] = os.environ["GITHUB_REF_NAME"]
    run("cargo", "build", "--release", "--locked", "--manifest-path", str(ROOT / project / "Cargo.toml"), "--bin", EXECUTABLES[project], "--target", target, env=environment)


def setup():
    run("rustup", "target", "add", os.environ["RELEASE_TARGET"])
    run("sudo", "apt-get", "update")
    run("sudo", "apt-get", "install", "-y", "musl-tools", "cmake", "pkg-config", "skopeo")


def notices(project):
    target = os.environ["RELEASE_TARGET"]
    renderer = project == "libs/rust/renderer"
    if target not in TARGETS and not (renderer and target in ("x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu")):
        raise SystemExit(f"Unsupported release target: {target}")
    executable = "lorebay-renderer" if renderer else EXECUTABLES[project]
    tools = install_tools()
    directory = ROOT / "target" / "release-archives" / target / executable
    directory.mkdir(parents=True, exist_ok=True)
    allowed = tomllib.loads((ROOT / "deny.toml").read_text())["licenses"]["allow"]
    config = directory / "about.toml"
    config.write_text(f"accepted = {json.dumps(allowed)}\nignore-build-dependencies = true\nignore-dev-dependencies = true\nno-clearly-defined = true\n")
    template = directory / "notices.hbs"
    template.write_text("# Third-party notices\n\n{{#each licenses}}\n## {{{name}}}\n\n{{#each used_by}}- {{crate.name}} {{crate.version}}\n{{/each}}\n{{{text}}}\n\n{{/each}}")
    notices = directory / "THIRD-PARTY-NOTICES.txt"
    features = ["--features", "sidecar"] if renderer else []
    run(tools["cargo-about"], "generate", "--locked", "--fail", "--manifest-path", str(ROOT / project / "Cargo.toml"), *features, "--target", target, "--config", str(config), "--output-file", str(notices), str(template))
    if project == "services/daemon":
        # The server's binary holds these fonts and syntax definitions, whose licenses `cargo about` can't see.
        previews = ROOT / "libs/rust/core/src/domain/previews"
        with notices.open("a", encoding="utf-8") as output:
            for name in ("fonts/OFL.txt", "SYNTAX-NOTICES.txt"):
                output.write((previews / name).read_text(encoding="utf-8"))
    return directory


def package(project):
    number = workspace_version()
    target = os.environ["RELEASE_TARGET"]
    executable = EXECUTABLES[project]
    binary = ROOT / "target" / target / "release" / executable
    actual = run(str(binary), "--version", capture_output=True).stdout.strip()
    if actual != f"{executable} {number}":
        raise SystemExit(f"Unexpected executable version: {actual}")
    elf = run("readelf", "-l", "-d", str(binary), capture_output=True).stdout
    if "INTERP" in elf or "(NEEDED)" in elf:
        raise SystemExit(f"Executable is not static: {binary}")
    directory = notices(project)
    shutil.copy2(binary, directory / executable)
    shutil.copy2(ROOT / "LICENSE", directory / "LICENSE")
    archive = directory.parent / f"{executable}-{target}.tar.gz"
    with tarfile.open(archive, "w:gz") as output:
        for name in (executable, "LICENSE", "THIRD-PARTY-NOTICES.txt"):
            output.add(directory / name, arcname=name)
    print(f"Packaged {archive.name}: {actual}; static ELF")


def deployment_metadata(member):
    member.uid = member.gid = 0
    member.uname = member.gname = ""
    member.mode = 0o755 if member.isdir() or member.mode & 0o111 else 0o644
    return member


def assets():
    directory = ROOT / "target/release-archives"
    directory.mkdir(parents=True, exist_ok=True)
    with tarfile.open(directory / "lorebay-deploy.tar.gz", "w:gz") as archive:
        archive.add(ROOT / "deploy", arcname="deploy", filter=deployment_metadata)
        archive.add(
            ROOT / "docs/server/keep-running/back-up-and-restore.md",
            arcname="docs/server/keep-running/back-up-and-restore.md",
            filter=deployment_metadata,
        )
    script = directory / "lorebay-server"
    build_server_script(ROOT, script)
    archives = sorted(directory.glob("*.tar.gz"))
    if len(archives) != 6:
        raise SystemExit("Expected four executable archives, the web archive and the deployment bundle")
    downloads = sorted([*archives, script], key=lambda p: p.name)
    checksums = []
    for item in downloads:
        with item.open("rb") as source:
            checksums.append(f"{hashlib.file_digest(source, 'sha256').hexdigest()}  {item.name}\n")
    (directory / "SHA256SUMS").write_text("".join(checksums))


def publish():
    number = version()
    directory = ROOT / "target" / "release-archives"
    expected = sorted(
        [f"{name}-{target}.tar.gz" for name in EXECUTABLES.values() for target in TARGETS]
        + [
            "lorebay-web-x86_64-unknown-linux-gnu.tar.gz",
            "lorebay-deploy.tar.gz",
            "lorebay-server",
        ]
    )
    downloads = sorted(
        [p for p in directory.iterdir() if p.is_file() and (p.name.endswith(".tar.gz") or p.name == "lorebay-server")],
        key=lambda p: p.name,
    )
    if [d.name for d in downloads] != expected:
        raise SystemExit(f"Unexpected release downloads; expected: {expected}")
    checksums = directory / "SHA256SUMS"
    if not checksums.is_file():
        raise SystemExit("Release checksums must be prepared and attested first")
    tag = f"v{number}"
    repository = os.environ["GITHUB_REPOSITORY"]
    pages = json.loads(run("gh", "api", "--paginate", "--slurp", f"repos/{repository}/releases?per_page=100", capture_output=True).stdout)
    if any(release["tag_name"] == tag for page in pages for release in page):
        raise SystemExit(f"A release already exists for {tag}; refusing to replace it")
    arguments = ["gh", "release", "create", tag, "--repo", repository, "--verify-tag", "--draft", "--generate-notes", "--title", tag, "--notes", f"Lorebay {number}. Review the archives, deployment bundle, image and SHA256SUMS before publishing."]
    if "-" in number:
        arguments.append("--prerelease")
    run(*arguments, *(str(d) for d in downloads), str(checksums))


if __name__ == "__main__":
    os.chdir(ROOT)
    try:
        {"version": version, "deny": deny, "setup": setup, "build": build, "notices": notices, "package": package, "assets": assets, "publish": publish}[sys.argv[1]](*sys.argv[2:])
    except subprocess.CalledProcessError as error:
        raise SystemExit(error.returncode) from None
