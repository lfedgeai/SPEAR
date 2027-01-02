"""Check credentials across an SMS restart using the public admin API.
通过公开管理 API 验证 SMS 重启前后的凭证持久化。
"""
import json
import os
import sys
import time
import urllib.error
import urllib.request


def request(path, method="GET", body=None):
    data = None if body is None else json.dumps(body).encode("utf-8")
    req = urllib.request.Request(
        os.environ["SMS_BASE_URL"] + path, data=data, method=method,
        headers={"content-type": "application/json"},
    )
    with urllib.request.urlopen(req, timeout=2) as response:
        assert response.status == 200
        return json.loads(response.read())


def ready():
    deadline = time.monotonic() + 60
    last_error = None
    while time.monotonic() < deadline:
        try:
            if request("/admin/api/object-storage/status").get("healthy"):
                return
        except urllib.error.URLError as error:
            last_error = error
        time.sleep(0.2)
    raise RuntimeError(f"SMS object storage readiness timed out: {last_error}")


def verify(phase):
    ready()
    name = "compose_e2e_openai"
    if phase == "create":
        created = request("/admin/api/ai/credentials", "POST", {
            "name": name, "secret": "sk-compose-e2e",
            "description": "compose e2e credential", "disabled": False,
        })
        assert created.get("success") is True, created
    listed = request("/admin/api/ai/credentials")
    assert listed.get("success") is True, listed
    assert name in {item["name"] for item in listed.get("credentials", [])}, listed
    if phase == "recover":
        deleted = request(f"/admin/api/ai/credentials/{name}", "DELETE")
        assert deleted.get("success") is True, deleted
        remaining = request("/admin/api/ai/credentials")
        assert remaining.get("success") is True, remaining
        assert name not in {item["name"] for item in remaining.get("credentials", [])}, remaining
    print(json.dumps({"phase": phase, "credentials": listed}))


if __name__ == "__main__":
    if len(sys.argv) != 2 or sys.argv[1] not in ("create", "recover"):
        raise SystemExit("usage: compose-credentials-smoke.py create|recover")
    verify(sys.argv[1])
