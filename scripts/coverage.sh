#!/usr/bin/env bash
# One explicit lane, one collection, several reports; never install or ignore failures.
# 每次显式选择一个通道，采集一次导出多份报告；不安装工具、不忽略失败。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
lane="${1:-default}"
case "$lane" in
  default) features="wasmi,rocksdb"; targets=(--lib --bins --tests); filters=(--test-threads=1) ;;
  direct) features="wasmi,rocksdb,sms-rustfs"; targets=(--lib --bins --tests); filters=(--test-threads=1) ;;
  project-fs)
    features="wasmi,rocksdb,sms-rustfs"
    targets=(--lib --test architecture_boundaries --test project_fs_test_boundaries)
    filters=(sms::project_fs:: task_files:: project_files migrated_modules_keep_direct_dependencies_inward
      catches_grouped lock_layers write_session_rules project_fs_layers project_fs_fixtures
      repository_private_suites test_gate subprocess_restart --test-threads=1)
    ;;
  *) echo "usage: bash scripts/coverage.sh {default|direct|project-fs} [new-output-directory]" >&2; exit 2 ;;
esac
if [[ $# -gt 2 ]]; then
  echo "unexpected arguments / 参数过多" >&2
  exit 2
fi
version="$(cargo llvm-cov --version)"
if [[ "$version" != "cargo-llvm-cov 0.8.5" ]]; then
  echo "requires cargo-llvm-cov 0.8.5 / 需要 cargo-llvm-cov 0.8.5; found: $version" >&2
  exit 2
fi
if [[ $# == 2 ]]; then
  output="$2"
  if [[ -e "$output" ]]; then
    echo "output must be new / 输出目录必须不存在: $output" >&2
    exit 2
  fi
  mkdir -p "$output"
else
  base="${COVERAGE_DIR:-${TMPDIR:-/tmp}/spear-coverage}"
  mkdir -p "$base"
  output="$(mktemp -d "$base/$lane.XXXXXX")"
fi
output="$(cd "$output" && pwd)"
# A shared build cache must have one sequential owner for collection and all exports.
# 共享构建缓存必须由一个执行者顺序完成采集及全部导出。
export CARGO_LLVM_COV_TARGET_DIR="${COVERAGE_BUILD_DIR:-$output/build}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
export CARGO_PROFILE_TEST_DEBUG="${CARGO_PROFILE_TEST_DEBUG:-0}"
args=(--locked -p spear-next --no-default-features --features "$features")
{
  printf 'lane=%s\nfeatures=%s\noutput=%s\n' "$lane" "$features" "$output"
  printf 'build=%s\ncoverage_cleanup=clean --locked --workspace\n' "$CARGO_LLVM_COV_TARGET_DIR"
  printf 'tests='; printf '%q ' "${targets[@]}" "${filters[@]}"; printf '\n'
  cargo llvm-cov --version
  rustc -Vv
  git rev-parse HEAD
  git status --short
} > "$output/run.txt"

# Clear both profiles and workspace coverage maps; retain dependency caches and old reports.
# 清理 profiles 与工作区覆盖率映射，保留依赖缓存和历史报告。
bash scripts/cargo.sh llvm-cov clean --locked --workspace
bash scripts/cargo.sh llvm-cov "${args[@]}" "${targets[@]}" --no-report \
  --no-fail-fast -- "${filters[@]}"
# Exclude only known test-only paths; mixed product/inline-test files stay visible.
# 只排除明确的测试专用路径；混合生产与内联测试的文件保持可见。
exclude='(^|/)(tests|test_support|tests_[^/]+)/|(^|/)(tests|test_support|test_kv|test_utils)\.rs$|/(tests_[^/]+|[^/]+_tests?|[^/]+_test_support)\.rs$'
# Report reads the collected artifacts; compile-only feature flags are not accepted here.
# report 读取已采集产物，不在此传递只用于编译的 feature 参数。
report=(report --locked -p spear-next --ignore-filename-regex "$exclude")
printf '%s\n' "$exclude" > "$output/exclusions.txt"
bash scripts/cargo.sh llvm-cov "${report[@]}" --json --summary-only --output-path "$output/summary.json"
bash scripts/cargo.sh llvm-cov "${report[@]}" --lcov --output-path "$output/lcov.info"
bash scripts/cargo.sh llvm-cov "${report[@]}" --html --output-dir "$output/html"
printf 'coverage reports / 覆盖率报告: %s\n' "$output"
