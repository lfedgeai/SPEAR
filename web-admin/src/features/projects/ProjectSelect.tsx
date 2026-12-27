// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { useTranslation } from '../../i18n'
/** Explicit, paginated project selection; never chooses a default / 显式分页选择项目，不自动设默认值 */
import { useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { Link } from 'react-router-dom'
import { listProjects } from '@/api/projects'
import { Button } from '@spear/web-ui/button'

export default function ProjectSelect(props: { value: string; onChange: (id: string) => void; allowAll?: boolean }) {
  const { t: tr } = useTranslation('projects')
  const [offset, setOffset] = useState(0)
  const query = useQuery({ queryKey: ['projects', offset], queryFn: () => listProjects(offset) })
  const projects = query.data?.projects ?? []
  const selected = projects.find(p => p.project_id === props.value)
  return (
    <div className="space-y-2">
      <select aria-label={props.allowAll ? tr('filter_by_project') : tr('project')} value={props.value}
        onChange={e => props.onChange(e.target.value)}
        // Use the same input and focus tokens as task form controls / 与任务表单控件共用输入框和焦点色值
        className="h-9 w-full min-w-0 rounded-md border border-[hsl(var(--input))] bg-[hsl(var(--background))] px-3 text-sm text-[hsl(var(--foreground))] shadow-sm transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[hsl(var(--ring))] focus-visible:ring-offset-2 ring-offset-[hsl(var(--background))]">
        <option value="">{props.allowAll ? tr('all_projects') : tr('select_a_project')}</option>
        {props.value && !selected ? <option value={props.value}>{props.value}</option> : null}
        {projects.map(p => <option key={p.project_id} value={p.project_id}>{p.name}</option>)}
      </select>
      {query.isError ? <div role="alert" className="flex flex-wrap items-center gap-2 text-sm text-[hsl(var(--destructive))]">{tr('failed_to_load_projects')} <Button variant="secondary" size="sm" onClick={() => query.refetch()}>{tr('retry')}</Button></div> : null}
      {query.isLoading ? <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('loading_projects')}</div> : null}
      {query.data?.total_count === 0 ? <Link className="text-sm underline underline-offset-4" to="/projects">{tr('create_a_project_first')}</Link> : null}
      {offset > 0 || (query.data?.total_count ?? 0) > 100 ? <div className="flex flex-wrap gap-2">
        <Button variant="secondary" size="sm" disabled={offset === 0} onClick={() => setOffset(offset - 100)}>{tr('previous_projects')}</Button>
        <Button variant="secondary" size="sm" disabled={query.isFetching || offset + 100 >= (query.data?.total_count ?? 0)}
          onClick={() => setOffset(offset + 100)}>{tr('more_projects')}</Button>
      </div> : null}
    </div>
  )
}
