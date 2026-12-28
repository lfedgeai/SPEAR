# SPEAR Console 概览

SPEAR Console 是由 SMS 提供的轻量用户前端页面，用于基于现有 stream/ws 协议与 execution 进行交互。

## 访问方式

- 入口：`http://<sms-host>:<sms-port>/console`
- 语言：顶栏或设置中可选择跟随浏览器、简体中文或 English。切换保留聊天草稿与连接，详见[界面语言偏好](ui-internationalization-zh.md)。
- 字号：设置中可选择小、标准、大和特大，与同源 Admin 标签页共享，详见[统一字体大小](ui-font-size-zh.md)。

## 开关配置

SPEAR Console 默认启用（由 SMS HTTP gateway 提供 `/console` 路由）。可通过以下方式关闭：

- 配置文件：`enable_console = false`
- 环境变量：`SMS_ENABLE_CONSOLE=false`
- CLI：`--disable-console`（或 `--enable-console`）

## UI 设计原则（建议）

- 聊天为主：连接/调试相关能力不能挤占主聊天窗口的注意力。
- 渐进披露：默认只暴露一个 “Connect” 入口，细节按需展开。
- Same-origin 优先：避免让用户手动填写 Base URL 或复制不透明 ID。
- 状态清晰：展示 Connected/Connecting/Disconnected 与可操作的断线提示；会话详情保留完整原始失败原因。
- 断连收敛：当会话处于 disconnected 或 connecting 时，消息输入框与发送入口应禁用，避免产生“还能发但实际发不出去”的误导。
- 默认安全：限制并发请求数，明确展示限流/背压类错误。

## 助手消息格式

后端返回文本，不返回 HTML。Console 在流式接收和查看历史消息时，都按 CommonMark 渲染已累积的助手正文。用反引号标记行内代码，用可选带语言名的围栏标记可复制的代码块，用 `>` 标记引用。支持标题、列表、强调和链接。禁用原始 HTML，过滤不安全的链接协议；图片仅显示替代文字，不加载资源。用户输入沿用文本和代码块展示，系统日志仍显示纯文本。

## 布局

- 顶部栏：对话标题、endpoint、语言选择、连接状态菜单（`Connect` / `Disconnect`）与会话详情开关。
- 主区域：消息与输入区共用最大 760px 的居中阅读列。用户消息使用轻气泡，助手回复弱化边框。
- 导航默认宽 240px，桌面支持拖动调整与折叠。窄屏使用图标栏，同时保留对话操作、新建与设置入口。
- 会话详情默认关闭，仅打开时挂载，因此关闭期间不请求运行时数据；重新打开会刷新当前数据。窄屏详情覆盖右侧区域；Escape 或关闭按钮会将焦点还给入口。
- 输入区统一语音与发送控件。Enter 发送，Shift+Enter 换行，输入法选词确认不提交。斜杠提示不代表新增命令面板。
- 当连接抽屉或任意 modal 打开时，遮罩层应完全接管页面 chrome 上方的鼠标交互，包括左右侧栏的 resize handle，避免视觉上已被遮住的分隔线仍然响应 hover 或拖拽。

早期概念线框图（不代表当前视觉布局）：[spear-console-wireframe.svg](diagrams/spear-console-wireframe.svg)。

## 控件与操作浮层

- 浏览器默认 16px、选择标准字号时，常规按钮高 36px；复制、更多、折叠等次要控件使用 32px。两档统一使用 14px 标签、16px SVG 图标和 6px 圆角。文字和控件高度随字号偏好缩放。语音、发送、新建、设置及顶栏控件使用常规档。
- 粗指针设备的控件点击区域至少为 44px。顶栏原生语言选择器使用相同常规高度，不改变键盘操作或语言偏好行为。
- [`ConsoleButton`](../web-console/src/components/ConsoleButton.tsx) 包装共享基础组件，密度 token 集中于 [`console-controls.css`](../web-console/src/console-controls.css)。Admin 按钮尺寸与共享外观变体保持不变，不再添加单独的高度覆盖。
- 对话与连接操作共用 [`ActionPopover`](../web-console/src/components/ActionPopover.tsx)。外部指针/点击、焦点移出、Escape、选择操作、视口调整和祖先滚动都会关闭浮层；内部点击与禁用项不会关闭。Escape 将焦点还给入口；选择操作先恢复焦点再执行回调，让新对话框接管焦点。
- 浮层采用原生 Tab 顺序和普通按钮的展开控件语义，不声明为 ARIA 菜单。固定定位避免侧栏裁剪，下方空间不足时显示在入口上方。删除使用红色文字与轻量悬停背景，不再使用整块红底；删除行为不变。

## 连接模型

SPEAR Console 现在仅暴露 endpoint/session 连接模型：

