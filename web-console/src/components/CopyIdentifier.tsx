import { useState } from 'react'
import { useTranslation } from '../i18n'
import { ConsoleIcon } from './ConsoleIcon'

/** Abbreviate presentation only; tooltip, accessibility and clipboard retain the full ID.
 * 仅缩短视觉展示；提示、无障碍标签和剪贴板保留完整标识符。 */
export function CopyIdentifier({ value }: { value: string }) {
  const { t: tr } = useTranslation('console')
  const [result, setResult] = useState<{ value: string; status: 'copied' | 'copy_failed' } | null>(null)
  const feedback = result?.value === value ? result.status : null
  const short = value.length > 24 ? `${value.slice(0, 8)}…${value.slice(-6)}` : value
  return (
    <span className="cw-copyIdentifier">
      <button type="button" title={value} aria-label={tr('redesign.copy_id', { id: value })}
        onClick={async () => {
          try {
            if (!navigator.clipboard) throw new Error('Clipboard unavailable')
            await navigator.clipboard.writeText(value)
            setResult({ value, status: 'copied' })
          } catch {
            setResult({ value, status: 'copy_failed' })
          }
        }}>
        <span className="cw-detailValueMono">{short}</span><ConsoleIcon name="copy" />
      </button>
      {feedback ? <span role="status">{tr(`redesign.${feedback}`)}</span> : null}
      {feedback === 'copy_failed' ? <code className="cw-copyFallback">{value}</code> : null}
    </span>
  )
}
