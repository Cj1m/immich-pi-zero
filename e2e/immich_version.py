#!/usr/bin/env python3
"""Print the Immich version this server reports, which tracks the bundled web UI."""

from __future__ import annotations

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "server" / "src" / "http.rs"


def version() -> str:
    text = SOURCE.read_text()
    match = re.search(
        r'async fn version\(\) -> Response \{\s*json_ok\(json!\(\{\s*'
        r'"major":\s*(\d+),\s*"minor":\s*(\d+),\s*"patch":\s*(\d+),',
        text,
        re.S,
    )
    if not match:
        raise SystemExit(f"could not read Immich version from {SOURCE}")
    return f"{match.group(1)}.{match.group(2)}.{match.group(3)}"


if __name__ == "__main__":
    print(version())