1) 在 “Start a chat” 弹窗中选择 endpoint（可搜索的 `endpoint` 列表）。
2) Console 直接连接 `wss://<sms-host>:<sms-port>/e/{endpoint}/ws`。
3) Console 通过 WebSocket 与 SMS 交换 SSF frame。
   - 连接建立（`open`）后，Console 会为每个需要使用的 `stream_id` 先发送 SSF v1 CTRL(OPEN) 帧（`msgType=1`），之后才允许发送 DATA/COMMIT（不做兼容）。
   - 文本输入（默认 `stream_id=1`）：发送一条或多条 DATA 帧（`msgType=2`），并在输入完成后发送 COMMIT 帧（`msgType=3`）标记该段输入结束。
   - 语音输入（可选 `stream_id=2`）：按住说话开始时发送 CTRL(UTTERANCE_BEGIN)，持续发送 DATA(audio chunk)，松开时发送 COMMIT。完整协议见：[spear-console-voice-input-design-zh.md](./spear-console-voice-input-design-zh.md)。

外部不再支持按 `execution_id` 建立 Console 连接；如果需要定位某条 execution，请通过 Admin/观察能力查看，而不是直接 attach。

### 多客户端并发（同一 endpoint session）

- 支持：多个 WebSocket client 可以同时连接到同一个 endpoint 的 SMS 会话入口。
- 实现：SMS 会为当前选中的运行 execution 复用内部 upstream WS，并对每个 client 做 `stream_id` 重写与路由，避免不同 client 使用相同 `stream_id`（通常都是 `1`）导致串话。
- 限制：不建议多个 client 直接连同一个 spearlet execution 的内部 `/streams/ws`；该路径仅供 SMS 内部桥接使用。

## 信息展示

SPEAR Console 继续保持聊天主界面简洁，而右侧 Inspector 现在会展示：

- 当前连接目标与连接状态
- 所选 task/endpoint 的最近 gateway session
- 所选 session 的最近 trigger 活动
- 当运行时读模型只是有界热视图时的 retention 提示
- 跳转到 Admin 完整 runtime inspector 的入口，方便做 task 级调试

Inspector 打开期间，当连接真正进入 `connected` 后，会再次刷新一次 task 维度的 runtime summary，避免 endpoint gateway 刚创建出的首条 session/trigger 被更早一次“连接前空快照”覆盖掉。

Task/session/trigger 标识符仅缩短视觉展示，提示、无障碍名称与剪贴板保留完整值；复制失败时提供完整可选文本。流、语音与错误按区块展开，存在错误时默认展开。仅明确标记为 `system` 的消息折叠，不根据 “Connected” 等文字重新分类 guest 的助手输出；原始正文和代码块（包括末尾换行）保持不变。

当前文本 Composer 会把每个会话限制为单个 in-flight assistant turn。只要 assistant 回复仍在 streaming，输入框仍可继续编辑，但 `Send` 会保持禁用，直到当前 turn 完成或用户主动取消连接。这样可以和现有单一文本流模型保持一致，避免流式分片被错误写入后创建的占位气泡。

对于不是由本地 `Send` 动作触发、而是运行中 guest 主动推送的 assistant 文本输出（例如 RTASR transcript 行），Console 现在会在对应的 COMMIT 到来之前持续复用最近一个 streaming assistant 气泡。这样像 `[hh:mm:ss] ` 加 transcript 正文这类多 chunk 输出会保持在同一个 assistant turn 里，而不会被拆成多个气泡。

## 共享前端样式层

- Console 与 Admin 共用 [`theme.css`](../packages/web-ui/src/theme.css) 基础 token；Console 局部覆盖成对的深浅表面色与强调色，采用以对话为主的炭灰/绿色色板，不影响 Admin。
- 共享主题 token 现在也覆盖了 Console 使用到的语义色与表面语义，例如 success/warning、遮罩层基色和阴影基色，因此 dark/light 切换时不只是背景前景一致，状态与层次也会一起保持协调。
- Console 与 Admin 也共用同一个主题应用 Hook：`packages/web-ui/src/theme-mode.ts`，统一维护 `class`、`data-theme`、`color-scheme` 与本地持久化状态。
- Console 通过[共享包导出](../packages/web-ui/package.json)使用 `Button`、`Input`、`Textarea`、`Card` 与 `Select`，不依赖 Admin 源码路径。
- Console 与 Admin 现在也共用 `frontend-test/jsdom-polyfills.ts` 这份前端 Vitest jsdom helper，因此编辑器类组件依赖的浏览器几何回退能力会集中维护，不会在两个应用之间分叉。
- Console 组件在传递回调和 ref 时应优先使用显式 `Props` 类型与参数解构写法，这样新的 React hook lint 规则能把普通 props 与 ref 对象区分开，避免把渲染期 props 访问误判为 ref 读取。
- 会话选中态应优先在渲染阶段从持久化状态或首个可用会话派生，而不是依赖一个立即 `setState` 的同步 `useEffect` 回填默认值。
- Console 的语音控件也应尽量复用同一套按钮语言，使麦克风操作、split control 与模式菜单在视觉上继续与 Admin 基础控件保持一致。
- 两个应用都引入共享主题入口并沿用同一主题偏好；Console 的局部色板在其后生效。
- 顶部状态 chip 也应遵循同一套共享圆角语言，避免在周围控件都使用 Admin 盒状圆角时单独保留胶囊形态。
- 侧栏 eyebrow、分组标题、面板 caption 这类辅助标签，也应与 Admin 的次级文字保持同样克制的字重与字距节奏。
- 辅助文字与诊断值使用 12px 基线，聊天正文使用 14–15px 和舒适行高；空状态标题提供更明确的视觉入口。
- 样式按职责拆分：[`console-layout.css`](../web-console/src/console-layout.css) 负责色板、导航、顶栏与响应式；[`console-chat.css`](../web-console/src/console-chat.css) 负责消息与输入区；[`console-inspector.css`](../web-console/src/console-inspector.css) 负责详情；[`main.css`](../web-console/src/main.css) 保留通用控件与浮层。
- 随着 shared primitive 覆盖范围扩大，`web-console/src/main.css` 中遗留的旧控件类应优先删除，而不是继续在原地重复换皮。

