// Inspect source imports without loading either application's runtime.
// 只检查源码依赖，不加载任何应用的运行时。
import { readFileSync, readdirSync } from 'node:fs'
import { dirname, join, relative, resolve, sep } from 'node:path'

type Owner = 'web-admin' | 'web-console' | 'packages/web-ui'
const shared: Owner = 'packages/web-ui'

function inside(parent: string, file: string) {
  const path = relative(parent, file)
  return path !== '..' && !path.startsWith(`..${sep}`)
}

export function sourceBoundary(root: string) {
  const manifest = JSON.parse(readFileSync(join(root, shared, 'package.json'), 'utf8'))
  const publicImports = new Set(Object.keys(manifest.exports).map(key => key.replace(/^\./, manifest.name)))
  const peers = new Set(Object.keys({ ...manifest.dependencies, ...manifest.peerDependencies }))
  return (owner: Owner, file: string, spec: string): boolean => {
    if (spec.startsWith('@/')) {
      return owner !== shared && inside(join(root, owner, 'src'), resolve(root, owner, 'src', spec.slice(2)))
    }
    if (spec.startsWith('.') || spec.startsWith('/')) {
      const target = resolve(dirname(file), spec)
      return inside(join(root, owner), target) ||
        (owner !== shared && /\.(test|spec)\.[jt]sx?$/.test(file) && inside(join(root, 'frontend-test'), target))
    }
    if (/^(?:web-admin|web-console|sms-web-admin|spear-console)(?:\/|$)/.test(spec)) return false
    if (owner === shared) return peers.has(spec.match(/^(?:@[^/]+\/)?[^/]+/)?.[0] ?? '')
    if (/^@spear\/web-ui(?:\/|$)/.test(spec)) return publicImports.has(spec)
    return true
  }
}

// Use the consuming app's TypeScript scanner, preserving independent installations.
// 使用当前应用自己的 TypeScript 扫描器，保留两个独立的安装环境。
export function checkSources(root: string, owner: Owner, imports: (source: string) => readonly { fileName: string }[]) {
  const allowed = sourceBoundary(root)
  const violations: string[] = []
  function walk(dir: string) {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const file = join(dir, entry.name)
      if (entry.isDirectory()) { walk(file); continue }
      if (!/\.(?:[cm]?[jt]sx?|css)$/.test(file)) continue
      const source = readFileSync(file, 'utf8')
      const specs = file.endsWith('.css')
        ? Array.from(source.replace(/\/\*[\s\S]*?\*\//g, '').matchAll(/@import\s+(?:url\(\s*)?(?:["']([^"']+)["']|([^)'"\s;]+))/gi), m => m[1] ?? m[2])
        : imports(source).map(ref => ref.fileName)
      for (const spec of specs) if (!allowed(owner, file, spec)) violations.push(`${relative(root, file)}: ${spec}`)
    }
  }
  walk(join(root, owner, 'src'))
  return violations.sort()
}
