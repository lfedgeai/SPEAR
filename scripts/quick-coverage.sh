#!/usr/bin/env bash
# Quick means the explicit ProjectFS-related selection, not a shorter failure timeout.
# quick 明确表示 ProjectFS 相关测试集合，不是缩短失败超时。
set -euo pipefail
exec bash "$(dirname "${BASH_SOURCE[0]}")/coverage.sh" project-fs "$@"
