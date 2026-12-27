import { useRef } from 'react'
import { Trash2 } from 'lucide-react'
import type { ExecutionSummary } from '@/api/types'
import { Button } from '@spear/web-ui/button'
import { Dialog, DialogContent, DialogHeader } from '@/components/ui/dialog'
import { useTranslation } from '@/i18n'

/** Freeze the confirmed targets, with a safe initial focus and no false undo.
 * 确认目标保持快照，默认聚焦取消，不提供无法兑现的撤销。 */
export function ExecutionDeleteDialog(props: {
  target: { rows: ExecutionSummary[]; batch: boolean } | null
  busy: boolean
  onCancel: () => void
  onConfirm: () => Promise<void>
}) {
  const { t } = useTranslation('executions')
  const cancel = useRef<HTMLButtonElement>(null)
  const count = props.target?.rows.length ?? 0
  return (
    <Dialog open={!!props.target} onOpenChange={open => { if (!open) props.onCancel() }}>
      <DialogContent className="w-[min(560px,calc(100vw-24px))]"
        onOpenAutoFocus={event => { event.preventDefault(); cancel.current?.focus() }}
        onEscapeKeyDown={event => { if (props.busy) event.preventDefault() }}
        onInteractOutside={event => { if (props.busy) event.preventDefault() }}>
        <DialogHeader title={props.target?.batch ? t('batch.confirm_title', { count }) : t('delete_execution_history')}
          description={t('batch.irreversible')} />
        <div className="mb-4 rounded-md border border-[hsl(var(--warning)/0.4)] bg-[hsl(var(--warning)/0.08)] p-3 text-sm">
          <p>{t('this_permanently_removes_the_archived_execution_record_logs_captures_and_ar')}</p>
          <p className="mt-1">{t('batch.unaffected')}</p>
        </div>
        <ul className="max-h-56 overflow-y-auto rounded-md border border-[hsl(var(--border))]">
          {props.target?.rows.map(row => (
            <li key={row.execution_id} className="flex flex-wrap justify-between gap-2 border-b border-[hsl(var(--border))] p-3 text-xs last:border-0">
              <span className="break-all font-mono">{row.execution_id}</span>
              <span className="break-all text-[hsl(var(--muted-foreground))]">{row.task_id || '-'}</span>
            </li>
          ))}
        </ul>
        <div className="mt-5 flex justify-end gap-2">
          <Button ref={cancel} variant="secondary" disabled={props.busy} onClick={props.onCancel}>{t('batch.cancel')}</Button>
          <Button variant="destructive" disabled={props.busy || !count} onClick={props.onConfirm}>
            <Trash2 className="mr-2 h-4 w-4" />
            {props.busy ? t('batch.deleting', { count }) : props.target?.batch ? t('batch.confirm', { count }) : t('message_delete_history')}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  )
}
