// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { i18n, useTranslation } from '../../i18n'
/** Inspect and revoke persisted legacy grants only / 仅查看与撤销持久化旧授权。 */
import { useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { Link } from 'react-router-dom'
import { Trash2 } from 'lucide-react'
import { listProjectFiles, removeProjectFile, type ProjectFile } from '@/api/projects'
import { Button } from '@spear/web-ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@spear/web-ui/card'
import { Dialog, DialogContent, DialogHeader } from '@/components/ui/dialog'

export default function ProjectFilesPanel({ projectId }: { projectId: string }) {
  const { t: tr } = useTranslation('projects')
  const client = useQueryClient()
  const query = useQuery({ queryKey: ['project-files', projectId], queryFn: () => listProjectFiles(projectId) })
  const [removing, setRemoving] = useState<ProjectFile | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')

  async function remove() {
    if (!removing) return
    setBusy(true); setError('')
    try {
      await removeProjectFile(projectId, removing.binding_id)
      await client.invalidateQueries({ queryKey: ['project-files', projectId] })
      await client.invalidateQueries({ queryKey: ['objects'] })
      await client.invalidateQueries({ queryKey: ['object', removing.object_key] })
      await client.invalidateQueries({ queryKey: ['objectConsumers', removing.object_key] })
      setRemoving(null)
    } catch (e) { setError((e as Error).message) }
    finally { setBusy(false) }
  }

  return <Card>
    <CardHeader>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <CardTitle>{tr('legacy_object_grants')}</CardTitle>
      </div>
      <p className="text-xs text-[hsl(var(--muted-foreground))]">{tr('legacy_grants_no_longer_allow_agent_reads_revoke_them_to_enable_the_indepen')}</p>
    </CardHeader>
    <CardContent>
      {query.isLoading ? <p className="text-sm text-[hsl(var(--muted-foreground))]">{tr('loading_file_access')}</p> : null}
      {query.isError ? <div role="alert" className="flex items-center gap-3 text-sm text-[hsl(var(--destructive))]">
        {query.error.message}<Button variant="secondary" size="sm" onClick={() => query.refetch()}>{tr('retry_files')}</Button>
      </div> : query.data?.files.length === 0 ? <p className="text-sm text-[hsl(var(--muted-foreground))]">{tr('no_legacy_grants_remain')}</p> : null}
      {!query.isError ? <ul className="divide-y divide-[hsl(var(--border))]">
        {query.data?.files.map(file => <li key={file.binding_id} className="flex items-center justify-between gap-3 py-3 first:pt-0 last:pb-0">
          <div className="min-w-0"><div className="break-all font-mono text-sm">{file.path}</div>
            <Link className="break-all text-xs text-[hsl(var(--muted-foreground))] hover:underline" to={`/objects/${encodeURIComponent(file.object_key)}`}>{file.object_key}</Link>
          </div>
          <Button variant="ghost" size="sm" aria-label={i18n.t('projects:format_remove_access_to_v0', { v0: file.path })}
            onClick={() => { setError(''); setRemoving(file) }}><Trash2 className="h-4 w-4" /></Button>
        </li>)}
      </ul> : null}
    </CardContent>
    <Dialog open={!!removing} onOpenChange={open => { if (!open && !busy) setRemoving(null) }}>
      <DialogContent className="max-w-lg"><DialogHeader className="static" title={tr('remove_file_access')}
        description={tr('this_releases_the_legacy_grant_s_deletion_protection_other_consumers_remain')} />
        <p className="mb-4 break-all font-mono text-sm">{removing?.path}</p>
        {error ? <p role="alert" className="mb-4 text-sm text-[hsl(var(--destructive))]">{error}</p> : null}
        <div className="flex justify-end gap-2">
          <Button variant="secondary" disabled={busy} onClick={() => setRemoving(null)}>{tr('cancel')}</Button>
          <Button variant="destructive" disabled={busy} onClick={remove}>{tr('remove_access')}</Button>
        </div>
      </DialogContent>
    </Dialog>
  </Card>
}
