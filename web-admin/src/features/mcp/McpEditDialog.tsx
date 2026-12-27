// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { i18n, useTranslation } from '../../i18n'
/**
 * Keeps MCP server editing transport-aware while leaving stdio and HTTP payload assembly
 * in one well-defined place.
 * 让 MCP server 编辑流程具备 transport 感知能力，同时把 stdio 与 HTTP 的 payload 组装收敛到单一位置。
 */

import { useEffect, useState } from 'react'
import { toast } from 'sonner'

import {
  previewMcpServer,
  upsertMcpServer,
  type McpServer,
  type McpTransport,
  type PreviewMcpServerResponse,
  type UpsertMcpServerPayload,
} from '@/api/mcp'
import { Button } from '@spear/web-ui/button'
import { Dialog, DialogContent, DialogHeader } from '@/components/ui/dialog'
import { Input } from '@spear/web-ui/input'
import CredentialRefPicker from '@/features/credentials/CredentialRefPicker'
import {
  MCP_TRANSPORT_OPTIONS,
  formatMcpTransportLabel,
} from '@/features/mcp/mcpTransport'

type FormState = {
  server_id: string
  display_name: string
  transport: Extract<McpTransport, 'stdio' | 'streamable_http'>
  command: string
  args: string
  cwd: string
  env: string
  url: string
  headers: string
  auth_ref: string
}

type PreviewState = {
  status: 'idle' | 'loading' | 'success' | 'error'
  response: PreviewMcpServerResponse | null
}

function parseEnvLines(s: string) {
  const out: Record<string, string> = {}
  for (const line of s.split('\n')) {
    const t = line.trim()
    if (!t) continue
    const idx = t.indexOf('=')
    if (idx <= 0) continue
    out[t.slice(0, idx).trim()] = t.slice(idx + 1).trim()
  }
  return out
}

function parseCommaList(s: string) {
  return s
    .split(',')
    .map((x) => x.trim())
    .filter(Boolean)
}

function errMsg(e: unknown) {
  if (e && typeof e === 'object' && 'message' in e) {
    const msg = (e as { message?: unknown }).message
    if (typeof msg === 'string' && msg) return msg
  }
  return i18n.t('mcp:message_request_failed')
}

function formatKeyValueLines(values?: Record<string, string> | null) {
  return Object.entries(values ?? {})
    .map(([k, v]) => `${k}=${v}`)
    .join('\n')
}

function parseKeyValueLines(s: string) {
  const out: Record<string, string> = {}
  for (const line of s.split('\n')) {
    const t = line.trim()
    if (!t) continue
    const idx = t.indexOf('=')
    if (idx <= 0) continue
    out[t.slice(0, idx).trim()] = t.slice(idx + 1).trim()
  }
  return out
}

function emptyForm(): FormState {
  return {
    server_id: '',
    display_name: '',
    transport: 'streamable_http',
    command: '',
    args: '',
    cwd: '',
    env: '',
    url: '',
    headers: '',
    auth_ref: '',
  }
}

function buildPayload(form: FormState): UpsertMcpServerPayload {
  return form.transport === 'stdio'
    ? {
        server_id: form.server_id.trim(),
        display_name: form.display_name.trim() || undefined,
        transport: 'stdio',
        stdio: {
          command: form.command.trim(),
          args: parseCommaList(form.args),
          cwd: form.cwd.trim() || undefined,
          env: parseEnvLines(form.env),
        },
      }
    : {
        server_id: form.server_id.trim(),
        display_name: form.display_name.trim() || undefined,
        transport: 'streamable_http',
        http: {
          url: form.url.trim(),
          headers: parseKeyValueLines(form.headers),
          auth_ref: form.auth_ref.trim() || undefined,
        },
      }
}

