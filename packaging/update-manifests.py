#!/usr/bin/env python3
"""Update Scoop and Homebrew manifests with release version and SHA-256 checksums."""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

SHA256_RE = re.compile(r"^[0-9a-f]{64}$")
VERSION_RE = re.compile(r"^\d+\.\d+\.\d+(?:[.-][0-9A-Za-z.-]+)?$")
RELEASE_BASE = "https://github.com/abdullahgharib/markdown-studio/releases/download"


def validate_sha256(value: str, label: str) -> str:
    cleaned = value.strip().lower()
    if not SHA256_RE.match(cleaned):
        raise ValueError(f"{label} must be a 64-character lowercase hex SHA-256, got: {value!r}")
    return cleaned


def validate_version(value: str) -> str:
    cleaned = value.strip().lstrip("v")
    if not VERSION_RE.match(cleaned):
        raise ValueError(f"version must look like X.Y.Z, got: {value!r}")
    return cleaned


def update_scoop_manifest(path: Path, version: str, win_zip_sha256: str) -> None:
    data = json.loads(path.read_text(encoding="utf-8"))
    data["version"] = version
    arch64 = data["architecture"]["64bit"]
    arch64["url"] = f"{RELEASE_BASE}/v{version}/Markdown-Studio-windows-x86_64.zip"
    arch64["hash"] = win_zip_sha256
    path.write_text(json.dumps(data, indent=4) + "\n", encoding="utf-8")


def replace_block_sha256(text: str, block_header: str, new_sha256: str) -> str:
    pattern = re.compile(
        rf"({re.escape(block_header)}.*?^\s*sha256\s+\")([^\"]+)(\")",
        re.DOTALL | re.MULTILINE,
    )
    updated, count = pattern.subn(rf"\g<1>{new_sha256}\g<3>", text, count=1)
    if count != 1:
        raise ValueError(f"Failed to locate unique sha256 inside {block_header!r} block")
    return updated


def update_homebrew_formula(
    path: Path, version: str, macos_sha256: str, linux_sha256: str
) -> None:
    text = path.read_text(encoding="utf-8")
    text, ver_count = re.subn(
        r'^(\s*version\s+")[^"]+(")',
        rf'\g<1>{version}\g<2>',
        text,
        count=1,
        flags=re.MULTILINE,
    )
    if ver_count != 1:
        raise ValueError("Failed to locate unique version line in Homebrew formula")

    text = replace_block_sha256(text, "on_macos do", macos_sha256)
    text = replace_block_sha256(text, "on_linux do", linux_sha256)
    path.write_text(text, encoding="utf-8")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", required=True, help="Release version (e.g. 0.8.11)")
    parser.add_argument("--win-zip-sha256", required=True, help="SHA-256 of Windows zip")
    parser.add_argument("--macos-sha256", required=True, help="SHA-256 of macOS universal tar.gz")
    parser.add_argument("--linux-sha256", required=True, help="SHA-256 of Linux x86_64 tar.gz")
    parser.add_argument(
        "--scoop-path",
        type=Path,
        default=Path("bucket/markdown-studio.json"),
        help="Path to Scoop manifest JSON",
    )
    parser.add_argument(
        "--formula-path",
        type=Path,
        default=Path("Formula/markdown-studio.rb"),
        help="Path to Homebrew formula Ruby file",
    )
    args = parser.parse_args()

    version = validate_version(args.version)
    win_sha = validate_sha256(args.win_zip_sha256, "--win-zip-sha256")
    macos_sha = validate_sha256(args.macos_sha256, "--macos-sha256")
    linux_sha = validate_sha256(args.linux_sha256, "--linux-sha256")

    update_scoop_manifest(args.scoop_path, version, win_sha)
    update_homebrew_formula(args.formula_path, version, macos_sha, linux_sha)
    print(f"Updated {args.scoop_path} and {args.formula_path} for v{version}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
