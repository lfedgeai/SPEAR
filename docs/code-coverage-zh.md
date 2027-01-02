# 代码覆盖率测试指南

## 当前入口

覆盖率衡量执行过的代码，本身不能证明测试质量。当前 [B7 总账](project-filesystem-acceptance-2027-01-02-zh.md)分别记录后端、SDK、应用、共享 UI 与真实进程证据。

使用已安装的 `cargo-llvm-cov 0.8.5` 和匹配的 `llvm-tools-preview`。脚本检查版本，前置条件缺失则失败；不安装工具、不回退到 tarpaulin、不删除旧报告、不吞失败。

```bash
make coverage                         # wasmi,rocksdb；完整 spear-next package
make coverage COVERAGE_LANE=direct    # wasmi,rocksdb,sms-rustfs；完整 package
make coverage-quick                   # 显式筛选 ProjectFS 相关测试
make coverage coverage-html coverage-lcov  # 一次采集，导出三种格式
bash scripts/coverage.sh default /tmp/spear-default-new
bash scripts/coverage.sh direct /tmp/spear-direct-new
bash scripts/quick-coverage.sh /tmp/spear-project-fs-new
```

显式输出目录必须不存在。未指定时，在 `COVERAGE_DIR` 下创建新目录（Make 默认 `target/coverage`）。每轮保存 `run.txt`、`exclusions.txt`、`summary.json`、`lcov.info` 和 `html/`。通过 `make coverage-open COVERAGE_REPORT=<实际-html-index>` 显式打开某一份报告。

Wasmi 与 WasmEdge 互斥，不使用 `--all-features` 跑矩阵。`default` 和 `direct` 覆盖 `--lib --bins --tests`；`project-fs` 是筛选范围，不能代表全仓。一轮 `--no-report` 采集供三次 `report` 导出使用。[脚本契约](../tests/coverage_scripts_test.py)验证选择、失败传播和报告保留。

feature 参数只用于采集。`report` 通过 package/lock 选择及导出选项复用已采集产物；首轮真实 B7 导出曾因传递仅用于编译的 feature 参数而失败，当时测试已通过。修正后脚本通过 11 项契约，包括清理失败和跨通道 profile 隔离。工具 0.8.5 生成的 HTML 首页位于本轮目录下的 `html/html/index.html`。

`COVERAGE_BUILD_DIR` 可以复用兼容的本地依赖缓存，但必须由同一轮任务独占至采集及全部导出结束。每轮采集前执行 `cargo llvm-cov clean --locked --workspace`，移除工作区插桩产物和 profiles，保留依赖缓存及历史报告；清理失败立即停止。`run.txt` 记录构建目录及清理模式。共享缓存通道必须顺序执行，输出目录分别保留；单独使用 `--no-report` 会累积 profiles，不能隔离执行轮次。

B7 早期共享缓存报告缺少上述清理，混入了其他 feature 通道的命中。Profile-only 清理修正了命中，但留下旧二进制的覆盖率映射：默认通道仍 emitted 仅 sms-rustfs 启用的 `storage/content/upload.rs`。Workspace 清理同时隔离分子和分母，只有 profile-only 清理不够。旧导出保留为历史证据，不能作为独立基线；只使用[验收总账](project-filesystem-acceptance-2027-01-02-zh.md)注明的最终复测结果。

最终清单审计还排除由 cfg(test) 注册的 `tests_*` 目录和 `test_utils.rs`，不只处理传统 `tests/` 和 `*_tests.rs` 文件。这移除了此前计入的五个测试专用文件。排除契约明确保留 `upload_backend.rs` 等混合生产文件，其内联测试贡献仍是已披露的分母限制。

## 分母

- Rust 导出排除已知测试专用路径，但测试仍执行。混有生产/内联测试的文件仍计入，不宣称纯生产覆盖率。`exclusions.txt` 保存实际表达式。
- 按源码路径累加覆盖行和可执行行后相除，不平均百分比。重命名或移动前后的比较保留逐文件清单。
- LLVM region 不是 branch。本入口未采集 Rust 分支覆盖率。
- SDK native 测试、Wasm guest 执行、harness 覆盖率和 daemon 覆盖率彼此独立。guest 或 daemon 行为测试通过不等于源码已插桩。
- 前端包含应用 `src` 和 `packages/web-ui/src`，包括未导入的可执行文件；排除测试和类型声明。Vitest 使用共享源码规范路径并对 React、i18n 去重。
- 应用与共享 UI 分开统计。Admin 和 Console 消费共享 UI 时 emitted 分母可能不同，不能直接相加或平均为 union。

使用锁文件选定且已安装的依赖，串行运行两个应用：

```bash
COVERAGE_REPORT_DIR=/tmp/spear-admin-new npm --prefix web-admin run coverage -- src source-boundaries.test.ts --maxWorkers=2
COVERAGE_REPORT_DIR=/tmp/spear-console-new npm --prefix web-console run coverage -- src source-boundaries.test.ts --maxWorkers=2
```

V8 导出 HTML、LCOV 和逐文件清单 `coverage-summary.json`。其中汇总项包含共享 UI，不是应用单独的百分比。

## 门禁状态

B7 未部署活动 coverage CI job 或百分比门禁。先稳定本地结果和分母，再增加渐进门禁。既有测试保持启用，前置条件缺失、采集失败或未测通道必须明确记录。下方历史 70/80/90 百分比只是旧建议/配置，不是已部署保证。

## 历史基线

### 早期模块化重构

以下命令和数值记录早期模块化重构，早于 B7 特性矩阵、排除规则及共享 UI 清单。保留用于追溯，不作为当前复现入口：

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

以下各节仅记录旧设置。`tarpaulin.toml` 保留为历史文件，维护中的脚本不再调用它。其阈值及下方已废弃命令不能作为当前流程使用。

### 安装 cargo-llvm-cov

```bash
cargo install cargo-llvm-cov
rustup component add llvm-tools-preview
```

## 历史配置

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

## 历史用法（已替代）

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

## 历史输出格式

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

## 历史 Makefile 目标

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

## 历史脚本说明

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

## 历史覆盖率建议

### 原有设置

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

## 历史故障排除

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

## CI/CD 状态

过去提到的 `.github/workflows/coverage.yml` 不是活动工作流。当前本地入口与 [E2E 工作流](../.github/workflows/e2e.yaml)用途不同，E2E 不代表覆盖率门禁。

## 相关资源

- [B7 验收与缺口](project-filesystem-acceptance-2027-01-02-zh.md)
- [模块职责](module-owners-zh.md)
- [E2E 测试](e2e-testing-zh.md)
