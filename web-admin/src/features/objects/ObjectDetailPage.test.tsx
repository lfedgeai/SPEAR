import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { cleanup, render, screen } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const mockHeadObject = vi.fn()
const mockListObjectConsumers = vi.fn()
const mockDeleteObject = vi.fn()
const mockPinObject = vi.fn()
const mockUnpinObject = vi.fn()
const mockRetainObject = vi.fn()
const mockReleaseObject = vi.fn()

vi.mock('@/api/objects', () => ({
  headObject: (key: string) => mockHeadObject(key),
  listObjectConsumers: (key: string) => mockListObjectConsumers(key),
  deleteObject: (key: string) => mockDeleteObject(key),
  pinObject: (key: string) => mockPinObject(key),
  unpinObject: (key: string) => mockUnpinObject(key),
  retainObject: (key: string) => mockRetainObject(key),
  releaseObject: (key: string) => mockReleaseObject(key),
  getObjectDownloadUrl: (key: string) => `/admin/api/objects/${key}/content`,
}))

import ObjectDetailPage from '@/features/objects/ObjectDetailPage'

function renderPage(initialPath: string) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: 0 } },
  })
  return render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[initialPath]}>
        <Routes>
          <Route path="/objects/:key" element={<ObjectDetailPage />} />
          <Route path="/tasks/:taskId" element={<div>task detail</div>} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  )
}

describe('ObjectDetailPage', () => {
  beforeEach(() => {
    mockHeadObject.mockReset()
    mockListObjectConsumers.mockReset()
    mockDeleteObject.mockReset()
    mockPinObject.mockReset()
    mockUnpinObject.mockReset()
    mockRetainObject.mockReset()
    mockReleaseObject.mockReset()

    mockHeadObject.mockResolvedValue({
      key: 'obj-1',
      name: 'demo.wasm',
      size: 16,
      state: 'ready',
      refCount: 0,
      pinned: false,
      activeConsumerCount: 1,
      blockingDelete: true,
      classification: {
        source: 'user_uploaded',
        kind: 'executable_wasm',
        taskExecutableTypes: ['wasm'],
      },
    })
    mockListObjectConsumers.mockResolvedValue({
      key: 'obj-1',
      activeConsumerCount: 1,
      blockingDelete: true,
      consumers: [
        {
          kind: 'task_executable',
          consumerId: 'task-1',
          consumerDisplayName: 'demo-task',
          consumerStatus: 'active',
          taskId: 'task-1',
          taskName: 'demo-task',
          taskStatus: 'active',
          endpoint: 'demo-endpoint',
        },
      ],
    })
  })

  afterEach(() => {
    vi.clearAllMocks()
    cleanup()
  })

  it('shows active task consumers and disables delete when deletion is blocked', async () => {
    renderPage('/objects/obj-1')

    await screen.findByText('Used By')
    await screen.findByText('demo-task')
    expect(screen.getByRole('link', { name: 'task-1' }).getAttribute('href')).toBe('/tasks/task-1')
    expect(screen.getByRole('button', { name: /delete/i }).hasAttribute('disabled')).toBe(true)
    expect(screen.getByText(/Delete is blocked by 1 active task consumer/i)).toBeTruthy()
  })
})
