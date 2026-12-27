import { useState } from 'react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const mockListObjects = vi.fn()
const mockPutObject = vi.fn()
const mockDeleteObject = vi.fn()
const mockPinObject = vi.fn()
const mockUnpinObject = vi.fn()
const mockRetainObject = vi.fn()
const mockReleaseObject = vi.fn()
const toastSuccess = vi.fn()
const toastError = vi.fn()
const toastWarning = vi.fn()

vi.mock('@/api/objects', () => ({
  listObjects: (input: unknown) => mockListObjects(input),
  putObject: (file: File) => mockPutObject(file),
  deleteObject: (key: string) => mockDeleteObject(key),
  pinObject: (key: string) => mockPinObject(key),
  unpinObject: (key: string) => mockUnpinObject(key),
  retainObject: (key: string) => mockRetainObject(key),
  releaseObject: (key: string) => mockReleaseObject(key),
  getObjectDownloadUrl: (key: string) => `/admin/api/objects/${key}/content`,
}))

vi.mock('sonner', () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccess(...args),
    error: (...args: unknown[]) => toastError(...args),
    warning: (...args: unknown[]) => toastWarning(...args),
  },
}))

import ObjectPickerModal from '@/features/objects/ObjectPickerModal'
import ObjectsPage from '@/features/objects/ObjectsPage'

function renderPage() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: 0 } },
  })

  function Harness() {
    const [pickerOpen, setPickerOpen] = useState(true)

    return (
      <QueryClientProvider client={client}>
        <MemoryRouter>
          <ObjectsPage />
          <ObjectPickerModal
            open={pickerOpen}
            onOpenChange={setPickerOpen}
            executableType="wasm"
            onSelect={vi.fn()}
          />
        </MemoryRouter>
      </QueryClientProvider>
    )
  }

  return render(<Harness />)
}

describe('ObjectsPage', () => {
  beforeEach(() => {
    mockListObjects.mockReset()
    mockPutObject.mockReset()
    mockDeleteObject.mockReset()
    mockPinObject.mockReset()
    mockUnpinObject.mockReset()
    mockRetainObject.mockReset()
    mockReleaseObject.mockReset()
    toastSuccess.mockReset()
    toastError.mockReset()
    toastWarning.mockReset()
  })

  afterEach(() => {
    vi.clearAllMocks()
    cleanup()
  })

  it('refreshes an active executable object picker after uploading a new wasm object', async () => {
    let pickerRequests = 0
    mockListObjects.mockImplementation(async (params?: { usage?: string }) => {
      if (params?.usage === 'task_executable') {
        pickerRequests += 1
        if (pickerRequests === 1) {
          return {
            items: [
              {
                key: 'objects/old.wasm',
                name: 'old.wasm',
                size: 128,
                updatedAt: 1_700_000_100,
              },
            ],
            totalCount: 1,
            nextPageToken: undefined,
          }
        }
        return {
          items: [
            {
              key: 'objects/new.wasm',
              name: 'new.wasm',
              size: 256,
              updatedAt: 1_700_000_200,
            },
          ],
          totalCount: 1,
          nextPageToken: undefined,
        }
      }

      return {
        items: [
          {
            key: 'objects/new.wasm',
            name: 'new.wasm',
            size: 256,
            updatedAt: 1_700_000_200,
            refCount: 0,
            pinned: false,
            state: 'ready',
            classification: {
              source: 'user_uploaded',
              kind: 'executable_wasm',
              taskExecutableTypes: ['wasm'],
            },
          },
        ],
        totalCount: 1,
        nextPageToken: undefined,
      }
    })
    mockPutObject.mockResolvedValue({
      success: true,
      key: 'objects/new.wasm',
      uri: 'object://objects/new.wasm',
    })

    renderPage()

    const pickerRegion = await screen.findByTestId('object-picker-scroll-region')
    await within(pickerRegion).findByText('old.wasm')
    expect(screen.getByTestId('objects-catalog-layout')).toHaveClass('min-w-[1120px]')
    expect(screen.getByTestId('object-picker-layout')).toHaveClass('min-w-[720px]')

    const input = screen.getByTestId('objects-input') as HTMLInputElement
    const file = new File(['wasm'], 'new.wasm', { type: 'application/wasm' })
    fireEvent.change(input, { target: { files: [file] } })
    fireEvent.click(screen.getByTestId('objects-upload'))

    await waitFor(() => {
      expect(mockPutObject).toHaveBeenCalledWith(expect.objectContaining({ name: 'new.wasm' }))
    })
    await waitFor(() => {
      expect(pickerRequests).toBeGreaterThanOrEqual(2)
    })
    await within(pickerRegion).findByText('new.wasm')
    expect(within(pickerRegion).queryByText('old.wasm')).toBeNull()
  })

  it('defaults to the full catalog and lets operators filter by source', async () => {
    mockListObjects.mockImplementation(async (params?: { usage?: string; source?: string; limit?: number }) => {
      if (params?.usage === 'task_executable') {
        return {
          items: [],
          totalCount: 0,
          nextPageToken: undefined,
        }
      }
      if (params?.source === 'execution_artifact') {
        return {
          items: [
            {
              key: 'captures/run-1/stdout.json',
              name: 'stdout.json',
              size: 64,
              updatedAt: 1_700_000_300,
              refCount: 0,
              pinned: false,
              state: 'ready',
              classification: {
                source: 'execution_artifact',
                kind: 'capture_artifact',
                taskExecutableTypes: [],
              },
            },
          ],
          totalCount: 1,
          nextPageToken: undefined,
        }
      }
      return {
        items: [
          {
            key: 'objects/uploaded.wasm',
            name: 'uploaded.wasm',
            size: 128,
            updatedAt: 1_700_000_100,
            refCount: 0,
            pinned: false,
            state: 'ready',
            classification: {
              source: 'user_uploaded',
              kind: 'executable_wasm',
              taskExecutableTypes: ['wasm'],
            },
          },
          {
            key: 'captures/run-1/stdout.json',
            name: 'stdout.json',
            size: 64,
            updatedAt: 1_700_000_300,
            refCount: 0,
            pinned: false,
            state: 'ready',
            classification: {
              source: 'execution_artifact',
              kind: 'capture_artifact',
              taskExecutableTypes: [],
            },
          },
        ],
        totalCount: 2,
        nextPageToken: undefined,
      }
    })

    renderPage()

    await screen.findByText('uploaded.wasm')
    await screen.findByText('stdout.json')
    expect(screen.getAllByText('Uploaded').length).toBeGreaterThan(0)
    expect(screen.getAllByText('Execution artifact').length).toBeGreaterThan(0)
    expect(mockListObjects).toHaveBeenCalledWith(
      expect.objectContaining({ limit: 20, pageToken: undefined, prefix: undefined, source: undefined }),
    )

    fireEvent.change(screen.getByTestId('objects-source-filter'), {
      target: { value: 'execution_artifact' },
    })

    await waitFor(() => {
      expect(mockListObjects).toHaveBeenCalledWith(
        expect.objectContaining({ limit: 20, pageToken: undefined, prefix: undefined, source: 'execution_artifact' }),
      )
    })
    await screen.findByText('stdout.json')
    expect(screen.queryByText('uploaded.wasm')).toBeNull()
  })
})
