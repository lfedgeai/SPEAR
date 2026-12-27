// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { locale, i18n, useTranslation } from '../../i18n'
import type { ReactNode } from 'react'
import { Link } from 'react-router-dom'

import type { ExecutionSummary } from '@/api/types'
import { ExecutionStatusBadge } from '@/features/shared/status-badges'
import { cn } from '@/lib/utils'

type ExecutionTableColumn =
  | 'execution'
  | 'task'
  | 'status'
  | 'function'
  | 'instance'
  | 'node'
  | 'started'
  | 'completed'
  | 'duration'

type ExecutionTableProps = {
  rows: ExecutionSummary[]
  columns: ExecutionTableColumn[]
  onRowClick?: (row: ExecutionSummary) => void
  renderRowActions?: (row: ExecutionSummary) => ReactNode
  selection?: {
    selected: Set<string>
    eligible: Set<string>
    disabled: boolean
    onToggle: (id: string) => void
    onToggleAll: () => void
  }
}

function formatMs(ts?: number) {
  if (!ts) return '-'
  return new Date(ts).toLocaleString(locale())
}

function durationMs(startedAtMs?: number, completedAtMs?: number) {
  if (!startedAtMs || !completedAtMs || completedAtMs < startedAtMs) return '-'
  return i18n.t('executions:format_v0_ms', { v0: completedAtMs - startedAtMs })
}

function headerLabel(column: ExecutionTableColumn) {
  switch (column) {
    case 'execution':
      return i18n.t('executions:message_execution')
    case 'task':
      return i18n.t('executions:message_task')
    case 'status':
      return i18n.t('executions:message_status')
    case 'function':
      return i18n.t('executions:message_function')
    case 'instance':
      return i18n.t('executions:message_instance')
    case 'node':
      return i18n.t('executions:message_node')
    case 'started':
      return i18n.t('executions:message_started')
    case 'completed':
      return i18n.t('executions:message_completed')
    case 'duration':
      return i18n.t('executions:message_duration')
  }
}

function cellContent(row: ExecutionSummary, column: ExecutionTableColumn) {
  switch (column) {
    case 'execution':
      return (
        <Link
          to={`/executions/${encodeURIComponent(row.execution_id)}`}
          className="hover:underline"
          onClick={(event) => event.stopPropagation()}
        >
          {row.execution_id}
        </Link>
      )
    case 'task':
      return row.task_id ? (
        <Link
          to={`/tasks/${encodeURIComponent(row.task_id)}`}
          className="hover:underline"
          onClick={(event) => event.stopPropagation()}
        >
          {row.task_id}
        </Link>
      ) : (
        '-'
      )
    case 'status':
      return <ExecutionStatusBadge status={row.status} />
    case 'function':
      return row.function_name || '-'
    case 'instance':
      return row.instance_id ? (
        <Link
          to={`/instances/${encodeURIComponent(row.instance_id)}`}
          className="hover:underline"
          onClick={(event) => event.stopPropagation()}
        >
          {row.instance_id}
        </Link>
      ) : (
        '-'
      )
    case 'node':
      return row.node_uuid || '-'
    case 'started':
      return formatMs(row.started_at_ms)
    case 'completed':
      return formatMs(row.completed_at_ms)
    case 'duration':
      return durationMs(row.started_at_ms, row.completed_at_ms)
  }
}

function cellClassName(column: ExecutionTableColumn) {
  switch (column) {
    case 'execution':
    case 'task':
    case 'instance':
    case 'node':
      return 'px-3 py-2 font-mono text-xs'
    case 'status':
      return 'px-3 py-2'
    default:
      return 'px-3 py-2 text-xs text-[hsl(var(--muted-foreground))]'
  }
}

export function ExecutionTable(props: ExecutionTableProps) {
  const { t: tr } = useTranslation('executions')
  const selection = props.selection
  const selectedCount = selection?.selected.size ?? 0
  const eligibleCount = selection?.eligible.size ?? 0
  return (
    <div className="overflow-auto rounded-[var(--radius)] border border-[hsl(var(--border))]">
      <table className="w-full text-sm">
        <thead className="bg-[hsl(var(--muted))] text-left text-xs text-[hsl(var(--muted-foreground))]">
          <tr>
            {/* Selection is opt-in; detail tables keep their existing behavior.
                选择为可选能力，详情表格维持原有行为。 */}
            {selection ? <th className="w-10 px-3 py-2">
              <input type="checkbox" aria-label={tr('batch.select_page')}
                className="h-4 w-4 accent-[hsl(var(--primary))]"
                checked={eligibleCount > 0 && selectedCount === eligibleCount}
                ref={element => { if (element) element.indeterminate = selectedCount > 0 && selectedCount < eligibleCount }}
                disabled={selection.disabled || eligibleCount === 0}
                onChange={selection.onToggleAll} />
            </th> : null}
            {props.columns.map((column) => (
              <th key={column} className="px-3 py-2">
                {headerLabel(column)}
              </th>
            ))}
            {/* Keep row actions opt-in so summary tables stay reusable. */}
            {/* 让行级操作保持为可选项，避免影响通用执行表格的复用性。 */}
            {props.renderRowActions ? <th className="px-3 py-2 text-right">{tr('actions')}</th> : null}
          </tr>
        </thead>
        <tbody>
          {props.rows.map((row) => (
            <tr
              key={row.execution_id}
              className={cn(
                'border-t border-[hsl(var(--border))]',
                selection?.selected.has(row.execution_id) ? 'bg-[hsl(var(--accent))]' : undefined,
                props.onRowClick ? 'cursor-pointer hover:bg-[hsl(var(--accent))]' : undefined,
              )}
              onClick={props.onRowClick ? () => props.onRowClick?.(row) : undefined}
              role={props.onRowClick ? 'button' : undefined}
              tabIndex={props.onRowClick ? 0 : undefined}
              onKeyDown={
                props.onRowClick
                  ? (event) => {
                      if (event.key === 'Enter' || event.key === ' ') {
                        event.preventDefault()
                        props.onRowClick?.(row)
                      }
                    }
                  : undefined
              }
            >
              {selection ? <td className="px-3 py-2" onClick={event => event.stopPropagation()} onKeyDown={event => event.stopPropagation()}>
                <input type="checkbox"
                  className="h-4 w-4 accent-[hsl(var(--primary))]"
                  aria-label={tr('batch.select_row', { id: row.execution_id })}
                  title={selection.eligible.has(row.execution_id) ? undefined : tr('batch.ineligible')}
                  disabled={selection.disabled || !selection.eligible.has(row.execution_id)}
                  checked={selection.selected.has(row.execution_id)}
                  onChange={() => selection.onToggle(row.execution_id)} />
              </td> : null}
              {props.columns.map((column) => (
                <td key={column} className={cellClassName(column)}>
                  {cellContent(row, column)}
                </td>
              ))}
              {props.renderRowActions ? (
                <td className="px-3 py-2 text-right">{props.renderRowActions(row)}</td>
              ) : null}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  )
}
