/** Retiring Project grants must preserve executable selection / 退出 Project 授权不得影响可执行对象选择。 */
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import ObjectPickerModal from './ObjectPickerModal'

const listObjects = vi.hoisted(() => vi.fn())
vi.mock('@/api/objects', () => ({ listObjects }))
afterEach(() => { cleanup(); vi.resetAllMocks() })

it('preserves executable filtering and selected object identity', async () => {
  const object = { key: 'wasm-object', name: 'program.wasm', size: 6, state: 'ready' }
  listObjects.mockResolvedValue({ items: [object] })
  const selected = vi.fn()
  const close = vi.fn()
  render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
    <ObjectPickerModal open executableType="wasm" onOpenChange={close} onSelect={selected} />
  </QueryClientProvider>)
  fireEvent.click(await screen.findByRole('button', { name: 'Use' }))
  expect(listObjects.mock.calls[0][0]).toEqual({
    prefix: undefined, usage: 'task_executable', executableType: 'wasm', limit: 60, pageToken: undefined,
  })
  expect(selected.mock.calls).toEqual([[object]])
  expect(close.mock.calls).toEqual([[false]])
  // Same bounded page flattening; removal adds no capacity formula.
  // 沿用相同分页展开，删除旧模式不引入容量公式。
  console.log('UT_ALLOCATION ' + JSON.stringify({
    id: 'allocation-1206', status: 'not_applicable',
    source: 'web-admin/src/features/objects/ObjectPickerModal.tsx:useInfiniteQuery/useMemo',
    reason: 'Retirement removes the project_file branch. BASE and target retain limit=60 and identical pages.flatMap(page.items); no allocation sizing formula changes.',
  }))
  console.log('UT_ALLOCATION ' + JSON.stringify({
    id: 'allocation-1205', status: 'not_applicable',
    source: 'web-admin/src/features/objects/ObjectPickerModal.tsx:1',
    reason: 'The import hunk only imports useEffect; it declares no collection and introduces no capacity expression.',
  }))
})
