#!/usr/bin/env python3
"""
Entry point for test runner
Maintains backward compatibility with the original location at repo root
"""

import sys

from tests.run_tests import main

if __name__ == "__main__":
    sys.exit(main())
