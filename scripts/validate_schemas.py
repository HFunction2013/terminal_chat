#!/usr/bin/env python3
"""Validate every plugin's commands.yaml and translations.toml against schemas/.

Run locally with `python3 scripts/validate_schemas.py`; CI runs the same script so
editors and pipeline agree on what a valid command tree or dictionary looks like.
"""

from __future__ import annotations

import json
import re
import sys
import tomllib
from pathlib import Path

import jsonschema
import yaml

ROOT = Path(__file__).resolve().parent.parent
SCHEMAS = ROOT / "schemas"

# Locales every shipped dictionary must carry.
LOCALES = ("en", "zh", "zh-tw", "ja")

# Test-only probes intentionally leave a locale empty to exercise the en
# fallback inside the generated lookup; no handler references them.
PROBE_KEYS = {"srv.test.zh_fallback_probe"}

# Interpolation placeholders kept stable across languages (e.g. `{name}`).
PLACEHOLDER_RE = re.compile(r"\{[A-Za-z0-9_]+\}")

# Host dictionaries compiled into cli/srv, plus plugin dictionaries registered
# into the core DICT. All of them are checked for four-locale completeness.
I18N_DICTIONARIES = [
    ROOT / "crates" / "cli" / "translations.toml",
    ROOT / "crates" / "srv" / "translations.toml",
    *(p for p in ROOT.glob("crates/**/translations.toml") if p.parent.name not in {"cli", "srv"}),
]


def load_schema(name: str) -> dict:
    return json.loads((SCHEMAS / name).read_text(encoding="utf-8"))


def walk_entries(node: dict, prefix: str, failures: list[str], path: Path) -> None:
    """Recursively check every translation entry carries a non-empty string per locale.

    A node may carry locale keys and nested child entries at the same level, so
    the child tables are still descended after checking the locale strings.
    """
    if any(key in LOCALES for key in node):
        placeholder_sets: dict[str, set[str]] = {}
        for locale in LOCALES:
            value = node.get(locale)
            if not isinstance(value, str) or value == "":
                if prefix in PROBE_KEYS:
                    continue
                failures.append(
                    f"{path.relative_to(ROOT)}: [{prefix}] missing or empty {locale}"
                )
            else:
                placeholder_sets[locale] = set(PLACEHOLDER_RE.findall(value))
        if prefix not in PROBE_KEYS:
            reference = placeholder_sets.get("en", set())
            for locale in LOCALES:
                if placeholder_sets.get(locale) != reference:
                    failures.append(
                        f"{path.relative_to(ROOT)}: [{prefix}] {locale} placeholders "
                        f"{sorted(placeholder_sets.get(locale, set()))} do not match en "
                        f"{sorted(reference)}"
                    )
    for key, value in node.items():
        if key in LOCALES or not isinstance(value, dict):
            continue
        child_prefix = f"{prefix}.{key}" if prefix else key
        walk_entries(value, child_prefix, failures, path)


def main() -> int:
    command_schema = load_schema("commands.schema.json")
    translation_schema = load_schema("translations.schema.json")
    init_schema = load_schema("tcsrvinit.schema.json")
    failures = 0

    for path in sorted(ROOT.glob("crates/**/commands.yaml")):
        data = yaml.safe_load(path.read_text(encoding="utf-8"))
        try:
            jsonschema.validate(data, command_schema)
        except jsonschema.ValidationError as err:
            print(f"{path.relative_to(ROOT)}: {err.message}", file=sys.stderr)
            failures += 1

    for path in sorted(ROOT.glob("crates/**/translations.toml")):
        if path.parent.name in {"cli", "srv"}:
            continue
        data = tomllib.loads(path.read_text(encoding="utf-8"))
        try:
            jsonschema.validate(data, translation_schema)
        except jsonschema.ValidationError as err:
            print(f"{path.relative_to(ROOT)}: {err.message}", file=sys.stderr)
            failures += 1

    locale_failures: list[str] = []
    for path in I18N_DICTIONARIES:
        data = tomllib.loads(path.read_text(encoding="utf-8"))
        walk_entries(data, "", locale_failures, path)
    if locale_failures:
        for failure in locale_failures:
            print(failure, file=sys.stderr)
        failures += len(locale_failures)

    for path in sorted(ROOT.glob("examples/tcsrvinit.toml")) + sorted(ROOT.glob("crates/**/tcsrvinit.toml")):
        data = tomllib.loads(path.read_text(encoding="utf-8"))
        try:
            jsonschema.validate(data, init_schema)
        except jsonschema.ValidationError as err:
            print(f"{path.relative_to(ROOT)}: {err.message}", file=sys.stderr)
            failures += 1

    if failures:
        print(f"{failures} schema violation(s)", file=sys.stderr)
        return 1
    print("schemas: all manifests valid")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
