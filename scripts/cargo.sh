#!/usr/bin/env bash
# Discover the active macOS C++ SDK without changing the user's environment.
# 发现当前 macOS C++ SDK，不修改用户全局环境。
set -euo pipefail

if [[ "$(uname -s)" == Darwin ]]; then
    sdk="${SDKROOT:-$(xcrun --sdk macosx --show-sdk-path)}"
    if [[ ! -f "$sdk/usr/include/c++/v1/algorithm" ]]; then
        echo "Missing macOS C++ headers; check Xcode Command Line Tools / 缺少 macOS C++ 头文件，请检查 Xcode 命令行工具" >&2
        exit 1
    fi
    # Preserve caller flags; use the selected SDK rather than a versioned path.
    # 保留调用方参数；使用已选择的 SDK，而非固定版本路径。
    export CXXFLAGS="${CXXFLAGS:+$CXXFLAGS }-I$sdk/usr/include/c++/v1 -I$sdk/usr/include"
fi

exec cargo "$@"
