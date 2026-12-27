// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { i18n, useTranslation } from '../../i18n'
import { useEffect, useState } from 'react'
import { toast } from 'sonner'

import { deleteTask } from '@/api/tasks'
import { Button } from '@spear/web-ui/button'
import { Dialog, DialogContent, DialogHeader } from '@/components/ui/dialog'
import { Input } from '@spear/web-ui/input'

type DeleteTaskDialogProps = {
  /** Whether the dialog is open / 对话框是否打开 */
  open: boolean
  /** Open state callback / 打开状态回调 */
  onOpenChange: (open: boolean) => void
  /** Target task id / 目标任务 ID */
  taskId: string
  /** Optional task name / 可选任务名称 */
  taskName?: string
  /** Called after delete request is accepted / 删除请求成功后的回调 */
  onDeleted?: () => void
}

/**
 * Confirm and submit a coordinated task delete request.
 * 确认并提交协同 task 删除请求。
 */
export default function DeleteTaskDialog(props: DeleteTaskDialogProps) {
  const { t: tr } = useTranslation('tasks')
  const [reason, setReason] = useState('')
  const [force, setForce] = useState(true)
  const [submitting, setSubmitting] = useState(false)
  const [error, setError] = useState('')

  useEffect(() => {
    if (!props.open) {
      setReason('')
      setForce(true)
      setSubmitting(false)
      setError('')
    }
  }, [props.open])

  return (
    <Dialog open={props.open} onOpenChange={props.onOpenChange}>
      <DialogContent className="w-[min(560px,calc(100vw-24px))]">
        <DialogHeader
          title={tr('delete_task')}
          description={tr('this_requests_coordinated_runtime_cleanup_and_then_removes_the_task_from_sm')}
        />
        <div className="space-y-3">
          <div className="grid grid-cols-1 gap-3 text-sm sm:grid-cols-2">
            <div>
              <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('task_id')}</div>
              <div className="font-mono text-xs">{props.taskId || '-'}</div>
            </div>
            <div>
              <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('task_name')}</div>
              <div className="truncate text-sm">{props.taskName || '-'}</div>
            </div>
          </div>

          <div className="space-y-1">
            <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('reason_optional')}</div>
            <Input
              value={reason}
              onChange={(event) => setReason(event.target.value)}
              placeholder={tr('reason_for_deletion')}
            />
          </div>

          <label className="flex items-start gap-3 rounded-[var(--radius)] border border-[hsl(var(--border))] p-3 text-sm">
            <input
              type="checkbox"
              checked={force}
              onChange={(event) => setForce(event.target.checked)}
              className="mt-0.5"
            />
            <div>
              <div className="font-medium">{tr('force_runtime_cleanup')}</div>
              <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('stops_instances_that_still_belong_to_this_task_before_final_deletion')} </div>
            </div>
          </label>

          {error ? <div className="text-sm text-[hsl(var(--destructive))]">{error}</div> : null}

          <div className="flex justify-end gap-2">
            <Button
              variant="secondary"
              onClick={() => props.onOpenChange(false)}
              disabled={submitting}
            >{tr('cancel')} </Button>
            <Button
              variant="destructive"
              disabled={submitting || !props.taskId}
              onClick={async () => {
                if (!props.taskId) return
                setSubmitting(true)
                setError('')
                try {
                  const resp = await deleteTask({
                    task_id: props.taskId,
                    reason: reason.trim() ? reason.trim() : undefined,
                    force,
                  })
                  if (!resp.success) {
                    setError(resp.message || i18n.t('tasks:message_delete_task_failed'))
                    return
                  }
                  toast.success(resp.message || i18n.t('tasks:message_task_deletion_requested'))
                  props.onOpenChange(false)
                  props.onDeleted?.()
                } catch (err) {
                  setError(String((err as { message?: string } | null)?.message || err || i18n.t('tasks:message_delete_task_failed')))
                } finally {
                  setSubmitting(false)
                }
              }}
            >
              {submitting ? tr('deleting') : tr('delete')}
            </Button>
          </div>
        </div>
      </DialogContent>
    </Dialog>
  )
}
