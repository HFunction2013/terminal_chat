#!/usr/bin/env python3
"""Validate every plugin's commands.yaml and translations.toml against schemas/.

Run locally with `python3 scripts/validate_schemas.py`; CI runs the same script so
editors and pipeline agree on what a valid command tree or dictionary looks like.
"""

from __future__ import annotations

import json
import sys
import tomllib
from pathlib import Path

import jsonschema
import yaml

ROOT = Path(__file__).resolve().parent.parent
SCHEMAS = ROOT / "schemas"


def load_schema(name: str) -> dict:
    return json.loads((SCHEMAS / name).read_text(encoding="utf-8"))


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
        data = tomllib.loads(path.read_text(encoding="utf-8"))
        try:
            jsonschema.validate(data, translation_schema)
        except jsonschema.ValidationError as err:
            print(f"{path.relative_to(ROOT)}: {err.message}", file=sys.stderr)
            failures += 1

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
