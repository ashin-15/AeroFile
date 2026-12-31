#!/usr/bin/env python3
"""Generate third-party license notices for AeroFile Linux or Android builds.

Uses only the Python standard library, `cargo metadata`, and (for Android)
Gradle's resolved runtime classpath and local Maven POM cache.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

TARGET_BY_PLATFORM = {
    "linux": "x86_64-unknown-linux-gnu",
    "android": "aarch64-linux-android",
}

LICENSE_FILE_RE = re.compile(
    r"^(license|licence|copying|copyright|notice|unlicense)([._-].*)?$",
    re.IGNORECASE,
)


def strip_path_leaks(text: str) -> str:
    """Ensure local home directory paths never appear in generated notices."""
    home = str(Path.home())
    if home and home in text:
        text = text.replace(home, "<home>")
    return text


def collect_rust_packages(target: str) -> list[dict]:
    cmd = [
        "cargo",
        "metadata",
        "--locked",
        "--format-version",
        "1",
        "--filter-platform",
        target,
    ]
    result = subprocess.run(cmd, cwd=ROOT, check=True, capture_output=True, text=True)
    meta = json.loads(result.stdout)

    packages_by_id = {p["id"]: p for p in meta["packages"]}
    resolve = meta.get("resolve") or {}
    nodes_by_id = {n["id"]: n for n in resolve.get("nodes", [])}

    root_id = resolve.get("root")
    if not root_id:
        for pkg in meta["packages"]:
            if pkg["name"] == "aerofile" and pkg["source"] is None:
                root_id = pkg["id"]
                break
    if not root_id:
        raise RuntimeError("Could not locate aerofile root package in cargo metadata")

    # Walk only normal and build dependencies (exclude dev-only dependencies).
    visited: set[str] = set()
    stack = [root_id]
    while stack:
        pkg_id = stack.pop()
        if pkg_id in visited:
            continue
        visited.add(pkg_id)
        node = nodes_by_id.get(pkg_id)
        if not node:
            continue
        for dep in node.get("deps", []):
            dep_kinds = dep.get("dep_kinds", [])
            if not dep_kinds:
                include = True
            else:
                include = any(
                    dk.get("kind") in (None, "build") for dk in dep_kinds
                )
            if include:
                stack.append(dep["pkg"])

    external = []
    for pkg_id in visited:
        pkg = packages_by_id[pkg_id]
        if pkg.get("source") is None:
            continue
        external.append(pkg)

    external.sort(key=lambda p: (p["name"].lower(), p["version"]))
    return external


def read_crate_license_texts(pkg: dict) -> list[tuple[str, str]]:
    manifest_dir = Path(pkg["manifest_path"]).parent
    found: list[tuple[str, str]] = []
    seen_names: set[str] = set()

    declared = pkg.get("license_file")
    if declared:
        declared_path = manifest_dir / declared
        if declared_path.is_file():
            seen_names.add(declared_path.name.lower())
            found.append(
                (declared_path.name, declared_path.read_text(encoding="utf-8", errors="replace"))
            )

    if manifest_dir.is_dir():
        for entry in sorted(manifest_dir.iterdir(), key=lambda p: p.name.lower()):
            if not entry.is_file():
                continue
            if entry.name.lower() in seen_names:
                continue
            if LICENSE_FILE_RE.match(entry.name):
                if entry.stat().st_size > 256 * 1024:
                    continue
                seen_names.add(entry.name.lower())
                found.append(
                    (entry.name, entry.read_text(encoding="utf-8", errors="replace"))
                )
    return found


def parse_gradle_runtime_deps() -> list[tuple[str, str, str]]:
    android_dir = ROOT / "android"
    cmd = [
        str(android_dir / "gradlew"),
        "--quiet",
        "--no-daemon",
        ":app:dependencies",
        "--configuration",
        "releaseRuntimeClasspath",
    ]
    result = subprocess.run(cmd, cwd=android_dir, check=True, capture_output=True, text=True)

    dep_re = re.compile(
        r"([A-Za-z0-9_.\-]+):([A-Za-z0-9_.\-]+):([A-Za-z0-9_.\-+]+)(?:\s*->\s*([A-Za-z0-9_.\-+]+))?"
    )
    coords: set[tuple[str, str, str]] = set()
    for line in result.stdout.splitlines():
        if not ("--- " in line or "+--- " in line or "\\--- " in line):
            continue
        if "(*)" in line or "(n)" in line or "(c)" in line:
            pass
        match = dep_re.search(line)
        if not match:
            continue
        group, artifact, version, resolved = match.groups()
        final_version = resolved or version
        # Skip project references or BOM constraints with no version.
        if not final_version:
            continue
        coords.add((group, artifact, final_version))

    return sorted(coords, key=lambda c: (c[0].lower(), c[1].lower(), c[2]))


def find_pom_metadata(group: str, artifact: str, version: str, gradle_home: Path) -> dict:
    info: dict = {"name": f"{group}:{artifact}", "licenses": [], "url": ""}
    pom_dir = gradle_home / "caches" / "modules-2" / "files-2.1" / group / artifact / version
    if not pom_dir.is_dir():
        return info
    poms = sorted(pom_dir.rglob("*.pom"))
    if not poms:
        return info
    try:
        tree = ET.parse(poms[0])
        root = tree.getroot()
    except ET.ParseError:
        return info

    def strip_ns(tag: str) -> str:
        return tag.split("}", 1)[-1] if "}" in tag else tag

    for child in root:
        tag = strip_ns(child.tag)
        if tag == "name" and child.text and child.text.strip():
            info["name"] = child.text.strip()
        elif tag == "url" and child.text and child.text.strip():
            info["url"] = child.text.strip()
        elif tag == "licenses":
            for lic in child:
                if strip_ns(lic.tag) != "license":
                    continue
                lic_name = ""
                lic_url = ""
                for lf in lic:
                    ltag = strip_ns(lf.tag)
                    if ltag == "name" and lf.text:
                        lic_name = lf.text.strip()
                    elif ltag == "url" and lf.text:
                        lic_url = lf.text.strip()
                if lic_name or lic_url:
                    info["licenses"].append((lic_name, lic_url))
    return info


def build_notices(platform: str, include_gradle: bool) -> str:
    target = TARGET_BY_PLATFORM[platform]
    lines: list[str] = [
        f"AeroFile Third-Party Notices ({platform})",
        "=" * 48,
        "",
        "AeroFile itself is licensed under the MIT License (see LICENSE).",
        "The bundled JetBrains Mono Nerd Font files are licensed under the SIL Open Font License 1.1 (see OFL.txt).",
        "",
        "This file lists third-party components included in this build.",
        "",
    ]

    if platform == "android":
        lines.extend(
            [
                "Bundled Native Runtime",
                "-" * 22,
                "libc++_shared.so (Android NDK)",
                "License: Apache-2.0 WITH LLVM-exception",
                "",
            ]
        )
        if include_gradle:
            gradle_home = Path(
                os.environ.get("GRADLE_USER_HOME", str(Path.home() / ".gradle"))
            )
            coords = parse_gradle_runtime_deps()
            lines.extend(
                [
                    "Android Runtime Dependencies (Gradle)",
                    "-" * 37,
                    f"Count: {len(coords)}",
                    "",
                ]
            )
            for group, artifact, version in coords:
                meta = find_pom_metadata(group, artifact, version, gradle_home)
                lines.append(f"- {group}:{artifact}:{version}")
                if meta["name"] and meta["name"] != f"{group}:{artifact}":
                    lines.append(f"  Name: {meta['name']}")
                if meta["url"]:
                    lines.append(f"  URL: {meta['url']}")
                if meta["licenses"]:
                    lic_desc = "; ".join(
                        f"{n} ({u})" if u else n for n, u in meta["licenses"]
                    )
                    lines.append(f"  License: {lic_desc}")
                else:
                    lines.append("  License: See artifact POM/metadata")
            lines.append("")

    rust_pkgs = collect_rust_packages(target)
    lines.extend(
        [
            f"Rust Dependencies ({target})",
            "-" * (20 + len(target)),
            f"Count: {len(rust_pkgs)}",
            "",
        ]
    )

    for pkg in rust_pkgs:
        name = pkg["name"]
        version = pkg["version"]
        lic = pkg.get("license") or "See license file below"
        repo = pkg.get("repository") or ""
        lines.append(f"### {name} {version}")
        lines.append(f"License: {lic}")
        if repo:
            lines.append(f"Repository: {repo}")
        texts = read_crate_license_texts(pkg)
        if texts:
            for fname, body in texts:
                lines.append(f"--- {fname} ---")
                lines.append(strip_path_leaks(body.strip()))
        lines.append("")

    return strip_path_leaks("\n".join(lines).rstrip() + "\n")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--platform",
        choices=sorted(TARGET_BY_PLATFORM),
        required=True,
        help="Target platform to generate notices for",
    )
    parser.add_argument(
        "--output",
        type=Path,
        required=True,
        help="Path to write the generated notices file",
    )
    parser.add_argument(
        "--skip-gradle",
        action="store_true",
        help="Skip Gradle runtime classpath inspection for Android",
    )
    args = parser.parse_args()

    content = build_notices(args.platform, include_gradle=not args.skip_gradle)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(content, encoding="utf-8")
    print(f"Wrote {args.output} ({len(content.encode('utf-8'))} bytes)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
