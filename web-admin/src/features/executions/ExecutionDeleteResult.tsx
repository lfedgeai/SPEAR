import { Button } from '@spear/web-ui/button'
import { useTranslation } from '@/i18n'
import type { DeletionResult } from './useExecutionDeletion'

/** Persistent feedback preserves raw server reasons and distinguishes unknown outcomes.
 * 持续反馈保留服务端原始原因，并区分结果未知与明确失败。 */
export function ExecutionDeleteResult(props: {
  result: DeletionResult
  busy: boolean
  onRetry: () => void
  onDismiss: () => void
}) {
  const { t } = useTranslation('executions')
  const { deleted, failed, uncertain } = props.result
  return (
    <section aria-label={t('batch.result_label')} className="space-y-3 rounded-md border border-[hsl(var(--border))] bg-[hsl(var(--muted)/0.4)] p-4">
      <p role="status" className="text-sm font-semibold">
        {uncertain ? t('batch.uncertain') : t('batch.result', { deleted: deleted.length, failed: failed.length })}
      </p>
      {failed.length > 0 ? (
        <>
          <p className="text-xs text-[hsl(var(--muted-foreground))]">{t('batch.partial_cleanup')}</p>
          <ul className="max-h-48 overflow-y-auto text-xs">
            {failed.map(({ row, message }) => (
              <li key={row.execution_id} className="border-t border-[hsl(var(--border))] py-2">
                <span className="break-all font-mono">{row.execution_id}</span>
                <p className="mt-1 whitespace-pre-wrap break-words">{message || t('message_delete_failed')}</p>
              </li>
            ))}
          </ul>
        </>
      ) : null}
      <div className="flex flex-wrap justify-end gap-2">
        <Button size="sm" variant="secondary" disabled={props.busy} onClick={props.onDismiss}>{t('batch.close')}</Button>
        {failed.length > 0 ? <Button size="sm" disabled={props.busy} onClick={props.onRetry}>{t('batch.retry', { count: failed.length })}</Button> : null}
      </div>
    </section>
  )
}
