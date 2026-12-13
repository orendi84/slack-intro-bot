"""Shared test path setup for pytest and unittest."""

from __future__ import annotations

import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent


def configure_test_paths() -> Path:
    """Insert src package paths ahead of repo root to avoid root shim circular imports."""
    paths = (
        REPO_ROOT / "src",
        REPO_ROOT / "src" / "security",
        REPO_ROOT / "src" / "dual_mode",
    )
    for path in reversed(paths):
        path_str = str(path)
        if path_str in sys.path:
            sys.path.remove(path_str)
        sys.path.insert(0, path_str)
    return REPO_ROOT


configure_test_paths()
