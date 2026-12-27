# 代码覆盖率测试指南

## 概述

本文档介绍如何在 SPEAR Next 项目中进行代码覆盖率测试。代码覆盖率是衡量测试质量的重要指标，帮助我们了解代码的测试覆盖情况。

## 工具选择

### 模块化重构后的可复现基线

先在两个前端目录分别运行 `npm ci`，然后从仓库根目录独立执行：

```bash
npm --prefix web-admin run coverage -- --maxWorkers=2
npm --prefix web-console run coverage -- --maxWorkers=2
CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_TEST_INCREMENTAL=false bash scripts/cargo.sh llvm-cov --locked --no-default-features --features wasmi --lib --json --summary-only --output-path target/coverage/wasmi-lib.json -- --test-threads=1
```

单独运行 Rust 命令前先创建 `target/coverage`。V8 将未被测试导入的 `src` TypeScript/TSX 文件纳入分母，排除测试文件和类型声明。两端分别在 `target/coverage` 的独立子目录写入 HTML、LCOV 和 JSON 摘要。共享 UI 是独立包，不计入两个应用的分母。默认 `make test` 不开启覆盖率。

| 测试范围 | 通过数 | 行覆盖率 | 分支覆盖率 |
| --- | ---: | ---: | ---: |
| Rust 库，仅 Wasmi | 1070 | 52,554/69,143（76.01%） | 未采集 |
| 其中：SMS（`src/sms/`） | 不单独计数 | 23,167/29,914（77.45%） | 未采集 |
| 其中：Spearlet（`src/spearlet/`） | 不单独计数 | 28,657/38,101（75.21%） | 未采集 |
| Admin | 266 | 1,931/2,738（70.52%） | 2,209/3,409（64.79%） |
| Console | 76 | 722/961（75.13%） | 506/781（64.78%） |

两个模块均取自同一份 `wasmi-lib.json`：按源码目录分别累加已覆盖行和可执行行后相除，不取逐文件百分比的平均值。两项已包含在 Rust 库总计中，不代表两个服务各自的端到端测试；其余 Rust 源码贡献 730/1,128 行。

语音和对象 API 补测批次未改生产代码或覆盖率配置。13 条 Console 用例验证采集释放、重采样、PCM 字节和逐段发送；16 条 Admin 用例验证对象元数据与分页、二进制传输、生命周期请求及失败响应。相比上一轮，两端分别多覆盖 128 行/40 个分支、45 行/71 个分支。单测模拟浏览器设备和 HTTP 边界，不要求麦克风或已部署的存储服务；Rust 数值沿用前一轮。

Rust 采用 LLVM 默认文件范围，**含参与编译的测试代码**，不是纯生产代码覆盖率，也不代表 WasmEdge、RocksDB 或集成测试矩阵。补测前 Console 为 586/961 行、456/781 分支。三条[连接生命周期用例](../web-console/src/hooks/connectionLifecycle.test.tsx)验证发送被拒、失败重试和重连后迟到事件隔离，使连接 hook 从 71/79 行提升至 79/79 行，从 17/31 分支提升至 25/31 分支。这些数字是比较基线，不是门槛。

我们使用 `cargo-llvm-cov` 作为主要的代码覆盖率工具。它跨平台（macOS/Linux）可用，并与 LLVM 工具链集成良好。

`cargo-tarpaulin` 仍然保留作为历史/备用方案（主要适用于 Linux 环境）。

### 安装 cargo-llvm-cov

```bash
cargo install cargo-llvm-cov
rustup component add llvm-tools-preview
```

## 配置文件

### tarpaulin.toml

项目根目录下的 `tarpaulin.toml` 文件包含 tarpaulin 的历史覆盖率配置：

```toml
[report]
# 输出格式：HTML报告、LCOV格式、JSON格式
out = ["Html", "Lcov", "Json"]

# 输出目录
output-dir = "target/coverage"

# 排除的文件和目录
exclude = [
    "proto/*",           # 生成的protobuf文件
    "tests/*",           # 测试文件本身
    "src/main.rs",       # 主入口点
    "src/bin/*",         # 二进制入口点
    "examples/*",        # 示例代码
    "benches/*",         # 基准测试
]

# 包含的文件和目录
include = [
    "src/config/*",
    "src/services/*",
    "src/sms/*",
    "src/spearlet/*",
    "src/storage/*",
    "src/utils/*",
    "src/lib.rs",
]

# 最小覆盖率阈值
fail-under = 70

# 超时设置（秒）
timeout = 300

# 并行测试线程数
jobs = 4

# 详细输出
verbose = true

# 跳过清理
no-clean = false
```

