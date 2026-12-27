// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { i18n, useTranslation } from '../../i18n'
/** Project administration and independent filesystem / 项目管理与独立文件系统 */
import { useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useSearchParams } from 'react-router-dom'
import { FolderPlus, Pencil, Plus, Trash2 } from 'lucide-react'
import { createProject, deleteProject, listProjectCatalog, updateProject, type Project } from '@/api/projects'
import { Button } from '@spear/web-ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@spear/web-ui/card'
import { Dialog, DialogContent, DialogHeader } from '@/components/ui/dialog'
import { Input } from '@spear/web-ui/input'
import ProjectTree from './ProjectTree'
import { buildProjectTree } from './projectTreeModel'
import TasksPage from '@/features/tasks/TasksPage'
import ProjectStoragePanel from './ProjectStoragePanel'
import ProjectEmptyState from './ProjectEmptyState'
import { ListSummary } from '@/features/shared/ListSummary'

export default function ProjectsPage() {
  const { t: tr } = useTranslation('projects')
  const client = useQueryClient()
  const [params, setParams] = useSearchParams()
  const selectedId = params.get('project_id') ?? ''
  const query = useQuery({
    queryKey: ['projects', 'catalog'],
    queryFn: async () => {
      const catalog = await listProjectCatalog()
      return { ...buildProjectTree(catalog.projects, catalog.max_depth), maxDepth: catalog.max_depth }
    },
  })
  const selected = query.data?.nodes.get(selectedId)
  const [parent, setParent] = useState<Project | null>(null)
  const [editing, setEditing] = useState<Project | null>(null)
  const [open, setOpen] = useState(false)
  const [deleting, setDeleting] = useState<Project | null>(null)
  const [name, setName] = useState('')
  const [description, setDescription] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')

  function edit(project: Project | null, parentProject: Project | null = null) {
    setEditing(project)
    setParent(parentProject)
    setName(project?.name ?? '')
    setDescription(project?.description ?? '')
    setError('')
    setOpen(true)
  }

  async function save() {
    setBusy(true)
    setError('')
    try {
      const body = { name: name.trim(), description }
      const saved = editing
        ? await updateProject(editing.project_id, body)
        : await createProject({ ...body, parent_project_id: parent?.project_id ?? '' })
      await client.invalidateQueries({ queryKey: ['projects'] })
      setOpen(false)
      setParams({ project_id: saved.project_id })
    } catch (e) { setError((e as Error).message) }
    finally { setBusy(false) }
  }

  async function remove() {
    if (!deleting) return
    setBusy(true)
    setError('')
    try {
      await deleteProject(deleting.project_id)
      await client.invalidateQueries({ queryKey: ['projects'] })
      setDeleting(null)
      setParams(deleting.parent_project_id ? { project_id: deleting.parent_project_id } : {})
    } catch (e) { setError((e as Error).message) }
    finally { setBusy(false) }
  }

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div><h1 className="text-lg font-semibold">{tr('projects')}</h1>
          <p className="text-sm text-[hsl(var(--muted-foreground))]">{tr('organize_tasks_and_manage_project_files')}</p></div>
        <Button onClick={() => edit(null)}><Plus className="h-4 w-4" />{tr('create_project')}</Button>
      </div>
      <ListSummary total={query.data?.nodes.size} loading={query.isPending} error={query.isError}
        scope={tr('shared:summary.scopes.projects')} />
      {query.isError ? <Card><CardContent role="alert" className="flex flex-wrap items-center gap-3 pt-4 text-sm text-[hsl(var(--destructive))]">{query.error.message} <Button variant="secondary" size="sm" onClick={() => query.refetch()}>{tr('retry')}</Button></CardContent></Card> : null}
      {query.isLoading ? <Card><CardContent className="pt-4 text-sm text-[hsl(var(--muted-foreground))]">{tr('loading_projects')}</CardContent></Card> : null}
      {query.data && !query.isError ? <div className="grid items-start gap-4 lg:grid-cols-[260px_minmax(0,1fr)]">
        {/* Share card surfaces and spacing with other admin pages / 与其他管理页面复用卡片背景和间距 */}
        <aside className="min-w-0">
          <Card>
            <CardHeader>
              <CardTitle>{tr('project_directory')}</CardTitle>
              <p className="text-xs text-[hsl(var(--muted-foreground))]">{tr('maximum')} {query.data.maxDepth} {tr('levels_including_root')}</p>
            </CardHeader>
            <CardContent>
              {query.data.roots.length ? <ProjectTree nodes={query.data.roots} selectedId={selectedId}
                onSelect={id => setParams({ project_id: id })} /> : <p className="py-4 text-sm text-[hsl(var(--muted-foreground))]">{tr('no_projects_create_one_before_creating_tasks')}</p>}
            </CardContent>
          </Card>
        </aside>
        <section aria-label={tr('selected_project')} className="min-w-0 space-y-4">
          {selected ? <>
            <Card>
              <CardHeader>
                <CardTitle className="break-words leading-snug">{selected.path.join(' / ')}</CardTitle>
                <p className="break-all font-mono text-xs text-[hsl(var(--muted-foreground))]">{selectedId}</p>
              </CardHeader>
              <CardContent className="space-y-3">
                {selected.project.description ? <p className="break-words text-sm text-[hsl(var(--muted-foreground))]">{selected.project.description}</p> : null}
                <div className="flex flex-wrap gap-2">
                  <Button variant="secondary" size="sm" disabled={selected.depth >= query.data.maxDepth}
                    onClick={() => edit(null, selected.project)}><FolderPlus className="h-4 w-4" />{tr('create_subproject')}</Button>
                  <Button variant="secondary" size="sm" aria-label={i18n.t('projects:format_edit_v0', { v0: selected.project.name })}
                    onClick={() => edit(selected.project)}><Pencil className="h-4 w-4" />{tr('edit')}</Button>
                  <Button variant="destructive" size="sm" aria-label={tr('delete_action', { name: selected.project.name })}
                    onClick={() => { setError(''); setDeleting(selected.project) }}><Trash2 className="h-4 w-4" />{tr('delete')}</Button>
                </div>
                <p className="text-xs text-[hsl(var(--muted-foreground))]">{tr('tasks_belong_directly_to_this_project_subproject_tasks_are_shown_separately')}</p>
              </CardContent>
            </Card>
            {/* Reset search, pagination and dialogs when changing directories / 切换目录时重置搜索、分页和弹窗 */}
            <ProjectStoragePanel key={`files-${selectedId}`} projectId={selectedId} />
            <TasksPage key={selectedId} projectId={selectedId} />
          </> : <ProjectEmptyState
            state={selectedId ? 'missing' : query.data.roots.length ? 'select' : 'empty'}
            onCreate={() => edit(null)}
          />}
        </section>
      </div> : null}
      <Dialog open={open} onOpenChange={value => { if (!busy) setOpen(value) }}>
        <DialogContent className="max-w-lg"><DialogHeader
          className="static"
          title={editing ? tr('edit_project') : parent ? tr('create_subproject') : tr('create_project')}
          description={tr('set_the_project_name_and_an_optional_description')} />
          <div className="space-y-4">
            {!editing ? <p className="break-words text-sm text-[hsl(var(--muted-foreground))]">{tr('parent')} {parent?.name ?? tr('root')}</p> : null}
            <label className="block space-y-2 text-sm font-medium"><span>{tr('name')}</span><Input aria-label={tr('project_name')} maxLength={128} value={name} onChange={e => setName(e.target.value)} /></label>
            <label className="block space-y-2 text-sm font-medium"><span>{tr('description')}</span><Input aria-label={tr('project_description')} maxLength={4096} value={description} onChange={e => setDescription(e.target.value)} /></label>
            {error ? <p role="alert" className="break-words text-sm text-[hsl(var(--destructive))]">{error}</p> : null}
            <div className="flex justify-end border-t border-[hsl(var(--border))] pt-4">
              <Button disabled={busy || !name.trim()} onClick={save}>{busy ? tr('saving') : tr('save_project')}</Button>
            </div>
          </div>
        </DialogContent>
      </Dialog>
      <Dialog open={!!deleting} onOpenChange={value => { if (!value && !busy) setDeleting(null) }}>
        <DialogContent className="max-w-lg break-words"><DialogHeader className="static" title={i18n.t('projects:format_delete_v0', { v0: deleting?.name ?? tr('project_532') })} description={tr('only_empty_projects_can_be_deleted_tasks_including_deleting_tasks_subprojec')} />
          {error ? <p role="alert" className="mb-4 text-sm text-[hsl(var(--destructive))]">{error}</p> : null}
          <div className="flex justify-end gap-2">
            <Button variant="secondary" disabled={busy} onClick={() => setDeleting(null)}>{tr('cancel')}</Button>
            <Button variant="destructive" disabled={busy} onClick={remove}>{tr('confirm_delete')}</Button>
          </div>
        </DialogContent>
      </Dialog>
    </div>
  )
}
