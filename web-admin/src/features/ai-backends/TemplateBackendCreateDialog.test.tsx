/**
 * Covers the guided template creation dialog for common backend paths.
 * 覆盖常用 backend 模板的精简创建对话框。
 */

import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import TemplateBackendCreateDialog from '@/features/ai-backends/TemplateBackendCreateDialog'
import { getAiBackendTemplate } from '@/features/ai-backends/backendTemplates'
import { AI_BACKEND_PROVIDERS } from '@/features/ai-backends/backendProfiles'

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
    const model = screen.getByRole('combobox', { name: 'Model' }) as HTMLInputElement
    expect(model.value).toBe('gpt-6.2-sol')
    expect(Array.from(model.list!.options, option => option.value)).toEqual([
      'gpt-6.2-sol', 'gpt-6.3-astra', 'gpt-6.1-terra', 'gpt-6-luna',
      'gpt-6.2-astra', 'gpt-6-astra', 'gpt-6.1-sol', 'gpt-6-sol',
      'gpt-5.6-sol', 'gpt-5.6-terra', 'gpt-5.6-luna', 'gpt-5.5',
      'gpt-5.4', 'gpt-5.4-mini', 'gpt-5.2',
    ])
    fireEvent.change(model, {
      target: { value: 'team/Chat:blue' },
    })

    await waitFor(() => expect(screen.getByRole('option', { name: 'openai-prod' })).toBeTruthy())
    fireEvent.change(screen.getByDisplayValue('No credential'), {
      target: { value: 'openai-prod' },
    })

    fireEvent.click(screen.getByRole('button', { name: 'Create Backend' }))

    await waitFor(() =>
      expect(onSubmit).toHaveBeenCalledWith(
        expect.objectContaining({
          provider_name: AI_BACKEND_PROVIDERS.OPENAI,
          api_profile: 'chat_http',
          model: 'team/Chat:blue',
          remote: {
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

  it('preserves generic gateway identity without assuming tool support', async () => {
    const { onSubmit } = renderDialog('openai-compatible')

    fireEvent.change(screen.getByPlaceholderText('e.g. OpenAI Production'), {
      target: { value: 'Internal Gateway' },
    })
    fireEvent.change(screen.getByPlaceholderText('e.g. my-company-gateway'), {
      target: { value: 'internal-gateway' },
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
      provider_name: 'internal-gateway',
      model: 'gateway-chat',
      remote: {
        config: expect.objectContaining({
          base_url: 'https://gateway.example.com/v1',
          features: [],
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
    const model = screen.getByRole('combobox', { name: 'Model' }) as HTMLInputElement
    expect(model.value).toBe('neohorse-1.6-flash')
    const candidates = Array.from(model.list!.options, option => option.value)
    expect(candidates[0]).toBe(model.value)
    expect(candidates).toContain('deepseek-v4.1-flash-1214')
    expect(candidates).not.toContain('NeoHorse-Jev-4B')

    fireEvent.change(screen.getByPlaceholderText('e.g. OpenAI Production'), {
      target: { value: 'TokenRhythm Production' },
    })
    fireEvent.change(model, {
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
      provider_name: 'tokenrhythm',
      model: 'tokenrhythm-chat',
      remote: {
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

  it('applies implemented realtime ASR defaults without local-runtime fields', async () => {
    renderDialog('openai-realtime-asr')

    expect(screen.getByDisplayValue('gpt-transcribe')).toBeTruthy()
    expect(screen.getByDisplayValue('https://api.openai.com/v1')).toBeTruthy()
    expect(screen.queryByText(/^Target node/)).toBeNull()
    expect(screen.queryByPlaceholderText('e.g. https://host/path/model.gguf')).toBeNull()
  })

  it('requires an existing vLLM endpoint before submission', () => {
    renderDialog('vllm-local')
    expect(screen.getByPlaceholderText('e.g. https://api.openai.com/v1')).toBeTruthy()
    expect(screen.getByText(/Base URL is required/)).toBeTruthy()
    expect((screen.getByRole('button', { name: 'Create Backend' }) as HTMLButtonElement).disabled).toBe(true)
  })

  it.each([
    ['openai-file-asr', 'asr_openai_http', 'gpt-transcribe'],
    ['qwen-file-asr', 'asr_qwen_http', 'qwen-audio-3.0-asr-flash-filetrans'],
  ] as const)('submits %s as HTTP speech rather than chat or realtime', async (id, profile, model) => {
    // File ASR templates must serialize their implemented protocol and capability.
    // 文件 ASR 模板必须序列化已实现的协议与能力。
    const { onSubmit } = renderDialog(id)
    expect(screen.getByDisplayValue(model)).toBeTruthy()
    if (id === 'openai-file-asr') {
      const input = screen.getByRole('combobox', { name: 'Model' }) as HTMLInputElement
      expect(Array.from(input.list!.options, option => option.value)).toEqual(['gpt-transcribe'])
    }
    fireEvent.change(screen.getByPlaceholderText('e.g. OpenAI Production'), {
      target: { value: 'File Transcription' },
    })
    await waitFor(() => expect(
      (screen.getByRole('button', { name: 'Create Backend' }) as HTMLButtonElement).disabled,
    ).toBe(false))
    fireEvent.click(screen.getByRole('button', { name: 'Create Backend' }))
    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1))
    expect(onSubmit.mock.calls[0][0]).toMatchObject({
      api_profile: profile, model,
      remote: { config: { operations: ['speech_to_text'], transports: ['http'] } },
    })
  })

  it('requires the identity of a generic compatible gateway', () => {
    renderDialog('openai-compatible')
    expect(screen.getByPlaceholderText('e.g. my-company-gateway')).toBeTruthy()
    expect(screen.getByText(/Provider name is required/)).toBeTruthy()
  })
})
