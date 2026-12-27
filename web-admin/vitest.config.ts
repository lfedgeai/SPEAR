import { defineConfig, mergeConfig } from 'vitest/config'
import viteConfig from './vite.config'

// Use the production JSX transform for shared components / 共享组件沿用生产 JSX 转换。
export default mergeConfig(viteConfig, defineConfig({
  test: {
    environment: 'jsdom',
    // Include unimported application sources in the denominator. / 统计未被测试导入的应用源码。
    coverage: {
      provider: 'v8',
      include: ['src/**/*.{ts,tsx}'],
      exclude: ['**/*.{test,spec}.{ts,tsx}', '**/*.d.ts'],
      reporter: ['text-summary', 'html', 'json-summary', 'lcovonly'],
      reportsDirectory: '../target/coverage/web-admin',
    },
    // Transform the local TypeScript package / 转换本地 TypeScript 包。
    server: { deps: { inline: ['@spear/web-ui'] } },
    setupFiles: ['./vitest.setup.ts'],
  },
}))
