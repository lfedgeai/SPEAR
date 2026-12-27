// Compare complete catalog keys and interpolation tokens without importing either app.
// 比对完整文案键与插值参数，不依赖任何应用。
function flatten(value: object, prefix = ''): Record<string, string> {
  return Object.fromEntries(Object.entries(value).flatMap(([key, item]) => {
    const path = prefix ? `${prefix}.${key}` : key
    return typeof item === 'string' ? [[path, item]] : Object.entries(flatten(item, path))
  }))
}

export function catalogContract(value: object) {
  return Object.entries(flatten(value)).sort(([a], [b]) => a.localeCompare(b))
    .map(([key, text]) => ({ key, nonempty: text.length > 0, tokens: text.match(/\{\{[^}]+\}\}/g)?.sort() ?? [] }))
}
