#!/usr/bin/env python3
"""Check that every workspace crate follows the repository layout rules.

Run from anywhere inside the repository: python3 .github/scripts/check_layout.py

Every workspace member must:
  - live in crates/<package name>/;
  - inherit edition, rust-version, license and repository from the workspace,
    and opt into the workspace lints ([lints] workspace = true);
  - depend on sibling crates through [workspace.dependencies], never through a
    `path` of its own.
Every published member must also:
  - set description, documentation and readme, with the readme file present;
  - carry LICENSE-APACHE and LICENSE-MIT that match the root files;
  - belong to exactly one release line in .github/workflows/release.yml.
"""

import json
import pathlib
import re
import subprocess
import sys
import tomllib

ROOT = pathlib.Path(__file__).resolve().parents[2]
INHERITED = ("edition", "rust-version", "license", "repository")
REQUIRED_WHEN_PUBLISHED = ("description", "documentation", "readme")
LICENSES = ("LICENSE-APACHE", "LICENSE-MIT")
DEP_TABLES = ("dependencies", "dev-dependencies", "build-dependencies")


def dependency_tables(manifest):
    for table in DEP_TABLES:
        yield table, manifest.get(table, {})
    for target, spec in manifest.get("target", {}).items():
        for table in DEP_TABLES:
            yield f"target.{target}.{table}", spec.get(table, {})


def release_lines():
    text = (ROOT / ".github/workflows/release.yml").read_text()
    lines = {}
    for match in re.finditer(r'echo "line=(\w+)".*?echo "crates=([^"]*)"', text, re.S):
        lines[match.group(1)] = match.group(2).split()
    return lines


def main():
    metadata = json.loads(subprocess.run(
        ["cargo", "metadata", "--no-deps", "--format-version", "1"],
        cwd=ROOT, check=True, capture_output=True, text=True,
    ).stdout)
    lines = release_lines()
    errors = []

    published = set()
    for package in metadata["packages"]:
        name = package["name"]
        manifest_path = pathlib.Path(package["manifest_path"])
        crate_dir = manifest_path.parent
        expected = ROOT / "crates" / name / "Cargo.toml"
        if manifest_path != expected:
            errors.append(f"{name}: manifest is {manifest_path.relative_to(ROOT)}, expected crates/{name}/Cargo.toml")

        manifest = tomllib.loads(manifest_path.read_text())
        pkg = manifest.get("package", {})
        for key in INHERITED:
            if pkg.get(key) != {"workspace": True}:
                errors.append(f"{name}: set `{key}.workspace = true`")
        if manifest.get("lints") != {"workspace": True}:
            errors.append(f"{name}: add `[lints] workspace = true`")
        for table, deps in dependency_tables(manifest):
            for dep, spec in deps.items():
                if isinstance(spec, dict) and "path" in spec:
                    errors.append(
                        f"{name}: [{table}] {dep} uses `path`; declare it in the root "
                        f"[workspace.dependencies] and use `{dep}.workspace = true`"
                    )

        if package["publish"] == []:
            continue
        published.add(name)
        for key in REQUIRED_WHEN_PUBLISHED:
            if not package.get(key):
                errors.append(f"{name}: published crate must set `{key}`")
        if package.get("readme") and not (crate_dir / package["readme"]).is_file():
            errors.append(f"{name}: readme {package['readme']} does not exist")
        for licence in LICENSES:
            path = crate_dir / licence
            if not path.is_file():
                errors.append(f"{name}: {licence} is missing or a dangling link (link it to ../../{licence})")
            elif path.read_bytes() != (ROOT / licence).read_bytes():
                errors.append(f"{name}: {licence} differs from the root {licence}")

    seen = {}
    for line, crates in lines.items():
        for crate in crates:
            seen.setdefault(crate, []).append(line)
            if crate not in published:
                errors.append(f"release.yml: line `{line}` lists {crate}, which is not a published workspace crate")
    for crate in sorted(published):
        owners = seen.get(crate, [])
        if len(owners) != 1:
            where = ", ".join(owners) if owners else "none"
            errors.append(f"{crate}: must belong to exactly one release line in release.yml (found: {where})")

    if errors:
        print("Layout check failed:", file=sys.stderr)
        for error in errors:
            print(f"  - {error}", file=sys.stderr)
        return 1
    print(f"Layout check passed: {len(metadata['packages'])} crates, {len(published)} published, "
          f"{len(lines)} release lines.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
