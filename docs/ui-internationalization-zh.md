# 界面语言偏好

## 使用体验

Admin 与 Web Console 在顶栏和设置中提供同一个语言选择器，选项为跟随浏览器、简体中文和 English。使用语言图标和语言自身名称，不使用国旗。切换即时生效，无需刷新页面。

设置中还提供独立于语言和主题的[统一字体大小偏好](ui-font-size-zh.md)。

这是个人浏览器偏好，不是 SMS 全局设置。localStorage 的 `SP_LANGUAGE` 保存 `auto`、`zh` 或 `en`。只有协议、域名和端口都相同的标签页与两个应用才共享偏好；不同源独立保存。

显式选择优先。跟随浏览器按 `navigator.languages` 顺序匹配中文或英文标签，无匹配时回退英文。中文变体目前统一使用简体中文。存储非法或不可读时回退跟随浏览器；写入被禁用时仍可在内存中切换。

## 架构

- [共享运行时](../packages/web-ui/src/i18n/runtime.ts) 统一管理 i18next 实例、持久化、通知、浏览器事件及页面语言和标题。
- [React 绑定](../packages/web-ui/src/i18n/react.ts) 显式使用该实例。切换语言不会重新挂载应用。
- [LanguageSelect](../packages/web-ui/src/i18n/LanguageSelect.tsx) 与 [LanguagePreferences](../packages/web-ui/src/i18n/LanguagePreferences.tsx) 由两个应用复用。
- [Admin 文案目录](../web-admin/src/i18n/index.ts) 按功能拆分；[Console 文案目录](../web-console/src/i18n/index.ts) 独立注册。中英文 JSON 资源随构建发布。
- 浏览器监听器在各入口只安装一次，HMR 时清理。同页面选择器共用订阅，其他标签通过 `storage` 同步，自动模式响应 `languagechange`。

两端都从 `@spear/web-ui` 的公开入口导入 i18n。React 和 i18n 库均为 peer dependency；Vitest 使用应用的 Vite 配置转换共享包。

## 内容边界

翻译界面标签、帮助、占位符、无障碍标签、本地校验、已知状态和模板说明。资源标识符、API 值、用户输入、聊天消息、日志、代码和后端原始错误保持不变。未知状态原样显示。界面语言不修改模型提示词或回答语言。

数字、日期和百分比通过 Intl 使用当前语言区域。语言切换不改变时区。已经产生的 toast 和保存在状态中的操作错误保留产生时的语言，新消息使用当前语言。

## 维护规范

使用语义化键和完整插值句子。导航键、测试 ID、查询键和请求值不依赖翻译。复数使用 i18next 规则，不拼接英文词尾。模板标签按稳定模板 ID 查找，不翻译预设值，也不把语言加入表单初始化或连接 effect。

中英文目录同时新增等价条目，保持插值参数一致。渲染组件使用共享 hook，事件调用型辅助函数使用共享实例；缓存翻译结果时不能遗漏语言依赖。

## 验证

- [偏好测试](../web-admin/src/contracts/language.test.ts)：优先级、存储禁用、事件同步、清理、页面元数据及未知状态。
- [目录测试](../web-admin/src/i18n/catalogs.test.ts)：键和参数一致性、模板 ID 及特殊字符原样保留。
- [设置测试](../web-admin/src/features/settings/SettingsPage.test.tsx)：双入口、稳定导航、草稿保留及服务端保存行为不变。
- [控制台测试](../web-console/src/language.test.tsx)：无聊天时可切换、连接实例不变、持续接收流、草稿和用户内容保留。

在两个前端目录分别运行已有 npm test、lint 和 build 命令。浏览器验收应覆盖两种主题、窄屏、刷新持久化及两个同源标签。部署和真实模型、语音服务验收独立于这些隔离测试。
