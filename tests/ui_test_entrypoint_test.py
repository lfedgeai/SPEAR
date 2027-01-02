"""UI runner ownership and failure contracts / UI 测试入口的所有权与失败契约。"""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]


class UiTestEntrypoint(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.tools = self.root / "bin"
        self.tools.mkdir()
        (self.root / "package-lock.json").write_text("{}\n")
        self.log = self.root / "npm.log"
        self.scans = self.root / "scans.log"
        self.npm = self.tool(
            "npm",
            'printf "%s\\n" "$*" >> "$TEST_NPM_LOG"\n'
            'if [ "$1" = "$FAIL_STAGE" ]; then exit 7; fi\n',
        )
        self.env = dict(os.environ, PATH=f"{self.tools}:{os.environ['PATH']}",
                        TEST_NPM_LOG=str(self.log), TEST_SCANS=str(self.scans),
                        FAIL_STAGE="", TEST_FOREIGN_PID="0")
        # Scanners expose only our disposable witness, never real user processes.
        # 扫描替身仅暴露可清理的测试见证进程，绝不查询用户真实进程。
        for name in ("pgrep", "lsof"):
            self.tool(name, 'printf "%s\\n" "$0 $*" >> "$TEST_SCANS"\n'
                      'printf "%s\\n" "$TEST_FOREIGN_PID"\n')

    def tool(self, name, body):
        path = self.tools / name
        path.write_text("#!/bin/sh\nset -eu\n" + body)
        path.chmod(0o700)
        return path

    def run_make(self, npm=None):
        return subprocess.run(
            ["make", "--no-print-directory", "-f", str(ROOT / "Makefile"), "test-ui",
             f"NPM={self.npm if npm is None else npm}", f"WEB_ADMIN_DIR={self.root}",
             "WEB_TEST_WORKERS=2"],
            cwd=self.root, env=self.env, capture_output=True, text=True, timeout=15,
        )

    def test_runner_preserves_an_unowned_listener(self):
        witness = subprocess.Popen(
            [sys.executable, "-u", "-c",
             "import socket,time; s=socket.socket(); s.bind(('127.0.0.1',0)); "
             "s.listen(); print(s.getsockname()[1],flush=True); time.sleep(60)"],
            stdout=subprocess.PIPE, text=True,
        )
        try:
            self.assertGreater(int(witness.stdout.readline()), 0)
            self.env["TEST_FOREIGN_PID"] = str(witness.pid)
            result = self.run_make()
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertIsNone(witness.poll())
            self.assertFalse(self.scans.exists())
            self.assertEqual(self.log.read_text(), "ci --silent\ntest -- --maxWorkers=2\n")
        finally:
            if witness.poll() is None:
                witness.terminate()
            witness.wait(timeout=5)
            witness.stdout.close()

    def test_install_failure_does_not_run_tests(self):
        self.env["FAIL_STAGE"] = "ci"
        result = self.run_make()
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.log.read_text(), "ci --silent\n")
        self.assertFalse(self.scans.exists())

    def test_test_failure_is_returned(self):
        self.env["FAIL_STAGE"] = "test"
        result = self.run_make()
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.log.read_text(), "ci --silent\ntest -- --maxWorkers=2\n")
        self.assertFalse(self.scans.exists())

    def test_missing_npm_is_not_a_successful_skip(self):
        result = self.run_make(npm="")
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(self.log.exists())
        self.assertFalse(self.scans.exists())


if __name__ == "__main__":
    unittest.main()
