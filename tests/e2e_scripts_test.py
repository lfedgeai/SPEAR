"""Exercise real legacy wrappers with external commands replaced at the process boundary.
在进程边界替换外部命令，验证真实旧入口包装脚本。
"""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]

FAKE_DOCKER = r"""
import json, os, signal, sys
from pathlib import Path
args = sys.argv[1:]
with open(os.environ["TRACE"], "a") as trace:
    trace.write(json.dumps(args) + "\n")
if args[0] != "compose":
    raise SystemExit(0)
command = args[args.index("-f", args.index("-f") + 1) + 2:]
operation = command[0]
if operation == "up":
    if os.environ.get("TERMINATE") == "1":
        os.kill(os.getppid(), signal.SIGTERM)
    raise SystemExit(int(os.environ.get("UP_EXIT", "0")))
if operation == "down":
    raise SystemExit(int(os.environ.get("DOWN_EXIT", "0")))
if operation == "restart":
    Path(os.environ["RESTART"]).touch()
if operation == "port":
    print("127.0.0.1:" + ("41002" if Path(os.environ["RESTART"]).exists() else "41001"))
"""

FAKE_PYTHON = r"""
import json, os, sys
if sys.argv[1].endswith("compose-credentials-smoke.py"):
    print(json.dumps({"phase": sys.argv[2], "url": os.environ["SMS_BASE_URL"]}))
else:
    os.execv(sys.executable, [sys.executable, *sys.argv[1:]])
"""


class E2EScriptsTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        (self.root / "scripts").mkdir()
        (self.root / "bin").mkdir()
        for name in ["e2e-compose-rustfs.sh", "e2e-docker.sh"]:
            shutil.copyfile(ROOT / "scripts" / name, self.root / "scripts" / name)
        for name, source in [("docker", FAKE_DOCKER), ("python3", FAKE_PYTHON)]:
            path = self.root / "bin" / name
            path.write_text(f"#!{sys.executable}\n{source}", encoding="utf-8")
            path.chmod(0o755)
        (self.root / "scripts/compose-rustfs-smoke.sh").write_text("printf '{}\\n'\n")
        (self.root / "scripts/cargo.sh").write_text(
            'printf "%s\\n" "$*" > "$CARGO_TRACE"\nexit "${CARGO_EXIT:-0}"\n'
        )
        self.env = {
            "PATH": f"{self.root / 'bin'}:{os.environ['PATH']}",
            "TRACE": str(self.root / "trace"),
            "RESTART": str(self.root / "restart"),
            "CARGO_TRACE": str(self.root / "cargo"),
            "E2E_ARTIFACT_DIR": str(self.root / "artifacts"),
            "E2E_IMAGE": "spear:test",
            # Deliberately inherit foreign development settings; none may be targeted.
            # 故意继承其他开发环境设置，验证它们不会成为操作目标。
            "COMPOSE_PROJECT_NAME": "spear-local",
            "COMPOSE_FILE": "/foreign/development.yaml",
            "SMS_BASE_URL": "http://foreign.invalid",
        }

    def run_script(self, script="e2e-compose-rustfs.sh", **env):
        return subprocess.run(
            ["bash", str(self.root / "scripts" / script)],
            env={**self.env, **env}, capture_output=True, text=True, timeout=10,
        )

    def commands(self):
        return [json.loads(line) for line in (self.root / "trace").read_text().splitlines()]

    def compose_commands(self):
        return [args for args in self.commands() if args[0] == "compose"]

    def test_compose_uses_one_private_project_and_refreshes_restart_port(self):
        result = self.run_script()
        self.assertEqual(result.returncode, 0, result.stderr)
        commands = self.compose_commands()
        projects = {args[args.index("-p") + 1] for args in commands}
        self.assertEqual(len(projects), 1)
        project = projects.pop()
        self.assertRegex(project, r"^spear-e2e-[0-9a-f]{32}$")
        for args in commands:
            self.assertEqual(args[:5], ["compose", "--env-file", "/dev/null", "-p", project])
            self.assertEqual(args[5:9], [
                "-f", str(self.root / "deploy/docker/compose.local.yaml"),
                "-f", str(self.root / "deploy/docker/compose.e2e.yaml"),
            ])
        self.assertEqual(commands[-1][9:], ["down", "--volumes", "--timeout", "10"])
        artifacts = self.root / "artifacts" / project
        self.assertEqual(json.loads((artifacts / "credentials-before.json").read_text()),
                         {"phase": "create", "url": "http://127.0.0.1:41001"})
        self.assertEqual(json.loads((artifacts / "credentials-after.json").read_text()),
                         {"phase": "recover", "url": "http://127.0.0.1:41002"})
        self.assertTrue((artifacts / "compose.log").is_file())
        self.assertTrue((artifacts / "state.json").is_file())

    def test_partial_start_failure_still_collects_logs_and_cleans_owned_project(self):
        result = self.run_script(UP_EXIT="7")
        self.assertEqual(result.returncode, 7, result.stderr)
        operations = [args[9] for args in self.compose_commands()]
        self.assertEqual(operations, ["config", "up", "logs", "ps", "down"])

    def test_cleanup_failure_cannot_turn_success_green(self):
        result = self.run_script(DOWN_EXIT="9")
        self.assertEqual(result.returncode, 9, result.stderr)

    def test_primary_failure_is_preserved_when_cleanup_also_fails(self):
        result = self.run_script(UP_EXIT="7", DOWN_EXIT="9")
        self.assertEqual(result.returncode, 7, result.stderr)

    def test_termination_cleans_the_same_owned_project(self):
        result = self.run_script(TERMINATE="1")
        self.assertEqual(result.returncode, 143, result.stderr)
        self.assertEqual([args[9] for args in self.compose_commands()],
                         ["config", "up", "logs", "ps", "down"])

    def test_mounted_binary_wrapper_never_deletes_docker_resources(self):
        result = self.run_script("e2e-docker.sh", E2E_BIN_DIR="/linux/binaries", CARGO_EXIT="8")
        self.assertEqual(result.returncode, 8, result.stderr)
        self.assertEqual(self.commands(), [["info"]])
        self.assertEqual((self.root / "cargo").read_text(),
                         "test --locked -p spear-next --no-default-features "
                         "--features wasmi,rocksdb,sms-rustfs --test testcontainers_e2e "
                         "-- --ignored --nocapture --test-threads=1\n")


if __name__ == "__main__":
    unittest.main()
