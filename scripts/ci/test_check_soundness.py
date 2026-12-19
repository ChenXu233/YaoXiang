#!/usr/bin/env python3
"""Tests for check-soundness.py corpus-probe JSONL consumption."""

import contextlib
import importlib.util
import io
import tempfile
import unittest
from pathlib import Path


SCRIPT_PATH = Path(__file__).with_name("check-soundness.py")
SPEC = importlib.util.spec_from_file_location("check_soundness", SCRIPT_PATH)
assert SPEC is not None and SPEC.loader is not None
soundness = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(soundness)


class ProbeJsonlTests(unittest.TestCase):
    def setUp(self):
        self.temp_dir = tempfile.TemporaryDirectory()
        self.root = Path(self.temp_dir.name)
        for label, _pattern in soundness.CORPUS_ROOTS:
            (self.root / label).mkdir(parents=True)
        self.corpus_file = self.root / "tests" / "yaoxiang" / "case.yx"
        self.corpus_file.write_text("main: () -> Void = {}\n", encoding="utf-8")
        self.relative_file = "tests/yaoxiang/case.yx"

    def tearDown(self):
        self.temp_dir.cleanup()

    def record(self, expectation="behavior", check=None, run=None):
        record = {"file": self.relative_file, "expectation": expectation}
        if check is not None:
            record["check"] = check
        if run is not None:
            record["run"] = run
        return record

    def test_behavior_check_passed_run_compile_error_diverges(self):
        record = self.record(
            check={"exit": 0, "diagnostics": []},
            run={"exit": 1, "diagnostics": [["E1002", "case.yx", 1]]},
        )

        mapped = soundness.probe_records_from_jsonl([record], self.root)

        self.assertEqual(mapped[0]["corpus"], "tests/yaoxiang")
        self.assertTrue(mapped[0]["check_passed"])
        self.assertEqual(mapped[0]["divergences"], ["E1002"])

    def test_behavior_without_check_is_rejected(self):
        record = self.record(run={"exit": 0, "diagnostics": []})

        with self.assertRaisesRegex(soundness.ToolError, "缺 check"):
            soundness.probe_records_from_jsonl([record], self.root)

    def test_check_passed_without_run_is_rejected(self):
        record = self.record(
            expectation="compile-error",
            check={"exit": 0, "diagnostics": []},
        )

        with self.assertRaisesRegex(soundness.ToolError, "缺 run"):
            soundness.probe_records_from_jsonl([record], self.root)

    def test_compile_error_without_run_is_negative_control(self):
        record = self.record(
            expectation="compile-error",
            check={"exit": 1, "diagnostics": [["E1002", "case.yx", 1]]},
        )

        mapped = soundness.probe_records_from_jsonl([record], self.root)

        self.assertFalse(mapped[0]["check_passed"])
        self.assertEqual(mapped[0]["divergences"], [])

    def test_warning_diagnostics_do_not_enter_error_code_summary(self):
        record = self.record(
            check={"exit": 0, "diagnostics": []},
            run={"exit": 0, "diagnostics": [["W1001", "case.yx", 1]]},
        )

        mapped = soundness.probe_records_from_jsonl([record], self.root)

        self.assertEqual(mapped[0]["codes"], [])
        self.assertEqual(mapped[0]["divergences"], [])

    def test_empty_probe_returns_environment_error(self):
        probe = self.root / "empty.jsonl"
        probe.write_text("", encoding="utf-8")
        stderr = io.StringIO()

        with contextlib.redirect_stderr(stderr):
            result = soundness.main(
                ["--root", str(soundness.REPO_ROOT), "--from-probe", str(probe), "--strict"]
            )

        self.assertEqual(result, 3)
        self.assertIn("为空", stderr.getvalue())


if __name__ == "__main__":
    unittest.main()
