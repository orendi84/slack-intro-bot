"""Pytest hooks: set test env before any application modules are imported."""

import os

# Relative dir under repo root; conftest runs before test module collection.
os.environ.setdefault("OUTPUT_DIRECTORY", "welcome_messages")