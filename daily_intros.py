#!/usr/bin/env python3
"""
Entry point for daily_intros script
Maintains backward compatibility with the original location
"""

import importlib.util
import os
import sys

_SRC_PATH = os.path.join(os.path.dirname(os.path.abspath(__file__)), "src", "daily_intros.py")
_SRC_MODULE_NAME = "_slack_intro_src_daily_intros"


def _src_module():
    if _SRC_MODULE_NAME in sys.modules:
        return sys.modules[_SRC_MODULE_NAME]
    src_dir = os.path.join(os.path.dirname(os.path.abspath(__file__)), "src")
    for path in (src_dir, os.path.join(src_dir, "dual_mode")):
        if path not in sys.path:
            sys.path.insert(0, path)
    spec = importlib.util.spec_from_file_location(_SRC_MODULE_NAME, _SRC_PATH)
    mod = importlib.util.module_from_spec(spec)
    sys.modules[_SRC_MODULE_NAME] = mod
    spec.loader.exec_module(mod)
    return mod


def __getattr__(name):
    return getattr(_src_module(), name)


def main(*args, **kwargs):
    return _src_module().main(*args, **kwargs)


if __name__ == "__main__":
    main()
