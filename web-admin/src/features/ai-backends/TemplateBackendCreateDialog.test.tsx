/**
 * Covers the guided template creation dialog for common backend paths.
 * 覆盖常用 backend 模板的精简创建对话框。
 */

import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import TemplateBackendCreateDialog from '@/features/ai-backends/TemplateBackendCreateDialog'
import { getAiBackendTemplate } from '@/features/ai-backends/backendTemplates'
import { AI_BACKEND_PROVIDER_FAMILIES } from '@/features/ai-backends/backendFamilyRegistry'

const mockListCredentials = vi.fn()
const mockListNodes = vi.fn()

vi.mock('@/api/credentials', () => ({
  listCredentials: () => mockListCredentials(),
}))

vi.mock('@/api/nodes', () => ({
  listNodes: () => mockListNodes(),
}))

function renderDialog(templateId: Parameters<typeof getAiBackendTemplate>[0]) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: 0 } },
  })
  const onSubmit = vi.fn().mockResolvedValue(undefined)
  const onOpenChange = vi.fn()
  const template = getAiBackendTemplate(templateId)

  if (!template || template.input_mode !== 'guided') {
    throw new Error(`Missing guided template: ${templateId}`)
  }

  const rendered = render(
    <QueryClientProvider client={client}>
      <TemplateBackendCreateDialog
        open
        template={template}
        onOpenChange={onOpenChange}
        onSubmit={onSubmit}
      />
    </QueryClientProvider>,
  )

  return { ...rendered, onSubmit, onOpenChange }
}

