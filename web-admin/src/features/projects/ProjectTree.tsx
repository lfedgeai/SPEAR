// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { useTranslation } from '../../i18n'
/** Folder navigation using native keyboard-accessible controls / 使用原生可键盘操作的目录控件 */
import { useState } from 'react'
import { ChevronDown, ChevronRight, Folder } from 'lucide-react'
import type { ProjectNode } from './projectTreeModel'
import { cn } from '@/lib/utils'
import { Button } from '@spear/web-ui/button'

type Props = { nodes: ProjectNode[]; selectedId: string; onSelect: (id: string) => void }

function Branch({ node, selectedId, onSelect }: Omit<Props, 'nodes'> & { node: ProjectNode }) {
  const { t: tr } = useTranslation('projects')
  const [expanded, setExpanded] = useState(true)
  const hasChildren = node.children.length > 0
  return <li>
    <div className="flex items-center gap-1">
      {hasChildren ? <Button variant="ghost" size="icon" aria-label={`${expanded ? tr('collapse') : tr('expand')} ${node.project.name}`}
        aria-expanded={expanded} onClick={() => setExpanded(!expanded)} className="h-6 w-6 shrink-0 text-[hsl(var(--muted-foreground))]">
        {expanded ? <ChevronDown size={16} /> : <ChevronRight size={16} />}
      </Button> : <span className="w-6 shrink-0" />}
      <button type="button" aria-current={selectedId === node.project.project_id ? 'page' : undefined}
        title={node.path.join(' / ')} onClick={() => onSelect(node.project.project_id)}
        // Match shell navigation tokens, including keyboard focus / 对齐侧栏导航色值及键盘焦点样式
        className={cn('flex min-w-0 flex-1 items-center gap-2 rounded-[calc(var(--radius)-4px)] px-2 py-2 text-left text-sm transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[hsl(var(--ring))] focus-visible:ring-offset-2 ring-offset-[hsl(var(--card))]',
          selectedId === node.project.project_id
            ? 'bg-[hsl(var(--secondary))] font-medium text-[hsl(var(--foreground))]'
            : 'text-[hsl(var(--muted-foreground))] hover:bg-[hsl(var(--accent))] hover:text-[hsl(var(--foreground))]')}>
        <Folder size={16} className="shrink-0" /><span className="truncate">{node.project.name}</span>
      </button>
    </div>
    {hasChildren && expanded ? <ul className="ml-4 mt-1 space-y-1 border-l border-[hsl(var(--border))] pl-1">
      {node.children.map(child => <Branch key={child.project.project_id} node={child} selectedId={selectedId} onSelect={onSelect} />)}
    </ul> : null}
  </li>
}

export default function ProjectTree({ nodes, selectedId, onSelect }: Props) {
  const { t: tr } = useTranslation('projects')
  return <nav aria-label={tr('project_directory')}>
    <ul className="space-y-1">{nodes.map(node => <Branch key={node.project.project_id} node={node} selectedId={selectedId} onSelect={onSelect} />)}</ul>
  </nav>
}
