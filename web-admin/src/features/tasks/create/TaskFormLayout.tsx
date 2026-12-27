// Labels and grouping for task creation / 创建任务的字段与分组布局。
import type { ReactNode } from 'react'
import { cn } from '@/lib/utils'

export function CreateTaskField(props: {
  label: string
  children: ReactNode
  className?: string
  hint?: string
}) {
  return (
    <div className={cn('space-y-1', props.className)}>
      <div className="text-sm font-medium">{props.label}</div>
      {props.children}
      {props.hint ? (
        <div className="text-xs text-[hsl(var(--muted-foreground))]">{props.hint}</div>
      ) : null}
    </div>
  )
}

export function CreateTaskSection(props: {
  title: string
  description?: string
  children: ReactNode
  className?: string
  actions?: ReactNode
}) {
  return (
    <div
      className={cn(
        'col-span-2 space-y-3 rounded-[var(--radius)] border border-[hsl(var(--border))] p-3',
        props.className,
      )}
    >
      <div className="flex items-start justify-between gap-3">
        <div>
          <div className="text-sm font-medium">{props.title}</div>
          {props.description ? (
            <div className="text-xs text-[hsl(var(--muted-foreground))]">{props.description}</div>
          ) : null}
        </div>
        {props.actions ? <div className="shrink-0">{props.actions}</div> : null}
      </div>
      {props.children}
    </div>
  )
}
