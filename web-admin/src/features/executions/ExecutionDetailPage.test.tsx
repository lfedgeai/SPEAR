import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter, Routes, Route } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import ExecutionDetailPage from '@/features/executions/ExecutionDetailPage'

const mockGetExecution = vi.fn()
const mockGetExecutionLogs = vi.fn()
const mockGetExecutionCaptures = vi.fn()
const mockGetExecutionArtifactText = vi.fn()
const mockTerminateExecution = vi.fn()
const mockDeleteExecutionHistory = vi.fn()

function readEditorText() {
  return Array.from(document.querySelectorAll('.cm-line'))
    .map((element) => element.textContent || '')
    .join('\n')
}

vi.mock('@/api/instanceExecution', () => ({
  getExecution: (executionId: string) => mockGetExecution(executionId),
}))

vi.mock('@/api/captures', () => ({
  getExecutionCaptures: (executionId: string) => mockGetExecutionCaptures(executionId),
  getExecutionArtifactText: (input: unknown) => mockGetExecutionArtifactText(input),
  getExecutionArtifactDownloadUrl: ({ execution_id, path }: { execution_id: string; path: string }) =>
    `/admin/api/executions/${encodeURIComponent(execution_id)}/artifacts/content/${encodeURIComponent(path)}`,
}))

vi.mock('@/api/logs', () => ({
  getExecutionLogs: (input: unknown) => mockGetExecutionLogs(input),
}))

vi.mock('@/api/control', () => ({
  terminateExecution: (input: unknown) => mockTerminateExecution(input),
  deleteExecutionHistory: (input: unknown) => mockDeleteExecutionHistory(input),
}))

function renderPage(initialPath: string) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: 0 } },
  })
  return render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[initialPath]}>
        <Routes>
          <Route path="/executions/:executionId" element={<ExecutionDetailPage />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  )
}

describe('ExecutionDetailPage', () => {
  beforeEach(() => {
    mockGetExecution.mockReset()
    mockGetExecutionLogs.mockReset()
    mockGetExecutionCaptures.mockReset()
    mockGetExecutionArtifactText.mockReset()
    mockTerminateExecution.mockReset()
    mockDeleteExecutionHistory.mockReset()
    mockGetExecutionLogs.mockResolvedValue({
      success: true,
      execution_id: 'e-1',
      lines: [],
      next_cursor: '0',
      truncated: false,
      completed: true,
    })
    mockGetExecutionCaptures.mockResolvedValue({
      found: false,
      execution_id: 'e-1',
      manifest: {
        execution_id: 'e-1',
        next_capture_index: 1,
        captures: [],
      },
    })
    mockGetExecutionArtifactText.mockResolvedValue({
      body: '{"ok":true}',
      contentType: 'application/json',
    })
    mockDeleteExecutionHistory.mockResolvedValue({
      success: true,
      execution_id: 'e-1',
    })
  })

  afterEach(() => {
    vi.clearAllMocks()
    cleanup()
  })

  it('disables Logs button when log_ref is missing', async () => {
    mockGetExecution.mockResolvedValue({
      success: true,
      found: true,
      execution: {
        execution_id: 'e-1',
        invocation_id: 'inv-1',
        task_id: 't-1',
        function_name: 'f1',
        node_uuid: 'n-1',
        instance_id: 'i-1',
        status: 'completed',
        started_at_ms: 1000,
        completed_at_ms: 2000,
        updated_at_ms: 2000,
        metadata: {},
        log_ref: null,
      },
    })

    renderPage('/executions/e-1')

    await screen.findByText('Run summary')
    const logsButton = screen.getByRole('button', { name: 'Logs' }) as HTMLButtonElement
    expect(logsButton.disabled).toBe(true)
  })

  it('opens logs dialog and refreshes execution detail', async () => {
    mockGetExecution.mockResolvedValue({
      success: true,
      found: true,
      execution: {
        execution_id: 'e-1',
        invocation_id: 'inv-1',
        task_id: 't-1',
        function_name: 'f1',
        node_uuid: 'n-1',
        instance_id: 'i-1',
        status: 'completed',
        started_at_ms: 1000,
        completed_at_ms: 2000,
        updated_at_ms: 2000,
        metadata: {},
        log_ref: {
          backend: 'b1',
          uri_prefix: 'u1',
          content_type: 'text/plain',
          compression: '',
        },
      },
    })

    renderPage('/executions/e-1')

    await screen.findByText('Run summary')

    const refresh = screen.getByRole('button', { name: 'Refresh' })
    fireEvent.click(refresh)
    await waitFor(() => expect(mockGetExecution).toHaveBeenCalledTimes(2))

    const logsButton = screen.getByRole('button', { name: 'Logs' })
    fireEvent.click(logsButton)

    await screen.findByText('Execution logs')
  })

  it('renders grouped captures and previews JSON artifacts', async () => {
    mockGetExecution.mockResolvedValue({
      success: true,
      found: true,
      execution: {
        execution_id: 'e-1',
        invocation_id: 'inv-1',
        task_id: 't-1',
        function_name: 'f1',
        node_uuid: 'n-1',
        instance_id: 'i-1',
        status: 'completed',
        started_at_ms: 1000,
        completed_at_ms: 2000,
        updated_at_ms: 2000,
        metadata: {},
        log_ref: null,
      },
    })
    mockGetExecutionCaptures.mockResolvedValue({
      found: true,
      execution_id: 'e-1',
      manifest: {
        execution_id: 'e-1',
        next_capture_index: 2,
        captures: [
          {
            execution_id: 'e-1',
            capture_index: 1,
            captured_at_ms: 1234,
            metadata: { mode: 'single' },
            artifacts: [
              {
                layer: 'semantic',
                path: 'backend_calls/capture-1/semantic.json',
                file_name: 'semantic.json',
                content_type: 'application/json',
                content_encoding: null,
                size_bytes: 20,
                created_at_ms: 1234,
                metadata: { layer: 'semantic' },
              },
            ],
          },
        ],
      },
    })

    renderPage('/executions/e-1')

    await screen.findByRole('button', { name: 'Captures' })
    expect(await screen.findByText('Capture #1')).toBeTruthy()

    fireEvent.click(screen.getByRole('button', { name: /Capture #1/i }))
    await screen.findByText('semantic.json')

    fireEvent.click(screen.getByRole('button', { name: 'Preview' }))
    await screen.findByText(/Artifact preview/)
    expect(mockGetExecutionArtifactText).toHaveBeenCalledWith({
      execution_id: 'e-1',
      path: 'backend_calls/capture-1/semantic.json',
    })
    await waitFor(() => {
      expect(readEditorText()).toContain('{\n  "ok": true\n}')
    })
  })

  it('enables history deletion for terminal executions', async () => {
    mockGetExecution.mockResolvedValue({
      success: true,
      found: true,
      execution: {
        execution_id: 'e-1',
        invocation_id: 'inv-1',
        task_id: 't-1',
        function_name: 'f1',
        node_uuid: 'n-1',
        instance_id: 'i-1',
        status: 'completed',
        started_at_ms: 1000,
        completed_at_ms: 2000,
        updated_at_ms: 2000,
        metadata: {},
        log_ref: null,
      },
    })

    renderPage('/executions/e-1')

    await waitFor(() => {
      expect((screen.getByRole('button', { name: 'Delete history' }) as HTMLButtonElement).disabled).toBe(
        false,
      )
      expect((screen.getByRole('button', { name: 'Terminate' }) as HTMLButtonElement).disabled).toBe(
        true,
      )
    })
  })
})
