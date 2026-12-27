// Search and edit task-scoped MCP access / 搜索并编辑任务的 MCP 权限。
import { useMemo, useState } from 'react'
import { i18n, useTranslation } from '@/i18n'
import { Input } from '@spear/web-ui/input'
import type { TaskMcpSelection } from './useTaskMcpSelection'

export function TaskMcpFields({ selection, enabled, onChange }: { selection: TaskMcpSelection; enabled: boolean; onChange: (on: boolean) => void }) {
  const { t: tr } = useTranslation('tasks')
  const { mcpServersQuery, mcpServers, mcpAllowed, mcpDefaultEnabled, setMcpAllowed, setMcpDefaultEnabled } = selection
  const [mcpFilter, setMcpFilter] = useState('')
  const filteredMcpServers = useMemo(() => {
    const needle = mcpFilter.trim().toLowerCase()
    if (!needle) return mcpServers
    return mcpServers.filter((s) => {
      const id = (s.server_id || '').toLowerCase()
      const name = (s.display_name || '').toLowerCase()
      return id.includes(needle) || name.includes(needle)
    })
  }, [mcpServers, mcpFilter])
  return (
    <div className="col-span-2 overflow-hidden rounded-[var(--radius)] border border-[hsl(var(--border))]">
      <div className="flex items-center justify-between bg-[hsl(var(--muted))] px-3 py-2">
        <div>
          <div className="text-sm font-medium">{tr('mcp_tools')}</div>
          <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('keep_capability_selection_in_the_main_flow_and_scope_access_per_task')} </div>
        </div>
        <input
          type="checkbox"
          checked={enabled}
          onChange={e => onChange(e.target.checked)}
          aria-label={tr('enable_mcp_tools')}
        />
      </div>

      {enabled ? (
        <div className="space-y-3 p-3">
          {mcpServersQuery.data?.message ? <p role="status" className="text-xs">{mcpServersQuery.data.message}</p> : null}
          {!mcpServersQuery.data?.success ? (
            <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('failed_to_load_mcp_registry')} </div>
          ) : mcpServers.length === 0 ? (
            <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('no_mcp_servers_found_create_servers_in_mcp_page_first')} </div>
          ) : (
            <>
              <div>
                <div className="mb-1 text-xs font-medium text-[hsl(var(--muted-foreground))]">{tr('search_servers')} </div>
                <Input
                  value={mcpFilter}
                  onChange={(e) => setMcpFilter(e.target.value)}
                  placeholder={tr('filter_by_server_id_or_display_name')}
                />
              </div>

              <div className="max-h-[220px] overflow-auto rounded-[var(--radius)] border border-[hsl(var(--border))]">
                <div className="min-w-[720px]">
                  <div className="grid grid-cols-12 border-b border-[hsl(var(--border))] bg-[hsl(var(--secondary))] px-3 py-2 text-xs font-medium text-[hsl(var(--muted-foreground))]">
                    <div className="col-span-7">{tr('server')}</div>
                    <div className="col-span-3">{tr('allow')}</div>
                    <div className="col-span-2">{tr('enabled_by_default')}</div>
                  </div>
                  {filteredMcpServers.map((s) => {
                    const isAllowed = mcpAllowed.has(s.server_id)
                    const isDefaultEnabled = mcpDefaultEnabled.has(s.server_id)
                    return (
                      <div
                        key={s.server_id}
                        className="grid grid-cols-12 items-center gap-2 border-b border-[hsl(var(--border))] px-3 py-2 text-sm last:border-b-0"
                      >
                        <div className="col-span-7 min-w-0">
                          <div className="truncate font-mono text-xs">{s.server_id}</div>
                          <div className="mt-0.5 truncate text-xs text-[hsl(var(--muted-foreground))]">
                            {s.display_name || '-'}{s.kind === 'builtin' ? tr('built_in') : ''}
                          </div>
                        </div>

                        <div className="col-span-3">
                          <input
                            type="checkbox"
                            checked={isAllowed}
                            onChange={(e) => {
                              const next = new Set(mcpAllowed)
                              const nextDefaultEnabled = new Set(mcpDefaultEnabled)
                              if (e.target.checked) {
                                next.add(s.server_id)
                              } else {
                                next.delete(s.server_id)
                                nextDefaultEnabled.delete(s.server_id)
                              }
                              setMcpAllowed(next)
                              setMcpDefaultEnabled(nextDefaultEnabled)
                            }}
                            aria-label={i18n.t('tasks:format_allow_v0', { v0: s.server_id })}
                          />
                        </div>

                        <div className="col-span-2 flex justify-end">
                          <input
                            type="checkbox"
                            checked={isDefaultEnabled}
                            onChange={(e) => {
                              const nextAllowed = new Set(mcpAllowed)
                              const nextDefaultEnabled = new Set(mcpDefaultEnabled)
                              if (e.target.checked) {
                                nextDefaultEnabled.add(s.server_id)
                                nextAllowed.add(s.server_id)
                              } else {
                                nextDefaultEnabled.delete(s.server_id)
                              }
                              setMcpAllowed(nextAllowed)
                              setMcpDefaultEnabled(nextDefaultEnabled)
                            }}
                            aria-label={i18n.t('tasks:format_enabled_by_default_v0', { v0: s.server_id })}
                          />
                        </div>
                      </div>
                    )
                  })}
                  {filteredMcpServers.length === 0 ? (
                    <div className="px-3 py-4 text-xs text-[hsl(var(--muted-foreground))]">{tr('no_matches')} </div>
                  ) : null}
                </div>
              </div>


            </>
          )}
        </div>
      ) : null}
    </div>
  )
}