describe('TemplateBackendCreateDialog', () => {
  beforeEach(() => {
    mockListCredentials.mockReset()
    mockListNodes.mockReset()
    mockListCredentials.mockResolvedValue({
      success: true,
      credentials: [
        {
          name: 'openai-prod',
          provider_kind: 'openai',
          disabled: false,
          referenced_by_count: 0,
          created_at_ms: 0,
          updated_at_ms: 0,
          labels: {},
          metadata: {},
        },
      ],
    })
    mockListNodes.mockResolvedValue({
      nodes: [
        {
          uuid: 'node-1',
          name: 'spearlet-local',
          ip_address: '127.0.0.1',
          port: 50052,
          status: 'ready',
          last_heartbeat: 0,
          registered_at: 0,
          metadata: {},
        },
      ],
      total_count: 1,
    })
  })

  afterEach(() => {
    vi.clearAllMocks()
    cleanup()
  })

  it('submits a minimal official OpenAI payload from the guided template', async () => {
    const { onSubmit } = renderDialog('openai-api')

    fireEvent.change(screen.getByPlaceholderText('e.g. OpenAI Production'), {
      target: { value: 'OpenAI Guided' },
    })
    fireEvent.change(screen.getByPlaceholderText('e.g. gpt-4.1'), {
      target: { value: 'gpt-4o-mini' },
    })

    await waitFor(() => expect(screen.getByRole('option', { name: 'openai-prod' })).toBeTruthy())
    fireEvent.change(screen.getByDisplayValue('No credential'), {
      target: { value: 'openai-prod' },
    })

    fireEvent.click(screen.getByRole('button', { name: 'Create Backend' }))

    await waitFor(() =>
      expect(onSubmit).toHaveBeenCalledWith(
        expect.objectContaining({
          provider: AI_BACKEND_PROVIDER_FAMILIES.OPENAI,
          model: 'gpt-4o-mini',
          remote: {
            provider_family: AI_BACKEND_PROVIDER_FAMILIES.OPENAI,
            config: expect.objectContaining({
              base_url: 'https://api.openai.com/v1',
              credential_ref: 'openai-prod',
              features: ['supports_tools'],
            }),
          },
        }),
        expect.objectContaining({
          scope: 'all_nodes',
          node_uuids: ['node-1'],
        }),
      ),
    )
  })

  it('inherits OpenAI chat tool-calling defaults for Other OpenAI Compatible', async () => {
    const { onSubmit } = renderDialog('openai-compatible')

    fireEvent.change(screen.getByPlaceholderText('e.g. OpenAI Production'), {
      target: { value: 'Internal Gateway' },
    })
    fireEvent.change(screen.getByPlaceholderText('e.g. gpt-4.1'), {
      target: { value: 'gateway-chat' },
    })
    fireEvent.change(screen.getByPlaceholderText('e.g. https://api.openai.com/v1'), {
      target: { value: 'https://gateway.example.com/v1' },
    })

    const submitButton = screen.getByRole('button', { name: 'Create Backend' }) as HTMLButtonElement
    await waitFor(() => expect(submitButton.disabled).toBe(false))
    fireEvent.click(submitButton)

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1))
    const [payload, placement] = onSubmit.mock.calls[0]
    expect(payload).toMatchObject({
      provider: AI_BACKEND_PROVIDER_FAMILIES.OPENAI,
      model: 'gateway-chat',
      remote: {
        provider_family: AI_BACKEND_PROVIDER_FAMILIES.OPENAI,
        config: expect.objectContaining({
          base_url: 'https://gateway.example.com/v1',
          features: ['supports_tools'],
        }),
      },
    })
    expect(placement).toMatchObject({
      scope: 'all_nodes',
      node_uuids: ['node-1'],
    })
  })

  it('prefills TokenRhythm with the hosted OpenAI-compatible endpoint and bearer credential flow', async () => {
    const { onSubmit } = renderDialog('tokenrhythm-api')

    expect(screen.getByDisplayValue('https://tokenrhythm.studio/v1')).toBeTruthy()

    fireEvent.change(screen.getByPlaceholderText('e.g. OpenAI Production'), {
      target: { value: 'TokenRhythm Production' },
    })
    fireEvent.change(screen.getByPlaceholderText('e.g. gpt-4.1'), {
      target: { value: 'tokenrhythm-chat' },
    })

    await waitFor(() => expect(screen.getByRole('option', { name: 'openai-prod' })).toBeTruthy())
    fireEvent.change(screen.getByDisplayValue('No credential'), {
      target: { value: 'openai-prod' },
    })

    fireEvent.click(screen.getByRole('button', { name: 'Create Backend' }))

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1))
    const [payload, placement] = onSubmit.mock.calls[0]
    expect(payload).toMatchObject({
      provider: AI_BACKEND_PROVIDER_FAMILIES.OPENAI,
      model: 'tokenrhythm-chat',
      remote: {
        provider_family: AI_BACKEND_PROVIDER_FAMILIES.OPENAI,
        config: expect.objectContaining({
          base_url: 'https://tokenrhythm.studio/v1',
          credential_ref: 'openai-prod',
          features: ['supports_tools'],
        }),
      },
    })
    expect(placement).toMatchObject({
      scope: 'all_nodes',
      node_uuids: ['node-1'],
    })
  })

  it('requires a target node for guided local templates', async () => {
    mockListNodes.mockResolvedValue({
      nodes: [
        {
          uuid: 'node-1',
          name: 'spearlet-a',
          ip_address: '127.0.0.1',
          port: 50052,
          status: 'ready',
          last_heartbeat: 0,
          registered_at: 0,
          metadata: {},
        },
        {
          uuid: 'node-2',
          name: 'spearlet-b',
          ip_address: '127.0.0.2',
          port: 50053,
          status: 'ready',
          last_heartbeat: 0,
          registered_at: 0,
          metadata: {},
        },
      ],
      total_count: 2,
    })

    renderDialog('llama-cpp-local')

    fireEvent.change(screen.getByPlaceholderText('e.g. OpenAI Production'), {
      target: { value: 'Local llama.cpp' },
    })
    fireEvent.change(screen.getByPlaceholderText('e.g. gpt-4.1'), {
      target: { value: 'llama3.1' },
    })
    fireEvent.change(screen.getByPlaceholderText('e.g. https://host/path/model.gguf'), {
      target: { value: 'https://models.example.com/llama3.1.gguf' },
    })

    await waitFor(() => expect(screen.getByText('Target node is required')).toBeTruthy())
  })

  it('shows template-specific fields based on the guided schema', async () => {
    renderDialog('openai-api')

    expect(screen.getByText(/Credential ref/)).toBeTruthy()
    expect(screen.queryByText('Target node')).toBeNull()
    expect(screen.queryByText('Model URL')).toBeNull()

    cleanup()

    renderDialog('llama-cpp-local')

    expect(screen.getByRole('combobox')).toBeTruthy()
    expect(screen.getByPlaceholderText('e.g. https://host/path/model.gguf')).toBeTruthy()
    expect(screen.queryByDisplayValue('No credential')).toBeNull()
  })

  it('applies ASR-specific defaults without showing realtime-only fields', async () => {
    renderDialog('openai-asr')

    expect(screen.getByDisplayValue('gpt-4o-mini-transcribe')).toBeTruthy()
    expect(screen.getByDisplayValue('https://api.openai.com/v1')).toBeTruthy()
    expect(screen.queryByText(/^Target node/)).toBeNull()
    expect(screen.queryByPlaceholderText('e.g. https://host/path/model.gguf')).toBeNull()
  })
})