export default function McpEditDialog(props: {
  open: boolean
  onOpenChange: (v: boolean) => void
  initial?: McpServer | null
  onSaved?: () => void
}) {
  const { t: tr } = useTranslation('mcp')
  const [submitting, setSubmitting] = useState(false)
  const [form, setForm] = useState<FormState>(() => emptyForm())
  const [preview, setPreview] = useState<PreviewState>({ status: 'idle', response: null })

  useEffect(() => {
    if (!props.open) return
    if (!props.initial) {
      setForm(emptyForm())
      setPreview({ status: 'idle', response: null })
      return
    }
    const s = props.initial
    setForm({
      server_id: s.server_id,
      display_name: s.display_name ?? '',
      transport: s.transport === 'streamable_http' ? 'streamable_http' : 'stdio',
      command: s.stdio?.command ?? '',
      args: (s.stdio?.args ?? []).join(','),
      cwd: s.stdio?.cwd ?? '',
      env: formatKeyValueLines(s.stdio?.env),
      url: s.http?.url ?? '',
      headers: formatKeyValueLines(s.http?.headers),
      auth_ref: s.http?.auth_ref ?? '',
    })
    setPreview({ status: 'idle', response: null })
  }, [props.open, props.initial])

  async function onSubmit() {
    if (!form.server_id.trim()) {
      toast.error(i18n.t('mcp:message_server_id_is_required'))
      return
    }
    if (form.transport === 'stdio' && !form.command.trim()) {
      toast.error(i18n.t('mcp:message_command_is_required'))
      return
    }
    if (form.transport === 'streamable_http' && !form.url.trim()) {
      toast.error(i18n.t('mcp:message_http_url_is_required'))
      return
    }

    setSubmitting(true)
    try {
      const resp = await upsertMcpServer(buildPayload(form))
      if (!resp.success) {
        toast.error(resp.message || i18n.t('mcp:message_upsert_failed'))
        return
      }
      toast.success(i18n.t('mcp:message_saved'))
      props.onOpenChange(false)
      props.onSaved?.()
    } catch (e: unknown) {
      toast.error(errMsg(e) || i18n.t('mcp:message_upsert_failed'))
    } finally {
      setSubmitting(false)
    }
  }

  async function onPreview() {
    if (form.transport === 'stdio' && !form.command.trim()) {
      toast.error(i18n.t('mcp:message_command_is_required'))
      return
    }
    if (form.transport === 'streamable_http' && !form.url.trim()) {
      toast.error(i18n.t('mcp:message_http_url_is_required'))
      return
    }

    setPreview({ status: 'loading', response: null })
    try {
      const response = await previewMcpServer({
        ...buildPayload({
          ...form,
          server_id: form.server_id.trim() || '__preview__',
        }),
        server_id: form.server_id.trim() || undefined,
      })
      setPreview({
        status: response.success ? 'success' : 'error',
        response,
      })
      if (!response.success) {
        toast.error(response.message || i18n.t('mcp:message_preview_failed'))
        return
      }
      toast.success(i18n.t('mcp:format_connected_v0_tools', { v0: response.tool_count ?? 0 }))
    } catch (e: unknown) {
      const message = errMsg(e)
      setPreview({
        status: 'error',
        response: {
          success: false,
          tool_count: 0,
          tools: [],
          message,
        },
      })
      toast.error(message)
    }
  }

  return (
    <Dialog open={props.open} onOpenChange={props.onOpenChange}>
      <DialogContent>
        <DialogHeader
          title={form.server_id ? tr('edit_mcp_server') : tr('add_mcp_server')}
          description={tr('choose_a_transport_first_then_fill_only_the_fields_needed_for_that_mcp_serv')}
        />

        <div className="min-h-0 flex-1 overflow-y-auto pr-1">
          <div className="grid grid-cols-2 gap-3">
            <div className="col-span-2">
              <div className="mb-1 text-sm font-medium">{tr('server_id')}</div>
              <Input
                placeholder="server_id"
                value={form.server_id}
                onChange={(e) => setForm((p) => ({ ...p, server_id: e.target.value }))}
              />
            </div>
            <div className="col-span-2">
              <div className="mb-1 text-sm font-medium">{tr('display_name')}</div>
              <Input
                placeholder="display_name"
                value={form.display_name}
                onChange={(e) => setForm((p) => ({ ...p, display_name: e.target.value }))}
              />
            </div>
            <div className="col-span-2">
              <div className="mb-1 text-sm font-medium">{tr('transport')}</div>
              <select
                className="w-full rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--background))] px-3 py-2 text-sm"
                value={form.transport}
                onChange={(e) =>
                  setForm((p) => ({
                    ...p,
                    transport: e.target.value as FormState['transport'],
                  }))
                }
                data-testid="mcp-transport-select"
              >
                {MCP_TRANSPORT_OPTIONS.map((option) => (
                  <option key={option.value} value={option.value}>
                    {tr(`transport_options.${option.value}.label`)}
                  </option>
                ))}
              </select>
              <div className="mt-1 text-xs text-[hsl(var(--muted-foreground))]">
                {MCP_TRANSPORT_OPTIONS.find((option) => option.value === form.transport)?.description ||
                  formatMcpTransportLabel(form.transport)}
              </div>
            </div>

            {form.transport === 'stdio' ? (
              <>
                <div className="col-span-2">
                  <div className="mb-1 text-sm font-medium">{tr('command')}</div>
                  <Input
                    placeholder="stdio.command"
                    value={form.command}
                    onChange={(e) => setForm((p) => ({ ...p, command: e.target.value }))}
                    data-testid="mcp-stdio-command"
                  />
                </div>
                <div className="col-span-2">
                  <div className="mb-1 text-sm font-medium">{tr('args')}</div>
                  <Input
                    placeholder={tr('stdio_args_comma_separated')}
                    value={form.args}
                    onChange={(e) => setForm((p) => ({ ...p, args: e.target.value }))}
                  />
                </div>
                <div className="col-span-2">
                  <div className="mb-1 text-sm font-medium">{tr('working_directory')}</div>
                  <Input
                    placeholder="stdio.cwd"
                    value={form.cwd}
                    onChange={(e) => setForm((p) => ({ ...p, cwd: e.target.value }))}
                  />
                </div>
                <div className="col-span-2">
                  <div className="mb-1 text-sm font-medium">{tr('environment')}</div>
                  <textarea
                    className="min-h-24 w-full rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--background))] px-3 py-2 text-sm"
                    placeholder={tr('stdio_env_one_key_value_per_line')}
                    value={form.env}
                    onChange={(e) => setForm((p) => ({ ...p, env: e.target.value }))}
                  />
                </div>
              </>
            ) : (
              <>
                <div className="col-span-2">
                  <div className="mb-1 text-sm font-medium">{tr('http_endpoint')}</div>
                  <Input
                    placeholder="https://example.com/mcp"
                    value={form.url}
                    onChange={(e) => setForm((p) => ({ ...p, url: e.target.value }))}
                    data-testid="mcp-http-url"
                  />
                </div>
                <div className="col-span-2">
                  <div className="mb-1 text-sm font-medium">{tr('headers')}</div>
                  <textarea
                    className="min-h-24 w-full rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--background))] px-3 py-2 text-sm"
                    placeholder={tr('http_headers_one_key_value_per_line')}
                    value={form.headers}
                    onChange={(e) => setForm((p) => ({ ...p, headers: e.target.value }))}
                  />
                </div>
                <div className="col-span-2">
                  <div className="mb-1 text-sm font-medium">{tr('credential_ref')}</div>
                  <CredentialRefPicker
                    value={form.auth_ref}
                    onChange={(value) => setForm((p) => ({ ...p, auth_ref: value }))}
                    emptyLabel={i18n.t('mcp:message_no_bearer_credential')}
                    helperText={i18n.t('mcp:message_shared_credentials_may_also_be_reused_for_mcp_bearer_auth')}
                    testId="mcp-auth-ref-select"
                  />
                  <div className="mt-1 text-xs text-[hsl(var(--muted-foreground))]">{tr('select_a_shared_credential_ref_instead_of_typing_a_secret_directly')} </div>
                </div>
              </>
            )}

            <div className="col-span-2 rounded-[var(--radius)] border border-[hsl(var(--border))] bg-[hsl(var(--muted))/0.2] p-3">
              <div className="flex items-start justify-between gap-3">
                <div>
                  <div className="text-sm font-medium">{tr('connection_test')}</div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('preview_connectivity_and_the_current_tools_list_result_before_saving')} </div>
                </div>
                <Button
                  variant="secondary"
                  onClick={onPreview}
                  disabled={submitting || preview.status === 'loading'}
                  data-testid="mcp-preview-button"
                >
                  {preview.status === 'loading' ? tr('testing') : tr('test_connection')}
                </Button>
              </div>

              {preview.response ? (
                <div
                  className="mt-3 rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--border))] bg-[hsl(var(--background))] p-3"
                  data-testid="mcp-preview-result"
                >
                  <div className="flex items-center justify-between gap-3">
                    <div className="text-sm font-medium">
                      {preview.response.success ? tr('connected') : tr('connection_failed')}
                    </div>
                    <div className="text-xs text-[hsl(var(--muted-foreground))]">
                      {preview.response.tool_count ?? 0} {tr('tools')} </div>
                  </div>
                  {preview.response.message ? (
                    <div className="mt-2 text-sm text-[hsl(var(--muted-foreground))]">
                      {preview.response.message}
                    </div>
                  ) : null}
                  {preview.response.tools?.length ? (
                    <div
                      className="mt-3 max-h-40 overflow-y-auto rounded-[calc(var(--radius)-6px)] border border-[hsl(var(--border))] p-2"
                      data-testid="mcp-preview-tools"
                    >
                      {preview.response.tools.map((tool) => (
                        <div key={tool.name} className="border-b border-[hsl(var(--border))] py-2 last:border-b-0">
                          <div className="font-mono text-xs">{tool.name}</div>
                          {tool.description ? (
                            <div className="mt-1 text-xs text-[hsl(var(--muted-foreground))]">
                              {tool.description}
                            </div>
                          ) : null}
                        </div>
                      ))}
                    </div>
                  ) : null}
                </div>
              ) : null}
            </div>
          </div>
        </div>

        <div className="mt-4 flex shrink-0 justify-end gap-2 border-t border-[hsl(var(--border))] pt-3">
          <Button variant="secondary" onClick={() => props.onOpenChange(false)}>{tr('cancel')} </Button>
          <Button onClick={onSubmit} disabled={submitting}>{tr('save')} </Button>
        </div>
      </DialogContent>
    </Dialog>
  )
}
