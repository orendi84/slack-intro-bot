#!/usr/bin/env python3
"""
Test Runner for Slack Intro Bot

Comprehensive test suite runner with coverage reporting and detailed output.
"""

import subprocess
import sys
import time
import unittest
from pathlib import Path

from tests.conftest import configure_test_paths

LINT_TARGETS = [
    "src",
    "tests",
    "daily_intros.py",
    "intro_extraction.py",
    "run_tests.py",
]


def _project_root() -> Path:
    return Path(__file__).resolve().parent.parent


def _prepend_src_paths(project_root: Path) -> None:
    configure_test_paths()


def run_tests():
    """Run all tests with detailed reporting"""
    print("🧪 Starting Slack Intro Bot Test Suite")
    print("=" * 50)

    project_root = _project_root()
    _prepend_src_paths(project_root)

    loader = unittest.TestLoader()
    start_dir = project_root / "tests"
    suite = loader.discover(str(start_dir), pattern="test_*.py")

    runner = unittest.TextTestRunner(
        verbosity=2,
        descriptions=True,
        failfast=False,
    )

    start_time = time.time()
    result = runner.run(suite)
    end_time = time.time()

    print("\n" + "=" * 50)
    print("📊 Test Results Summary")
    print("=" * 50)
    print(f"⏱️  Total time: {end_time - start_time:.2f} seconds")
    print(f"✅ Tests run: {result.testsRun}")
    print(f"❌ Failures: {len(result.failures)}")
    print(f"🚨 Errors: {len(result.errors)}")
    print(f"⏭️  Skipped: {len(result.skipped) if hasattr(result, 'skipped') else 0}")

    if result.failures:
        print("\n❌ Test Failures:")
        for test, traceback in result.failures:
            print(f"  - {test}: {traceback.split('AssertionError:')[-1].strip()}")

    if result.errors:
        print("\n🚨 Test Errors:")
        for test, traceback in result.errors:
            last_line = traceback.split("\n")[-2].strip()
            print(f"  - {test}: {last_line}")

    if result.wasSuccessful():
        print("\n🎉 All tests passed!")
        return 0
    print(f"\n💥 {len(result.failures + result.errors)} test(s) failed!")
    return 1


def run_coverage():
    """Run tests with coverage reporting"""
    try:
        import coverage
    except ImportError:
        print("⚠️  Coverage not available. Install with: pip install coverage")
        return run_tests()

    print("📊 Running tests with coverage...")
    project_root = _project_root()
    _prepend_src_paths(project_root)

    cov = coverage.Coverage(source=[str(project_root / "src")])
    cov.start()

    exit_code = run_tests()

    cov.stop()
    cov.save()

    print("\n📈 Coverage Report:")
    cov.report()

    cov.html_report(directory=str(project_root / "htmlcov"))
    cov.xml_report(outfile=str(project_root / "coverage.xml"))
    print("\n📄 HTML coverage report generated in 'htmlcov/' directory")
    print("📄 XML coverage report generated at 'coverage.xml'")

    return exit_code


def run_specific_test(test_name):
    """Run a specific test module"""
    print(f"🎯 Running specific test: {test_name}")

    project_root = _project_root()
    _prepend_src_paths(project_root)

    loader = unittest.TestLoader()
    suite = loader.loadTestsFromName(f"tests.{test_name}")

    runner = unittest.TextTestRunner(verbosity=2)
    result = runner.run(suite)

    return 0 if result.wasSuccessful() else 1


def lint_code():
    """Run code linting"""
    print("🔍 Running code linting...")
    project_root = _project_root()

    lint_paths = [str(project_root / target) for target in LINT_TARGETS]

    try:
        black_result = subprocess.run(
            ["black", "--check", "--line-length=100", *lint_paths],
            capture_output=True,
            text=True,
            cwd=project_root,
        )
        if black_result.returncode != 0:
            print("❌ Black formatting check failed:")
            if black_result.stdout:
                print(black_result.stdout)
            if black_result.stderr:
                print(black_result.stderr)
            return 1

        flake8_result = subprocess.run(
            [
                "flake8",
                "--select=E9,F63,F7,F82",
                "--max-line-length=100",
                *lint_paths,
            ],
            capture_output=True,
            text=True,
            cwd=project_root,
        )
        if flake8_result.returncode != 0:
            print("❌ Flake8 check failed:")
            if flake8_result.stdout:
                print(flake8_result.stdout)
            if flake8_result.stderr:
                print(flake8_result.stderr)
            return 1

        print("✅ Code linting passed!")
        return 0
    except FileNotFoundError as exc:
        print(f"❌ Lint tool not available: {exc}")
        return 1


def main():
    """Main test runner entry point"""
    if len(sys.argv) > 1:
        command = sys.argv[1].lower()

        if command == "coverage":
            return run_coverage()
        if command == "lint":
            return lint_code()
        if command == "all":
            lint_result = lint_code()
            test_result = run_tests()
            return max(lint_result, test_result)
        if command.startswith("test_"):
            return run_specific_test(command)
        print(f"❌ Unknown command: {command}")
        print("Available commands: coverage, lint, all, test_<name>")
        return 1
    return run_tests()


if __name__ == "__main__":
    sys.exit(main())
