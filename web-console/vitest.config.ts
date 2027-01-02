import { defineConfig, mergeConfig } from 'vitest/config'
import viteConfig from './vite.config'

// Use the production JSX transform for shared components / 共享组件沿用生产 JSX 转换。
export default mergeConfig(viteConfig, defineConfig({
  // Canonical shared-package paths keep coverage out of node_modules exclusions.
  // 共享包使用规范路径，避免覆盖率被 node_modules 排除规则吞掉。
  resolve: { preserveSymlinks: false, dedupe: ['react', 'react-dom', 'react-i18next', 'i18next'] },
  test: {
    environment: 'jsdom',
    // Include unimported app/shared sources; report the two ownership groups separately.
    // 包含未导入的应用/共享源码，两类归属分别统计。
    coverage: {
      provider: 'v8',
      include: ['src/**/*.{ts,tsx}', '../packages/web-ui/src/**/*.{ts,tsx}'],
      allowExternal: true,
      exclude: ['**/*.{test,spec}.{ts,tsx}', '**/*.d.ts'],
      reporter: ['text-summary', 'html', 'json-summary', 'lcovonly'],
      reportsDirectory: process.env.COVERAGE_REPORT_DIR || '../target/coverage/web-console',
    },
    setupFiles: ['./vitest.setup.ts'],
    // Transform the shared hook dependency so React deduplication also applies in tests.
    // 转换共享 hook 依赖，让测试环境也遵循 React 去重配置。
    server: { deps: { inline: ['@spear/web-ui'] } },
  },
}))
