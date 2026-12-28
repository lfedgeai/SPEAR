/**
 * Covers AI backend editor dialog interactions for remote and local providers.
 * 覆盖 AI backend 编辑弹窗在远端与本地 provider 下的交互行为。
 */

import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import AiBackendEditorDialog from '@/features/ai-backends/AiBackendEditorDialog'
import type { AiBackendHosting, AiBackendSummary } from '@/api/ai-backends'
import {
  AI_BACKEND_API_PROFILES,
  AI_BACKEND_PROVIDERS,
} from '@/features/ai-backends/backendProfiles'

const mockListCredentials = vi.fn()
const mockListNodes = vi.fn()

vi.mock('@/api/credentials', () => ({
  listCredentials: () => mockListCredentials(),
}))

vi.mock('@/api/nodes', () => ({
  listNodes: () => mockListNodes(),
}))

function makeBackendSummary(overrides?: Partial<AiBackendSummary>): AiBackendSummary {
  return {
    backend_id: 'backend-1',
    display_name: 'OpenAI Backend',
    provider_name: AI_BACKEND_PROVIDERS.OPENAI,
    model: 'gpt-4o',
    hosting: 'remote',
    api_profile: AI_BACKEND_API_PROFILES.CHAT_HTTP,
    desired_state: 'enabled',
    management_mode: 'sms_remote',
    generation: 1,
    created_at_ms: 0,
    updated_at_ms: 0,
    labels: {},
    metadata: {},
    spec: {
      name: 'backend-1',
      api_profile: AI_BACKEND_API_PROFILES.CHAT_HTTP,
      provider_name: AI_BACKEND_PROVIDERS.OPENAI,
      model: 'gpt-4o',
      base_url: 'https://api.openai.com/v1',
      credential_ref: 'openai-prod',
      operations: ['chat_completions'],
      features: [],
      transports: ['http'],
      weight: 100,
      priority: 0,
      origin: 0,
      deployment_id: '',
    },
    remote: {
      config: {
        base_url: 'https://api.openai.com/v1',
        credential_ref: 'openai-prod',
        operations: ['chat_completions'],
        features: [],
        transports: ['http'],
      },
    },
    ...overrides,
  }
}

function renderDialog(options?: { initialHosting?: AiBackendHosting; backend?: AiBackendSummary }) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: 0 } },
  })
  const onSubmit = vi.fn().mockResolvedValue(undefined)
  const onOpenChange = vi.fn()

  const rendered = render(
    <QueryClientProvider client={client}>
      <AiBackendEditorDialog
        open
        initialHosting={options?.initialHosting}
        backend={options?.backend}
        onOpenChange={onOpenChange}
        onSubmit={onSubmit}
      />
    </QueryClientProvider>,
  )

  return { ...rendered, onSubmit, onOpenChange }
}

function getSelectForLabel(label: string): HTMLSelectElement {
  const title = screen.getByText(label)
  const wrapper = title.parentElement
  if (!wrapper) {
    throw new Error(`Missing wrapper for label ${label}`)
  }
  const select = wrapper.querySelector('select')
  if (!select) {
    throw new Error(`Missing select for label ${label}`)
  }
  return select as HTMLSelectElement
}

