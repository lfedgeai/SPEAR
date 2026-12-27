// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { locale, i18n, useTranslation } from '../../i18n'
/** Project-local directory browser; unmount only aborts unfinished work.
 * 项目独立目录浏览器，卸载时只取消未完成操作。 */
import { useEffect, useRef, useState } from 'react'
import { useInfiniteQuery, useQuery, useQueryClient } from '@tanstack/react-query'
import { Download, Folder, FolderPlus, RefreshCw, Upload } from 'lucide-react'
import { fsAbort, fsClose, fsList, fsMkdir, fsMove, fsRemove, fsSettings, type FsEntry, type FsWriteMode } from '@/api/project-fs'
import { downloadFile, PendingCloseError, uploadFile } from '@/api/project-fs-transfer'
import { Button } from '@spear/web-ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@spear/web-ui/card'
import ProjectFsDialog, { type FsAction } from './ProjectFsDialog'

function message(error: unknown) {
  return error && typeof error === 'object' && 'message' in error ? String(error.message) : i18n.t('projects:message_filesystem_request_failed')
}

export default function ProjectFsBrowser({ projectId }: { projectId: string }) {
  const { t: tr } = useTranslation('projects')
  const client = useQueryClient()
  const [path, setPath] = useState('/')
  const [action, setAction] = useState<FsAction | null>(null)
  const [busy, setBusy] = useState(false)
  const [progress, setProgress] = useState('')
  const [closing, setClosing] = useState(false)
  const [error, setError] = useState('')
  const [pending, setPending] = useState<PendingCloseError | null>(null)
  const transfer = useRef<AbortController | null>(null)
  const pendingRef = useRef<PendingCloseError | null>(null)
  const mounted = useRef(true)
  const settings = useQuery({ queryKey: ['project-fs', projectId, 'settings'], queryFn: () => fsSettings(projectId) })
  const listing = useInfiniteQuery({
    queryKey: ['project-fs', projectId, 'list', path], initialPageParam: '',
    queryFn: ({ pageParam }) => fsList(projectId, path, pageParam),
    getNextPageParam: page => page.next_name || undefined,
  })
  useEffect(() => {
    mounted.current = true
    return () => {
      mounted.current = false
      transfer.current?.abort()
      const unresolved = pendingRef.current
      if (unresolved) void fsAbort(unresolved.project, unresolved.handle).catch(() => undefined)
    }
  }, [])
  const entries = [...new Map(listing.data?.pages.flatMap(page => page.entries).map(entry => [entry.id, entry]) ?? []).values()]
  const disabled = busy || !!pending
  const refresh = () => client.invalidateQueries({ queryKey: ['project-fs', projectId] })
  function report(bytes: number, isClosing: boolean) {
    if (!mounted.current) return
    setClosing(isClosing)
    setProgress(isClosing ? i18n.t('projects:message_closing_and_confirming_publication') : i18n.t('projects:format_transferred_v0_bytes', { v0: bytes.toLocaleString(locale()) }))
  }
  function choose(next: FsAction) { setError(''); setAction(next) }

  async function mutate(destination: string, file?: File, mode?: FsWriteMode) {
    if (!action || disabled || (mode && !settings.data)) return
    setBusy(true); setError(''); setClosing(false)
    const controller = new AbortController()
    transfer.current = controller
    try {
      if (mode && file && settings.data) {
        await uploadFile(projectId, destination, file, mode, settings.data,
          { signal: controller.signal, progress: report }, 'entry' in action ? action.entry : undefined)
      } else if (action.kind === 'mkdir') await fsMkdir(projectId, destination)
      else if (action.kind === 'move') await fsMove(projectId, action.entry.path, destination)
      else if (action.kind === 'remove') await fsRemove(projectId, action.entry.path)
      if (mounted.current) setAction(null)
      await refresh()
    } catch (e) {
      if (e instanceof PendingCloseError) {
        if (!mounted.current) {
          await fsAbort(e.project, e.handle).catch(() => undefined)
        } else {
          pendingRef.current = e; setPending(e); setAction(null); setError(e.message)
        }
      } else if (mounted.current) setError(controller.signal.aborted ? i18n.t('projects:message_transfer_cancelled_no_close_was_requested') : message(e))
    } finally {
      transfer.current = null
      if (mounted.current) { setBusy(false); setProgress(''); setClosing(false) }
    }
  }

  async function resolvePending(abort: boolean) {
    if (!pending || busy) return
    setBusy(true); setError('')
    try {
      if (abort) await fsAbort(pending.project, pending.handle)
      else await fsClose(pending.project, pending.handle)
      pendingRef.current = null; setPending(null)
      if (abort) setError(i18n.t('projects:message_handle_released_any_already_published_close_remains_saved_refresh_before_anothe'))
      await refresh()
    } catch (e) { setError(message(e)) }
    finally { setBusy(false) }
  }

  async function download(entry: FsEntry) {
    if (disabled) return
    setBusy(true); setError('')
    const controller = new AbortController()
    transfer.current = controller
    try {
      const blob = await downloadFile(projectId, entry, { signal: controller.signal, progress: report })
      controller.signal.throwIfAborted()
      const url = URL.createObjectURL(blob)
      const anchor = document.createElement('a')
      anchor.href = url; anchor.download = entry.path.split('/').pop()!
      document.body.append(anchor); anchor.click(); anchor.remove()
      // Give the browser time to consume the URL before releasing the Blob.
      // 待浏览器取得下载 URL 后再释放 Blob。
      setTimeout(() => URL.revokeObjectURL(url), 1000)
    } catch (e) { if (mounted.current) setError(controller.signal.aborted ? i18n.t('projects:message_download_cancelled') : message(e)) }
    finally { transfer.current = null; if (mounted.current) { setBusy(false); setProgress('') } }
  }

  async function setWritable(value: boolean) {
    setBusy(true); setError('')
    try { await fsSettings(projectId, value); await refresh() }
    catch (e) { setError(message(e)) }
    finally { setBusy(false) }
  }
  const segments = path === '/' ? [] : path.slice(1).split('/')
  return <Card>
    <CardHeader>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <CardTitle>{tr('project_filesystem')}</CardTitle>
        <Button variant="ghost" size="sm" disabled={disabled} onClick={() => refresh()}><RefreshCw className="h-4 w-4" />{tr('refresh_files')}</Button>
      </div>
      <p className="text-xs text-[hsl(var(--muted-foreground))]">{tr('independent_storage_rooted_at_objects_are_not_imported_mcp_and_wasm_share_t')}</p>
    </CardHeader>
    <CardContent className="space-y-4">
      {settings.data ? <div className="flex flex-wrap items-center justify-between gap-3 text-xs text-[hsl(var(--muted-foreground))]">
        <span>{tr('write_buffer')} {settings.data.max_write_buffer_bytes.toLocaleString(locale())} {tr('bytes_per_file_including_append_base')}</span>
        <label className="flex items-center gap-2"><input type="checkbox" aria-label={tr('allow_agent_writes')} checked={settings.data.agent_writable}
          disabled={disabled || settings.isError} onChange={e => setWritable(e.target.checked)} />{tr('allow_agent_writes')}</label>
      </div> : null}
      <nav aria-label={tr('filesystem_path')} className="flex flex-wrap items-center gap-1">
        <Button variant="ghost" size="sm" disabled={disabled} onClick={() => setPath('/')}>/</Button>
        {segments.map((name, i) => <Button key={i} variant="ghost" size="sm" disabled={disabled}
          onClick={() => setPath(`/${segments.slice(0, i + 1).join('/')}`)}>{name}/</Button>)}
      </nav>
      <div className="flex flex-wrap gap-2">
        <Button variant="secondary" size="sm" disabled={disabled || !settings.data || settings.isError}
          onClick={() => choose({ kind: 'mkdir', directory: path })}><FolderPlus className="h-4 w-4" />{tr('new_folder')}</Button>
        <Button variant="secondary" size="sm" disabled={disabled || !settings.data || settings.isError}
          onClick={() => choose({ kind: 'create', directory: path })}><Upload className="h-4 w-4" />{tr('upload_file')}</Button>
      </div>
      {progress ? <div role="status" className="flex items-center gap-3 text-sm">{progress}
        {!closing && !action ? <Button variant="secondary" size="sm" onClick={() => transfer.current?.abort()}>{tr('cancel_transfer')}</Button> : null}</div> : null}
      {error && !action ? <p role="alert" className="break-words text-sm text-[hsl(var(--destructive))]">{error}</p> : null}
      {pending ? <div className="space-y-2 text-sm">
        <p className="break-all">{tr('unconfirmed_handle')} {pending.handle}{tr('releasing_does_not_undo_an_already_committed_close')}</p>
        <div className="flex gap-2"><Button disabled={busy} onClick={() => resolvePending(false)}>{tr('retry_close')}</Button>
          <Button variant="secondary" disabled={busy} onClick={() => resolvePending(true)}>{tr('release_handle')}</Button></div>
      </div> : null}
      {settings.isError || listing.isError ? <p role="alert" className="text-sm text-[hsl(var(--destructive))]">{message(settings.error || listing.error)}</p> : null}
      {listing.isPending ? <p className="text-sm">{tr('loading_files')}</p> : null}
      {!listing.isError && listing.data && !entries.length ? <p className="text-sm text-[hsl(var(--muted-foreground))]">{tr('this_directory_is_empty')}</p> : null}
      {!listing.isError ? <ul className="divide-y divide-[hsl(var(--border))]">{entries.map(entry => <li key={entry.id} className="flex flex-wrap items-center justify-between gap-3 py-3">
        <div className="min-w-0">
          {entry.kind === 1 ? <Button variant="ghost" size="sm" disabled={disabled} onClick={() => setPath(entry.path)}><Folder className="h-4 w-4" />{entry.path.split('/').pop()}</Button>
            : <div className="break-all font-mono text-sm">{entry.path.split('/').pop()}</div>}
          <p className="text-xs text-[hsl(var(--muted-foreground))]">{entry.kind === 1 ? tr('directory') : i18n.t('projects:format_v0_bytes', { v0: entry.size.toLocaleString(locale()) })} {tr('revision')} {entry.revision}</p>
        </div>
        <div className="flex flex-wrap gap-1">
          {entry.kind === 2 ? <>
            <Button variant="ghost" size="sm" disabled={disabled} aria-label={i18n.t('projects:format_download_v0', { v0: entry.path })} onClick={() => download(entry)}><Download className="h-4 w-4" /></Button>
            <Button variant="ghost" size="sm" disabled={disabled || !settings.data} onClick={() => choose({ kind: 'replace', entry })}>{tr('replace')}</Button>
            <Button variant="ghost" size="sm" disabled={disabled || !settings.data} onClick={() => choose({ kind: 'append', entry })}>{tr('append')}</Button>
          </> : null}
          <Button variant="ghost" size="sm" disabled={disabled} aria-label={i18n.t('projects:format_move_v0', { v0: entry.path })} onClick={() => choose({ kind: 'move', entry })}>{tr('move')}</Button>
          <Button variant="ghost" size="sm" disabled={disabled} aria-label={tr('delete_action', { name: entry.path })} onClick={() => choose({ kind: 'remove', entry })}>{tr('delete')}</Button>
        </div>
      </li>)}</ul> : null}
      {listing.hasNextPage ? <Button variant="secondary" size="sm" disabled={disabled || listing.isFetchingNextPage} onClick={() => listing.fetchNextPage()}>{tr('load_more_files')}</Button> : null}
    </CardContent>
    {action ? <ProjectFsDialog action={action} busy={busy} error={error} progress={progress}
      onCancelTransfer={busy && !closing && ['create', 'replace', 'append'].includes(action.kind) ? () => transfer.current?.abort() : undefined}
      onCancel={() => setAction(null)} onSubmit={mutate} /> : null}
  </Card>
}
