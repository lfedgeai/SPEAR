/** Verify cache scope, invalidation and failure using the real QueryClient.
 * 使用真实 QueryClient 验证缓存范围、失效与失败行为。 */
import type { PropsWithChildren } from 'react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, cleanup, renderHook, waitFor } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { useListTotal } from './useListTotal'

afterEach(cleanup)

function setup() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  const wrapper = ({ children }: PropsWithChildren) => <QueryClientProvider client={client}>{children}</QueryClientProvider>
  return { client, wrapper }
}

describe('useListTotal', () => {
  it('reuses stable scope across rerenders and refreshes on family invalidation', async () => {
    const { client, wrapper } = setup()
    const load = vi.fn().mockResolvedValueOnce(25).mockResolvedValue(26)
    const hook = renderHook(() => useListTotal(['tasks', 'p-1'], load), { wrapper })
    await waitFor(() => expect(hook.result.current.data).toBe(25))
    hook.rerender()
    expect(load).toHaveBeenCalledTimes(1)
    await act(() => client.invalidateQueries({ queryKey: ['tasks'] }))
    await waitFor(() => expect(hook.result.current.data).toBe(26))
    expect(load).toHaveBeenCalledTimes(2)
  })

  it('does not reuse another project count while the new scope is loading', async () => {
    const { wrapper } = setup()
    const first = vi.fn().mockResolvedValue(25)
    const second = vi.fn(() => new Promise<number>(() => {}))
    const hook = renderHook(({ id }) => useListTotal(['tasks', id], id === 'p-1' ? first : second),
      { wrapper, initialProps: { id: 'p-1' } })
    await waitFor(() => expect(hook.result.current.data).toBe(25))
    hook.rerender({ id: 'p-2' })
    expect(hook.result.current.data).toBeUndefined()
    expect(hook.result.current.isPending).toBe(true)
  })

  it('preserves missing counts as null and does not reinterpret them as zero', async () => {
    const { wrapper } = setup()
    const hook = renderHook(() => useListTotal(['objects'], async () => undefined), { wrapper })
    await waitFor(() => expect(hook.result.current.isSuccess).toBe(true))
    expect(hook.result.current.data).toBeNull()
  })
})