## 为什么用选择弹窗

SPEAR Console 默认假设 same-origin，因此不暴露 “SMS Base URL” 输入，降低误配置与操作成本。

选择弹窗用于避免用户手动复制粘贴 endpoint，并在 UI 中展示 task 的基础信息。

## 使用到的 SMS HTTP API

- `GET /api/v1/tasks`
- `GET /api/v1/tasks/{task_id}`
- `GET /api/v1/tasks/{task_id}/gateway-sessions`
- `GET /api/v1/tasks/{task_id}/gateway-sessions/{session_id}`
- `GET /api/v1/tasks/{task_id}/gateway-triggers`
- `GET /e/{endpoint}/ws`

## 常见问题排查

### Console 发消息后一直等待、SMS 日志提示 404 Not Found

典型日志：

- `register execution stream client failed ... connect upstream failed ... HTTP 404`

含义：SMS 已经收到了 Console 的 endpoint WebSocket 连接，但在连接 spearlet 上游 WS（内部 execution `/streams/ws`）时打到了错误的地址/端口，导致握手 404，流无法建立，Console 无法收到返回。

优先检查：

- node 注册信息是否正确：`node.ip_address` 不能是 `0.0.0.0/::`，`node.http_port` 需要指向 spearlet 的 HTTP gateway 端口。
- spearlet 是否正确“对外宣告” IP：
  - 本机跑：可设置 `SPEARLET_ADVERTISE_IP=127.0.0.1`
  - K8s：优先注入 `POD_IP`，或显式设置 `SPEARLET_ADVERTISE_IP=<PodIP/可达IP>`

### Console 断开连接后看不到失败原因

Console 把非预期 WebSocket 关闭事件写入 `conn_error`。顶栏提供重连提示与错误入口，Inspector 展示完整原始原因。重连通过既有传输逻辑复用保留的 endpoint，不新增自动重试循环。

[连接 hook](../web-console/src/hooks/useSpearConnection.ts) 按会话持有客户端和当前本地回复 ID；切换选中的聊天不会转移连接。替换或关闭套接字会使其回调失效，卸载时释放所有客户端。收到帧时先固定目标，再由 React 应用[消息变换](../web-console/src/models/assistantTurn.ts)。这能隔离已退出连接的回调，但不会为同一套接字上未标记轮次的 SSF 帧增加协议级回复 ID。

连接抽屉打开时聚焦端点搜索框。Tab 在抽屉内循环；Escape 关闭抽屉，若入口仍在页面上则恢复焦点。

预期行为：

- 用户手动点击断开时，UI 保持安静，并清空上一次连接错误。
- 用户手动点击断开时，UI 还会清空当前 `endpoint` 目标；下一次点击 `Connect` 需要重新选择 endpoint。
- 如果 close frame 自带 reason，UI 会显示 `websocket disconnected (code <code>): <reason>`。
- 如果是异常关闭但没有 reason，UI 会显示类似 `connection closed unexpectedly` 的兜底文案。
- 只有在会话处于 disconnected、没有错误载荷且仍保留连接目标时，自动重连才会继续生效。

服务端可观测性：

- SMS 现在会在 `stream_ws_proxy` 中记录客户端 close frame 的 `close_code` 和 `close_reason`。
- 真正的 runtime 失败通常仍会更早出现在 spearlet 日志中；SMS 的 close 日志用于把前端断连与下游关闭顺序关联起来。

## 回归测试

- [控件测试](../web-console/src/components/ConsoleControls.test.tsx)：密度/属性/ref 透传、外部与键盘关闭、焦点归属、禁用操作、连接操作与监听清理。像素几何与触屏点击区域需在真实浏览器中验证。
- [展示测试](../web-console/src/components/ConsolePresentation.test.tsx)：按角色折叠、正文/代码原样保留、标识符复制与失败、独立导航操作及连接控件。
- [输入区测试](../web-console/src/components/Composer.test.tsx)：连接/流式门禁、输入法与多行 Enter。
- [App 集成测试](../web-console/src/language.test.tsx)：语言、连接/草稿保留、按需详情、焦点返回与原 endpoint 重连。
- [Inspector 测试](../web-console/src/components/Inspector.test.tsx)：运行时数据、保留窗口与刷新。
