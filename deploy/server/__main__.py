"""CLI entry point for lorebay-server."""

import argparse
import os
import platform
import sys
from pathlib import Path

from helpers import fail

from server.commands import run_lorebayd, run_renew, run_replace_certificate, run_restart
from server.setup import run_setup


def _build_parser():
    parser = argparse.ArgumentParser(
        prog="lorebay-server",
        description="Set up and operate a self-hosted Lorebay server with Docker Compose.",
    )
    sub = parser.add_subparsers(dest="command", required=True)

    setup_cmd = sub.add_parser("setup", help="Set up Lorebay with Docker Compose and HTTPS.")
    setup_cmd.add_argument("--address", help="Web address, such as lorebay.example.com.")
    setup_cmd.add_argument("--admin", help="Username for the first Server admin.")
    setup_cmd.add_argument("--certificate", type=Path, help="Own TLS certificate PEM file.")
    setup_cmd.add_argument("--key", type=Path, help="Own TLS private key PEM file.")
    setup_cmd.add_argument("--archives", type=Path, help="Local directory holding release files.")
    setup_cmd.set_defaults(handler=run_setup)

    restart_cmd = sub.add_parser("restart", help="Check settings and restart the server.")
    restart_cmd.set_defaults(handler=run_restart)

    lorebayd_cmd = sub.add_parser(
        "lorebayd",
        add_help=False,
        help="Run a lorebayd command inside the running server container.",
    )
    lorebayd_cmd.add_argument("args", nargs=argparse.REMAINDER)
    lorebayd_cmd.set_defaults(handler=run_lorebayd)

    renew_cmd = sub.add_parser("renew", help="Renew the Let's Encrypt certificate if due.")
    renew_cmd.set_defaults(handler=run_renew)

    replace_cmd = sub.add_parser("replace-certificate", help="Replace the server's own TLS certificate.")
    replace_cmd.add_argument("certificate", type=Path, help="New TLS certificate PEM file.")
    replace_cmd.add_argument("key", type=Path, help="New TLS private key PEM file.")
    replace_cmd.set_defaults(handler=run_replace_certificate)
    return parser


def main():
    if sys.version_info < (3, 11):
        fail(f"Python 3.11 or later is required (found {platform.python_version()})")
    if sys.argv[1:2] == ["lorebayd"]:
        if os.geteuid() != 0:
            fail("Run it with sudo")
        return run_lorebayd(argparse.Namespace(args=sys.argv[2:]))
    args = _build_parser().parse_args()
    if os.geteuid() != 0:
        fail("Run it with sudo")
    return args.handler(args)


if __name__ == "__main__":
    raise SystemExit(main())
