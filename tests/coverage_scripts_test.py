"""Coverage entrypoint contracts without compiling Rust.
不编译 Rust，验证覆盖率入口契约。
"""
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]


class CoverageScriptsTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="spear-coverage-contract-")
        self.addCleanup(self.temp.cleanup)
        self.directory = Path(self.temp.name)
        self.commands = self.directory / "commands"
        cargo = self.directory / "cargo"
        cargo.write_text("""#!/usr/bin/env bash
if [[ "$*" == "llvm-cov --version" ]]; then
  echo "${TEST_COVERAGE_VERSION:-cargo-llvm-cov 0.8.5}"
  exit 0
fi
printf '%s\\n' "$*" >> "$TEST_COVERAGE_COMMANDS"
if [[ "$*" == "llvm-cov clean --locked --workspace" ]]; then
  if [[ "${TEST_CLEAN_EXIT:-0}" != 0 ]]; then exit "$TEST_CLEAN_EXIT"; fi
  rm -f "$CARGO_LLVM_COV_TARGET_DIR/measurement.profraw"
  rm -f "$CARGO_LLVM_COV_TARGET_DIR/workspace-object"
  exit 0
fi
if [[ "$*" == *--no-report* ]]; then
  [[ ! -e "$CARGO_LLVM_COV_TARGET_DIR/measurement.profraw" ]] || exit 23
  [[ ! -e "$CARGO_LLVM_COV_TARGET_DIR/workspace-object" ]] || exit 24
  mkdir -p "$CARGO_LLVM_COV_TARGET_DIR"
  printf '%s\\n' "$*" > "$CARGO_LLVM_COV_TARGET_DIR/measurement.profraw"
  cp "$CARGO_LLVM_COV_TARGET_DIR/measurement.profraw" "$CARGO_LLVM_COV_TARGET_DIR/workspace-object"
  exit "${TEST_COVERAGE_EXIT:-0}"
fi
if [[ "$*" == "llvm-cov report "* ]]; then
  cmp "$CARGO_LLVM_COV_TARGET_DIR/measurement.profraw" "$CARGO_LLVM_COV_TARGET_DIR/workspace-object" || exit 25
  for arg in "$@"; do
    case "$arg" in
      --features|--no-default-features|--all-features) exit 2 ;;
    esac
  done
  while [[ $# -gt 0 ]]; do
    if [[ "$1" == --output-path ]]; then
      cp "$CARGO_LLVM_COV_TARGET_DIR/measurement.profraw" "$2"
    fi
    shift
  done
  exit "${TEST_REPORT_EXIT:-0}"
fi
""")
        cargo.chmod(0o755)
        self.env = {
            **os.environ,
            "PATH": f"{self.directory}:{os.environ['PATH']}",
            "TEST_COVERAGE_COMMANDS": str(self.commands),
            "COVERAGE_BUILD_DIR": str(self.directory / "build"),
        }

    def run_script(self, lane, output, **env):
        return subprocess.run(
            ["bash", str(ROOT / "scripts/coverage.sh"), lane, str(output)],
            cwd=ROOT, env={**self.env, **env},
            capture_output=True, text=True, timeout=20,
        )

    def test_each_full_lane_collects_once_then_exports_three_formats(self):
        # Tool calls, not timing, prove one collection and explicit backend selection.
        # 用工具调用而非耗时证明单次采集和显式后端选择。
        for lane, features in [
            ("default", "wasmi,rocksdb"),
            ("direct", "wasmi,rocksdb,sms-rustfs"),
        ]:
            with self.subTest(lane=lane):
                self.commands.write_text("")
                output = self.directory / lane
                result = self.run_script(lane, output)
                self.assertEqual(result.returncode, 0, result.stderr)
                calls = self.commands.read_text().splitlines()
                self.assertEqual(len(calls), 5)
                self.assertEqual(calls[0], "llvm-cov clean --locked --workspace")
                self.assertEqual(
                    calls[1],
                    f"llvm-cov --locked -p spear-next --no-default-features --features {features} "
                    "--lib --bins --tests --no-report --no-fail-fast -- --test-threads=1",
                )
                self.assertTrue(all(call.startswith("llvm-cov report ") for call in calls[2:]))
                # Report uses the existing instrumented artifacts, not new feature selection.
                # report 使用既有插桩产物，不重新选择编译 feature。
                for call in calls[2:]:
                    self.assertTrue(call.startswith("llvm-cov report --locked -p spear-next "))
                    self.assertNotIn("--features", call)
                    self.assertNotIn("--no-default-features", call)
                self.assertEqual(sum("--json" in call for call in calls), 1)
                self.assertEqual(sum("--lcov" in call for call in calls), 1)
                self.assertEqual(sum("--html" in call for call in calls), 1)
                self.assertTrue((output / "run.txt").is_file())

    def test_project_fs_lane_has_real_test_filters(self):
        output = self.directory / "quick"
        result = self.run_script("project-fs", output)
        self.assertEqual(result.returncode, 0, result.stderr)
        invocation = self.commands.read_text().splitlines()[1]
        expected = (
            "llvm-cov --locked -p spear-next --no-default-features --features wasmi,rocksdb,sms-rustfs "
            "--lib --test architecture_boundaries --test project_fs_test_boundaries --no-report "
            "--no-fail-fast -- sms::project_fs:: task_files:: project_files "
            "migrated_modules_keep_direct_dependencies_inward catches_grouped lock_layers "
            "write_session_rules project_fs_layers project_fs_fixtures repository_private_suites "
            "test_gate subprocess_restart --test-threads=1"
        )
        self.assertEqual(invocation, expected)

    def test_test_failure_stops_before_report_export(self):
        result = self.run_script("default", self.directory / "failed", TEST_COVERAGE_EXIT="17")
        self.assertEqual(result.returncode, 17)
        self.assertEqual(len(self.commands.read_text().splitlines()), 2)

    def test_clean_failure_stops_before_collection(self):
        # Failed cleanup must not allow stale profiles or coverage maps into a new baseline.
        # 清理失败时不得让旧 profiles 或覆盖率映射进入新基线。
        result = self.run_script("default", self.directory / "clean-failed", TEST_CLEAN_EXIT="21")
        self.assertEqual(result.returncode, 21)
        self.assertEqual(
            self.commands.read_text(), "llvm-cov clean --locked --workspace\n"
        )

    def test_shared_build_isolates_lanes_and_preserves_cache_and_reports(self):
        # Workspace maps and profiles must be isolated, while dependency caches and reports survive.
        # 工作区映射和 profiles 必须隔离，同时保留依赖缓存与报告。
        build = Path(self.env["COVERAGE_BUILD_DIR"])
        build.mkdir()
        profile = build / "measurement.profraw"
        profile.write_bytes(b"stale direct coverage\n")
        (build / "workspace-object").write_bytes(b"stale feature-only source map\n")
        cache = build / "dependency-artifact"
        cache.write_bytes(b"cached binary\n")
        previous = None
        for lane in ["project-fs", "direct", "default"]:
            output = self.directory / f"isolated-{lane}"
            result = self.run_script(lane, output)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(cache.read_bytes(), b"cached binary\n")
            if previous:
                report, content = previous
                self.assertEqual(report.read_bytes(), content)
            report = output / "summary.json"
            self.assertEqual(report.read_bytes(), profile.read_bytes())
            previous = report, report.read_bytes()
        calls = self.commands.read_text().splitlines()
        self.assertEqual(len(calls), 15)
        for start in [0, 5, 10]:
            self.assertEqual(calls[start], "llvm-cov clean --locked --workspace")
            self.assertIn("--no-report", calls[start + 1])
            self.assertTrue(all("llvm-cov report " in call for call in calls[start + 2:start + 5]))

    def test_export_excludes_test_modules_but_keeps_mixed_product_files(self):
        # These paths are cfg(test)-registered; mixed production files must stay in the denominator.
        # 这些路径由 cfg(test) 注册；混合生产文件必须保留在分母中。
        result = self.run_script("project-fs", self.directory / "inventory")
        self.assertEqual(result.returncode, 0, result.stderr)
        arguments = self.commands.read_text().splitlines()[2].split()
        pattern = arguments[arguments.index("--ignore-filename-regex") + 1]
        for test_path in [
            "src/sms/services/test_utils.rs",
            "src/spearlet/execution/runtime/wasm/backends/tests_hostcall_contracts/project_files.rs",
            "src/sms/project_fs/repository/test_support/mod.rs",
            "src/sms/project_fs/write_session_tests.rs",
        ]:
            self.assertIsNotNone(re.search(pattern, test_path), test_path)
        for product_path in ["src/sms/project_fs/upload_backend.rs", "src/spearlet/task_files.rs"]:
            self.assertIsNone(re.search(pattern, product_path), product_path)

    def test_report_failure_stops_remaining_exports(self):
        # A successful test run cannot hide an invalid or failed first export.
        # 测试成功不能掩盖首个导出参数非法或导出失败。
        result = self.run_script("default", self.directory / "report-failed", TEST_REPORT_EXIT="19")
        self.assertEqual(result.returncode, 19)
        calls = self.commands.read_text().splitlines()
        self.assertEqual(len(calls), 3)
        self.assertIn("--json --summary-only", calls[2])

    def test_existing_report_directory_is_never_deleted(self):
        output = self.directory / "existing"
        output.mkdir()
        marker = output / "keep"
        marker.write_bytes(b"old evidence\n")
        result = self.run_script("default", output)
        self.assertEqual(result.returncode, 2)
        self.assertEqual(marker.read_bytes(), b"old evidence\n")
        self.assertFalse(self.commands.exists())

    def test_wrong_tool_version_fails_without_creating_output(self):
        output = self.directory / "wrong-version"
        result = self.run_script("default", output, TEST_COVERAGE_VERSION="cargo-llvm-cov 0.0.0")
        self.assertEqual(result.returncode, 2)
        self.assertFalse(output.exists())
        self.assertFalse(self.commands.exists())

    def test_unknown_lane_is_rejected_before_running_tools(self):
        output = self.directory / "unknown"
        result = self.run_script("all-features", output)
        self.assertEqual(result.returncode, 2)
        self.assertFalse(output.exists())
        self.assertFalse(self.commands.exists())

    def test_multiple_make_formats_share_one_collection(self):
        result = subprocess.run(
            ["make", "-n", "coverage", "coverage-html", "coverage-lcov"],
            cwd=ROOT, capture_output=True, text=True, timeout=20,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.count("bash scripts/coverage.sh"), 1)


if __name__ == "__main__":
    unittest.main()