describe('AiBackendEditorDialog', () => {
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

  it('submits labels, metadata, and credential ref through the editor', async () => {
    const { onSubmit } = renderDialog()

    fireEvent.change(screen.getByPlaceholderText('e.g. OpenAI Production'), {
      target: { value: 'Remote OpenAI' },
    })
    fireEvent.change(screen.getByPlaceholderText('e.g. gpt-4.1'), {
      target: { value: 'gpt-4o' },
    })
    fireEvent.change(screen.getByPlaceholderText('e.g. https://api.openai.com/v1'), {
      target: { value: 'https://api.openai.com/v1' },
    })

    await waitFor(() => expect(screen.getByRole('option', { name: 'openai-prod' })).toBeTruthy())
    await waitFor(() => expect(screen.queryByText('Loading nodes…')).toBeNull())
    fireEvent.change(getSelectForLabel('Credential ref'), {
      target: { value: 'openai-prod' },
    })

    const textareas = document.body.querySelectorAll('textarea')
    fireEvent.change(textareas[0], {
      target: { value: 'env=prod\nteam=ml-platform' },
    })
    fireEvent.change(textareas[1], {
      target: { value: '{\n  "region": "us-east-1"\n}' },
    })

    fireEvent.click(screen.getByRole('button', { name: 'Save' }))

    await waitFor(() =>
      expect(onSubmit).toHaveBeenCalledWith(
        expect.objectContaining({
          provider_name: 'openai',
          model: 'gpt-4o',
          credential_ref: undefined,
          remote: {
            config: expect.objectContaining({
              credential_ref: 'openai-prod',
            }),
          },
          labels: {
            env: 'prod',
            team: 'ml-platform',
          },
          metadata: {
            region: 'us-east-1',
          },
        }),
        expect.objectContaining({
          scope: 'all_nodes',
          node_uuids: ['node-1'],
        }),
      ),
    )
  })

  it('blocks submission when metadata is not a JSON object', async () => {
    const { onSubmit } = renderDialog()

    fireEvent.change(screen.getByPlaceholderText('e.g. OpenAI Production'), {
      target: { value: 'Remote OpenAI' },
    })
    fireEvent.change(screen.getByPlaceholderText('e.g. gpt-4.1'), {
      target: { value: 'gpt-4o' },
    })
    fireEvent.change(screen.getByPlaceholderText('e.g. https://api.openai.com/v1'), {
      target: { value: 'https://api.openai.com/v1' },
    })

    const textareas = document.body.querySelectorAll('textarea')
    fireEvent.change(textareas[1], {
      target: { value: '[]' },
    })

    await waitFor(() => expect(screen.getByText('Metadata must be a JSON object')).toBeTruthy())

    fireEvent.click(screen.getByRole('button', { name: 'Save' }))
    await waitFor(() => expect(onSubmit).not.toHaveBeenCalled())
  })

  it('preserves custom identity and switches api profile when hosting changes to local', async () => {
    renderDialog()
    fireEvent.change(screen.getByLabelText('Provider'), {
      target: { value: 'my-company-runtime' },
    })

    const selects = screen.getAllByRole('combobox')
    fireEvent.change(selects[0], {
      target: { value: 'local' },
    })

    await waitFor(() => {
      const updatedSelects = screen.getAllByRole('combobox')
      expect((updatedSelects[1] as HTMLSelectElement).value).toBe('my-company-runtime')
      expect((updatedSelects[2] as HTMLSelectElement).value).toBe(AI_BACKEND_API_PROFILES.LLAMACPP)
    })

    expect((screen.getByLabelText('chat_completions') as HTMLInputElement).checked).toBe(true)
    expect((screen.getByDisplayValue('http') as HTMLInputElement).value).toBe('http')
    await waitFor(() => expect(screen.getByRole('option', { name: /spearlet-local/ })).toBeTruthy())
    expect(getSelectForLabel('Deployment scope').value).toBe('single_node')
  })

  it('prefills the default OpenAI base url for chat and realtime backends', async () => {
    renderDialog()

    expect(
      (screen.getByPlaceholderText('e.g. https://api.openai.com/v1') as HTMLInputElement).value,
    ).toBe('https://api.openai.com/v1')
    expect((screen.getByLabelText('supports_tools') as HTMLInputElement).checked).toBe(true)
    expect(screen.getByText(/OpenAI chat presets enable supports_tools by default/i)).toBeTruthy()

    fireEvent.change(getSelectForLabel('API profile'), {
      target: { value: AI_BACKEND_API_PROFILES.RT_ASR_OPENAI_WS },
    })

    await waitFor(() => {
      expect((screen.getByLabelText('speech_to_text') as HTMLInputElement).checked).toBe(true)
    })
    expect((screen.getByDisplayValue('websocket') as HTMLInputElement).value).toBe('websocket')
    expect(
      (screen.getByPlaceholderText('e.g. https://api.openai.com/v1') as HTMLInputElement).value,
    ).toBe('https://api.openai.com/v1')
    expect((screen.getByPlaceholderText('e.g. gpt-4.1') as HTMLInputElement).value).toBe(
      'gpt-transcribe',
    )
    expect(screen.queryByText(/supports_tools by default/i)).toBeNull()
    const model = screen.getByRole('combobox', { name: 'Model' }) as HTMLInputElement
    expect(Array.from(model.list!.options, option => option.value)).toEqual([
      'gpt-transcribe', 'gpt-live-transcribe', 'gpt-realtime-whisper',
    ])
  })

  it('switches to qwen chat defaults and submits structured remote fields', async () => {
    const { onSubmit } = renderDialog()

    fireEvent.change(screen.getByPlaceholderText('e.g. OpenAI Production'), {
      target: { value: 'Remote Qwen Realtime ASR' },
    })
    fireEvent.change(screen.getByLabelText('Provider'), {
      target: { value: 'qwen' },
    })

    await waitFor(() => {
      expect(getSelectForLabel('API profile').value).toBe(AI_BACKEND_API_PROFILES.CHAT_HTTP)
    })
    expect(
      (screen.getByPlaceholderText('e.g. https://api.openai.com/v1') as HTMLInputElement).value,
    ).toBe('https://cn-beijing.maas.qianwenaiapi.com/compatible-mode/v1')
    const model = screen.getByRole('combobox', { name: 'Model' }) as HTMLInputElement
    expect(model.value).toBe('qwen4-max')
    expect(Array.from(model.list!.options, option => option.value)).toEqual([
      'qwen4-max', 'qwen4-35b-a3b',
      'qwen3.8-max', 'qwen3.8-flash', 'qwen3.8-2.4t-a95b',
      'qwen3.7-max', 'qwen3.7-plus', 'qwen3.7-flash',
      'qwen3.6-plus', 'qwen3.6-flash', 'qwen3.6-27b',
    ])
    fireEvent.change(model, { target: { value: 'qwen3.8-flash' } })
    expect((screen.getByLabelText('chat_completions') as HTMLInputElement).checked).toBe(true)
    expect((screen.getByLabelText('supports_tools') as HTMLInputElement).checked).toBe(true)
    expect(screen.getByText(/Qwen chat presets enable supports_tools by default/i)).toBeTruthy()
    expect((screen.getByDisplayValue('http') as HTMLInputElement).value).toBe('http')

    await waitFor(() => expect(screen.getByRole('option', { name: 'openai-prod' })).toBeTruthy())
    fireEvent.change(getSelectForLabel('Credential ref'), {
      target: { value: 'openai-prod' },
    })
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1))
    const [payload, placement] = onSubmit.mock.calls[0]
    expect(payload).toMatchObject({
      provider_name: 'qwen',
      api_profile: AI_BACKEND_API_PROFILES.CHAT_HTTP,
      model: 'qwen3.8-flash',
      credential_ref: undefined,
      remote: {
        config: {
          base_url: 'https://cn-beijing.maas.qianwenaiapi.com/compatible-mode/v1',
          credential_ref: 'openai-prod',
          operations: ['chat_completions'],
          features: ['supports_tools'],
          transports: ['http'],
        },
      },
    })
    expect(payload.spec).toMatchObject({
      base_url: undefined,
      operations: [],
      features: [],
      transports: [],
      weight: 100,
      priority: 0,
    })
    expect(placement).toMatchObject({
      scope: 'all_nodes',
      node_uuids: ['node-1'],
    })
  })

  it('blocks unsupported operations and submits after correcting the selection', async () => {
    const { onSubmit } = renderDialog()

    fireEvent.change(screen.getByPlaceholderText('e.g. OpenAI Production'), {
      target: { value: 'OpenAI Chat + Embeddings' },
    })
    fireEvent.change(screen.getByPlaceholderText('e.g. gpt-4.1'), {
      target: { value: 'gpt-4o' },
    })
    await waitFor(() => expect(screen.queryByText('Loading nodes…')).toBeNull())

    fireEvent.click(screen.getByLabelText('embeddings'))
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))

    // Unknown capabilities must not be silently accepted or discarded.
    // 不得静默接受或丢弃未实现的能力。
    expect(
      screen.getByText('API profile chat_http requires operations: chat_completions'),
    ).toBeTruthy()
    expect(onSubmit).not.toHaveBeenCalled()
    fireEvent.click(screen.getByLabelText('embeddings'))
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1))
    expect(onSubmit).toHaveBeenCalledWith(
      expect.objectContaining({
        spec: expect.objectContaining({
          operations: [],
        }),
        remote: {
          config: expect.objectContaining({
            operations: ['chat_completions'],
          }),
        },
      }),
      expect.anything(),
    )
  })

  it('supports multi-select features via checkboxes', async () => {
    const { onSubmit } = renderDialog()

    fireEvent.change(screen.getByPlaceholderText('e.g. OpenAI Production'), {
      target: { value: 'OpenAI Tooling Backend' },
    })
    fireEvent.change(screen.getByPlaceholderText('e.g. gpt-4.1'), {
      target: { value: 'gpt-4o' },
    })
    await waitFor(() => expect(screen.queryByText('Loading nodes…')).toBeNull())

    fireEvent.click(screen.getByLabelText('stream'))
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1))
    const [payload, placement] = onSubmit.mock.calls[0]
    expect(payload.spec).toMatchObject({
      features: [],
    })
    expect(payload.remote).toMatchObject({})
    expect(payload.remote?.config.features).toEqual(
      expect.arrayContaining(['stream', 'supports_tools']),
    )
    expect(placement).toMatchObject({
      scope: 'all_nodes',
      node_uuids: ['node-1'],
    })
  })

  it('keeps canonical OpenAI remote inputs on the structured provider-name path', async () => {
    const { onSubmit } = renderDialog()

    fireEvent.change(screen.getByPlaceholderText('e.g. OpenAI Production'), {
      target: { value: 'Compatible Gateway' },
    })
    fireEvent.change(screen.getByPlaceholderText('e.g. gpt-4.1'), {
      target: { value: 'gateway-chat' },
    })
    fireEvent.change(screen.getByPlaceholderText('e.g. https://api.openai.com/v1'), {
      target: { value: 'https://gateway.example.com/v1' },
    })

    expect((screen.getByLabelText('supports_tools') as HTMLInputElement).checked).toBe(true)
    expect(screen.getByText(/OpenAI chat presets enable supports_tools by default/i)).toBeTruthy()

    await waitFor(() => expect(screen.queryByText('Loading nodes…')).toBeNull())
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1))
    const [payload, placement] = onSubmit.mock.calls[0]
    expect(payload).toMatchObject({
      provider_name: AI_BACKEND_PROVIDERS.OPENAI,
      remote: {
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

  it('shows a one-click repair notice for editing legacy chat backends missing supports_tools', async () => {
    const backend = makeBackendSummary()
    const { onSubmit } = renderDialog({ backend })

    expect(screen.getByText(/missing `supports_tools`/i)).toBeTruthy()
    expect((screen.getByLabelText('supports_tools') as HTMLInputElement).checked).toBe(false)

    fireEvent.click(screen.getByRole('button', { name: 'Add Recommended Feature' }))

    expect((screen.getByLabelText('supports_tools') as HTMLInputElement).checked).toBe(true)
    expect(screen.queryByText(/missing `supports_tools`/i)).toBeNull()

    fireEvent.click(screen.getByRole('button', { name: 'Save' }))

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1))
    expect(onSubmit).toHaveBeenCalledWith(
      expect.objectContaining({
        remote: {
          config: expect.objectContaining({
            features: ['supports_tools'],
          }),
        },
      }),
      undefined,
    )
  })

  it('submits single-node placement for local backends by default', async () => {
    const { onSubmit } = renderDialog({ initialHosting: 'local' })

    fireEvent.change(screen.getByPlaceholderText('e.g. OpenAI Production'), {
      target: { value: 'Local llama.cpp' },
    })

    await waitFor(() => expect(screen.getByRole('option', { name: /spearlet-local/ })).toBeTruthy())
    expect(screen.getByText('Hosting')).toBeTruthy()
    expect(screen.getByText('local')).toBeTruthy()

    fireEvent.change(screen.getByPlaceholderText('e.g. gpt-4.1'), {
      target: { value: 'llama3.1' },
    })
    fireEvent.change(screen.getByPlaceholderText('e.g. https://host/path/model.gguf'), {
      target: { value: 'https://models.example.com/llama3.1.gguf' },
    })
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1))
    expect(onSubmit).toHaveBeenCalledWith(
      expect.objectContaining({
        hosting: 'local',
        local: {
          runtime: 'llamacpp',
          config: expect.objectContaining({
            model_url: 'https://models.example.com/llama3.1.gguf',
          }),
        },
      }),
      expect.objectContaining({
        scope: 'single_node',
        node_uuids: ['node-1'],
      }),
    )
  })

  it('shows model url field for local llamacpp without back-writing it into metadata', async () => {
    const { onSubmit } = renderDialog({ initialHosting: 'local' })

    await waitFor(() => expect(screen.getByRole('option', { name: /spearlet-local/ })).toBeTruthy())
    fireEvent.change(screen.getByPlaceholderText('e.g. OpenAI Production'), {
      target: { value: 'Local llama.cpp' },
    })
    fireEvent.change(screen.getByPlaceholderText('e.g. gpt-4.1'), {
      target: { value: 'llama3.1' },
    })
    fireEvent.change(screen.getByPlaceholderText('e.g. https://host/path/model.gguf'), {
      target: { value: 'https://models.example.com/llama3.1.gguf' },
    })
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1))
    expect(onSubmit).toHaveBeenCalledWith(
      expect.objectContaining({
        local: {
          runtime: 'llamacpp',
          config: expect.objectContaining({
            model_url: 'https://models.example.com/llama3.1.gguf',
          }),
        },
        metadata: {},
      }),
      expect.anything(),
    )
  })

  it('accepts model path for local llamacpp without requiring model url', async () => {
    const { onSubmit } = renderDialog({ initialHosting: 'local' })

    await waitFor(() => expect(screen.getByRole('option', { name: /spearlet-local/ })).toBeTruthy())
    fireEvent.change(screen.getByPlaceholderText('e.g. OpenAI Production'), {
      target: { value: 'Local llama.cpp Path' },
    })
    fireEvent.change(screen.getByPlaceholderText('e.g. gpt-4.1'), {
      target: { value: 'llama3.1' },
    })
    fireEvent.change(screen.getByPlaceholderText('e.g. /models/llama/model.gguf'), {
      target: { value: '/models/llama/llama3.1.gguf' },
    })
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1))
    expect(onSubmit).toHaveBeenCalledWith(
      expect.objectContaining({
        local: {
          runtime: 'llamacpp',
          config: expect.objectContaining({
            model_path: '/models/llama/llama3.1.gguf',
          }),
        },
      }),
      expect.anything(),
    )
  })

  it('does not let metadata textarea override typed local llamacpp fields', async () => {
    const { onSubmit } = renderDialog({ initialHosting: 'local' })

    await waitFor(() => expect(screen.getByRole('option', { name: /spearlet-local/ })).toBeTruthy())
    fireEvent.change(screen.getByPlaceholderText('e.g. OpenAI Production'), {
      target: { value: 'Local llama.cpp' },
    })
    fireEvent.change(screen.getByPlaceholderText('e.g. gpt-4.1'), {
      target: { value: 'llama3.1' },
    })
    fireEvent.change(screen.getByPlaceholderText('e.g. https://host/path/model.gguf'), {
      target: { value: 'https://models.example.com/typed.gguf' },
    })

    const textareas = document.body.querySelectorAll('textarea')
    fireEvent.change(textareas[1], {
      target: {
        value:
          '{\n  "model_url": "https://models.example.com/legacy.gguf",\n  "region": "lab-a"\n}',
      },
    })
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1))
    expect(onSubmit).toHaveBeenCalledWith(
      expect.objectContaining({
        local: {
          runtime: 'llamacpp',
          config: expect.objectContaining({
            model_url: 'https://models.example.com/typed.gguf',
          }),
        },
        metadata: {
          region: 'lab-a',
        },
      }),
      expect.anything(),
    )
  })
})
