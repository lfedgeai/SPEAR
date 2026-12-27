// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { locale, i18n, useTranslation } from '../../i18n'
import { useMemo, useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { Plus, RefreshCw, Search } from 'lucide-react'
import { toast } from 'sonner'

import { deleteCredential, listCredentials, type CredentialInfo } from '@/api/credentials'
import { Badge } from '@/components/ui/badge'
import { Button } from '@spear/web-ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@spear/web-ui/card'
import { Input } from '@spear/web-ui/input'
import CredentialEditorDialog from '@/features/ai-credentials/CredentialEditorDialog'
import { ListPagination } from '@/features/shared/ListPagination'
import { ListSummary } from '@/features/shared/ListSummary'

function formatTimestamp(ts: number) {
  if (!ts) return '-'
  return new Date(ts).toLocaleString(locale())
}

export default function CredentialsPage() {
  const { t: tr } = useTranslation('ai-credentials')
  const [queryText, setQueryText] = useState('')
  const [status, setStatus] = useState<'all' | 'enabled' | 'disabled'>('all')
  const [pageSize, setPageSize] = useState(20)
  const [page, setPage] = useState(1)
  const [createOpen, setCreateOpen] = useState(false)
  const [editingCredential, setEditingCredential] = useState<CredentialInfo | null>(null)

  const query = useQuery({
    queryKey: ['credentials', queryText, status, pageSize, page],
    queryFn: () =>
      listCredentials({
        q: queryText,
        status,
        limit: pageSize,
        offset: (page - 1) * pageSize,
      }),
    refetchInterval: 15_000,
  })

  const credentials = useMemo(
    () => query.data?.credentials ?? [],
    [query.data?.credentials],
  )
  // These counts precede server-side filtering; a missing category is not zero.
  // 这些计数在服务端筛选前计算；缺失分类不能视为零。
  const enabled = query.data?.enabled_count
  const disabled = query.data?.disabled_count
  const overallTotal = enabled !== undefined && disabled !== undefined ? enabled + disabled : undefined
  const totalCount = query.data?.total_count ?? 0

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <div className="text-lg font-semibold">{tr('credentials')}</div>
          <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('manage_reusable_secret_references_shared_by_ai_backends_and_mcp_servers')} </div>
        </div>
        <div className="flex items-center gap-2">
          <Button variant="secondary" onClick={() => setCreateOpen(true)}>
            <Plus className="h-4 w-4" />{tr('create')} </Button>
          <Button
            variant="secondary"
            onClick={async () => {
              try {
                await query.refetch()
                toast.success(i18n.t('ai-credentials:message_credentials_refreshed'))
              } catch (e) {
                toast.error((e as Error).message)
              }
            }}
          >
            <RefreshCw className="h-4 w-4" />{tr('refresh')} </Button>
        </div>
      </div>

      <ListSummary total={overallTotal} loading={query.isPending}
        error={query.isError || query.data?.success === false}
        scope={tr('shared:summary.scopes.credentials')}
        metrics={[
          { id: 'enabled', label: tr('enabled'), value: enabled, tone: 'success' },
          { id: 'disabled', label: tr('disabled'), value: disabled, tone: 'neutral' },
        ]} />

      <Card>
        <CardHeader>
          <CardTitle>{tr('credential_registry')}</CardTitle>
        </CardHeader>
        <CardContent className="space-y-4">
          <div className="flex flex-col gap-2 md:flex-row">
            <div className="relative w-full max-w-xl">
              <Search className="absolute left-2 top-2.5 h-4 w-4 text-[hsl(var(--muted-foreground))]" />
              <Input
                placeholder={tr('search_by_name_kind_or_description')}
                value={queryText}
                onChange={(e) => {
                  setQueryText(e.target.value)
                  setPage(1)
                }}
                className="pl-8"
              />
            </div>
            <select
              className="h-9 rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--background))] px-3 text-sm"
              value={status}
              onChange={(e) => {
                setStatus(e.target.value as typeof status)
                setPage(1)
              }}
              aria-label={tr('credential_status')}
            >
              <option value="all">{tr('all_statuses')}</option>
              <option value="enabled">{tr('enabled')}</option>
              <option value="disabled">{tr('disabled')}</option>
            </select>
          </div>

          {query.isError ? (
            <div className="text-sm text-[hsl(var(--destructive))]">
              {(query.error as Error).message}
            </div>
          ) : null}

          {credentials.length === 0 ? (
            <div className="rounded-[var(--radius)] border border-dashed border-[hsl(var(--border))] bg-[hsl(var(--background))] px-4 py-8 text-center">
              <div className="text-sm font-medium">{tr('no_credentials_found')}</div>
              <div className="mt-1 text-sm text-[hsl(var(--muted-foreground))]">{tr('create_a_credential_to_reuse_bearer_tokens_and_api_keys_across_shared_contr')} </div>
            </div>
          ) : (
            <div className="overflow-auto rounded-[var(--radius)] border border-[hsl(var(--border))]">
              <table className="w-full text-sm">
                <thead className="bg-[hsl(var(--secondary))]">
                  <tr className="text-left">
                    <th className="px-3 py-2">{tr('name')}</th>
                    <th className="px-3 py-2">{tr('kind')}</th>
                    <th className="px-3 py-2">{tr('version')}</th>
                    <th className="px-3 py-2">{tr('referenced_by')}</th>
                    <th className="px-3 py-2">{tr('updated')}</th>
                    <th className="px-3 py-2">{tr('description')}</th>
                    <th className="px-3 py-2">{tr('status')}</th>
                    <th className="px-3 py-2">{tr('actions')}</th>
                  </tr>
                </thead>
                <tbody>
                  {credentials.map((credential) => (
                    <tr key={credential.name} className="border-t border-[hsl(var(--border))]">
                      <td className="px-3 py-2 font-medium">{credential.name}</td>
                      <td className="px-3 py-2">{credential.provider_kind}</td>
                      <td className="px-3 py-2">{credential.version}</td>
                      <td className="px-3 py-2 text-[hsl(var(--muted-foreground))]">
                        {credential.referenced_by_count || 0}
                      </td>
                      <td className="px-3 py-2 text-[hsl(var(--muted-foreground))]">
                        {formatTimestamp(credential.updated_at_ms)}
                      </td>
                      <td className="px-3 py-2 text-[hsl(var(--muted-foreground))]">
                        {credential.description || '-'}
                      </td>
                      <td className="px-3 py-2">
                        <Badge variant={credential.disabled ? 'secondary' : 'success'}>
                          {credential.disabled ? tr('disabled_10') : tr('enabled_9')}
                        </Badge>
                      </td>
                      <td className="px-3 py-2">
                        <div className="flex items-center gap-2">
                          <Button
                            size="sm"
                            variant="secondary"
                            onClick={() => setEditingCredential(credential)}
                          >{tr('edit')} </Button>
                          <Button
                            variant="destructive"
                            size="sm"
                            onClick={async () => {
                              try {
                                const ok = window.confirm(
                                  i18n.t('ai-credentials:format_delete_credential_v0_this_will_fail_if_it_is_still_referenced_by_a_backend', { v0: credential.name }),
                                )
                                if (!ok) return
                                const resp = await deleteCredential(credential.name)
                                if (!resp.success) throw new Error(resp.message || i18n.t('ai-credentials:message_delete_failed'))
                                toast.success(i18n.t('ai-credentials:message_credential_deleted'))
                                await query.refetch()
                              } catch (e) {
                                toast.error((e as Error).message)
                              }
                            }}
                          >{tr('delete')} </Button>
                        </div>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
          <ListPagination
            page={page}
            pageSize={pageSize}
            currentCount={credentials.length}
            totalCount={totalCount}
            loading={query.isLoading}
            itemLabel="credentials"
            onPageChange={setPage}
            onPageSizeChange={(nextPageSize) => {
              setPageSize(nextPageSize)
              setPage(1)
            }}
          />
        </CardContent>
      </Card>

      <CredentialEditorDialog
        open={createOpen}
        mode="create"
        onOpenChange={setCreateOpen}
        onSaved={async () => {
          await query.refetch()
        }}
      />

      <CredentialEditorDialog
        open={!!editingCredential}
        mode="edit"
        credential={editingCredential}
        onOpenChange={(open) => {
          if (!open) setEditingCredential(null)
        }}
        onSaved={async () => {
          await query.refetch()
          setEditingCredential(null)
        }}
      />
    </div>
  )
}