## 使用方法

### 1. 快速覆盖率测试

使用提供的快速脚本（基于 tarpaulin）：

```bash
# 运行快速覆盖率测试
./scripts/quick-coverage.sh

# 或使用 Makefile
make coverage-quick
```

### 2. 完整覆盖率测试

运行完整覆盖率分析：

```bash
# 运行完整覆盖率测试
make coverage
```

### 3. 手动运行

直接使用 cargo-llvm-cov：

```bash
# HTML 报告（所有特性）
cargo llvm-cov --workspace --all-features --html --output-dir target/coverage

# LCOV 报告（所有特性）
cargo llvm-cov --workspace --all-features --lcov --output-path target/coverage/lcov.info
```

## 输出格式

### HTML 报告

- 位置：`target/coverage/index.html`
- 提供详细的可视化覆盖率报告
- 可以查看每个文件的行级覆盖情况

### LCOV 格式

- 位置：`target/coverage/lcov.info`
- 适用于 CI/CD 集成和第三方工具

### JSON 格式

tarpaulin 历史输出：

- 位置：`target/coverage/tarpaulin-report.json`

## Makefile 目标

项目提供了以下 Makefile 目标：

```bash
# 完整覆盖率（优先使用 cargo-llvm-cov）
make coverage

# HTML 覆盖率报告（llvm-cov）
make coverage-html

# LCOV 覆盖率报告（llvm-cov）
make coverage-lcov

# 快速覆盖率测试（默认特性）
make coverage-quick

# 清理覆盖率数据
make clean-coverage
```

## 脚本说明

### scripts/quick-coverage.sh

快速覆盖率测试脚本：
- 检查 cargo-tarpaulin 安装
- 清理旧的覆盖率数据
- 运行默认特性的覆盖率测试
- 生成 HTML 和控制台输出
- 自动打开浏览器查看报告

### scripts/coverage.sh

完整覆盖率测试脚本：
- 支持多种特性组合测试
- 生成详细的覆盖率报告
- 包含错误处理和日志记录
- 生成汇总报告

## 覆盖率目标

### 当前设置

- **最小覆盖率阈值**：70%
- **目标覆盖率**：80%+
- **关键模块覆盖率**：90%+

### 覆盖率分类

1. **核心业务逻辑**：要求 90%+ 覆盖率
   - SMS 服务
   - 配置管理
   - 存储层

2. **工具和辅助模块**：要求 80%+ 覆盖率
   - 工具函数
   - 中间件

3. **集成和接口层**：要求 70%+ 覆盖率
   - HTTP 路由
   - gRPC 服务

## 最佳实践

### 1. 定期运行

- 每次提交前运行快速覆盖率测试
- 每周运行完整覆盖率分析
- CI/CD 流水线中集成覆盖率检查

### 2. 关注质量而非数量

- 重点关注关键业务逻辑的覆盖
- 确保边界条件和错误处理的测试
- 避免为了覆盖率而写无意义的测试

### 3. 分析报告

- 定期查看 HTML 报告，识别未覆盖的代码
- 关注覆盖率趋势变化
- 针对低覆盖率模块制定改进计划

## 故障排除

### 常见问题

1. **编译错误**
   ```bash
   # 确保项目能正常编译
   cargo check
   cargo test
   ```

2. **权限问题**
   ```bash
   # 确保脚本有执行权限
   chmod +x scripts/*.sh
   ```

3. **依赖问题**
   ```bash
   # 重新安装 cargo-tarpaulin
   cargo install --force cargo-tarpaulin
   ```

### 性能优化

- 使用 `--jobs` 参数调整并行度
- 排除不必要的文件和目录
- 使用 `--skip-clean` 跳过清理步骤（调试时）

## 集成到 CI/CD

参考 `.github/workflows/coverage.yml` 文件，了解如何在 GitHub Actions 中集成代码覆盖率测试。

## 相关资源

- [cargo-tarpaulin 官方文档](https://github.com/xd009642/tarpaulin)
- [Rust 测试指南](https://doc.rust-lang.org/book/ch11-00-testing.html)
- [代码覆盖率最佳实践](https://martinfowler.com/bliki/TestCoverage.html)
