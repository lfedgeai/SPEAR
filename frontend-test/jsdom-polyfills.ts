/// Install shared jsdom polyfills used by frontend Vitest suites.
/// 安装前端 Vitest 测试共享使用的 jsdom polyfill。
export function installSharedJsdomPolyfills(): void {
  /// Create a stable empty DOMRectList for geometry fallbacks in jsdom.
  /// 为 jsdom 中的几何回退创建稳定的空 DOMRectList。
  function createEmptyDomRectList(): DOMRectList {
    return {
      length: 0,
      item: () => null,
      [Symbol.iterator]: function* (): IterableIterator<DOMRect> {
        yield* []
      },
    } as unknown as DOMRectList
  }

  /// CodeMirror expects browser Range geometry APIs, but jsdom does not fully implement them.
  /// CodeMirror 依赖浏览器里的 Range 几何 API，而 jsdom 默认并未完整实现。
  if (typeof Range !== 'undefined') {
    if (typeof Range.prototype.getClientRects !== 'function') {
      Object.defineProperty(Range.prototype, 'getClientRects', {
        configurable: true,
        value: () => createEmptyDomRectList(),
      })
    }

    if (typeof Range.prototype.getBoundingClientRect !== 'function') {
      Object.defineProperty(Range.prototype, 'getBoundingClientRect', {
        configurable: true,
        value: () =>
          typeof DOMRect === 'function'
            ? new DOMRect(0, 0, 0, 0)
            : ({ x: 0, y: 0, width: 0, height: 0, top: 0, right: 0, bottom: 0, left: 0 } as DOMRect),
      })
    }
  }
}
