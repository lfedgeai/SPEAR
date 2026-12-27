// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { useTranslation } from '../../i18n'
/** Accessible SVG charts with explicit empty and unavailable states.
 * 可访问的 SVG 图表，明确区分空数据和不可用状态。 */
import { ArrowRight, Info } from 'lucide-react'
import { Link } from 'react-router-dom'
import { Card } from '@spear/web-ui/card'
import { completeDistribution, formatCount, percentage, type Segment } from './dashboardModel'

type Props = {
  title: string
  description: string
  total: number | null
  segments: Segment[]
  centerLabel: string
  summary: string | null
  note: string
  to: string
  linkLabel: string
  loading: boolean
  children?: React.ReactNode
}

export function HealthChart(props: Props) {
  const { t: tr } = useTranslation('dashboard')
  const available = completeDistribution(props.total, props.segments)
  const total = available ? props.total! : null
  let offset = 0
  const circumference = 2 * Math.PI * 72
  const slices = props.segments.map((segment) => {
    const length = total ? segment.count / total * circumference : 0
    const slice = { ...segment, length, offset }
    offset += length
    return slice
  })

  return (
    <Card className="min-w-0 p-5">
      <div className="flex items-start justify-between gap-3">
        <div>
          <h2 className="text-sm font-semibold">{props.title}</h2>
          <p className="mt-1 text-xs text-[hsl(var(--muted-foreground))]">{props.description}</p>
        </div>
        <Link to={props.to} className="flex shrink-0 items-center gap-1 text-xs text-[hsl(var(--muted-foreground))] hover:underline">
          {props.linkLabel}<ArrowRight className="h-3 w-3" />
        </Link>
      </div>
      <div className="flex min-h-[230px] flex-col items-center justify-center gap-5 py-5 sm:flex-row">
        <div className="relative h-[176px] w-[176px] shrink-0">
          <svg viewBox="0 0 180 180" role="img" aria-label={`${props.title}: ${props.loading ? tr('loading_237') : total === null ? tr('unavailable') : tr('chart_total', { value: formatCount(total) })}`}>
            <circle cx="90" cy="90" r="72" fill="none" stroke="hsl(var(--muted))" strokeWidth="17" />
            {total !== null && total > 0 && slices.filter((slice) => slice.count > 0).map((slice) => (
              <circle key={slice.label} cx="90" cy="90" r="72" fill="none"
                stroke={slice.color} strokeWidth="17" transform="rotate(-90 90 90)"
                strokeDasharray={`${slice.length} ${circumference - slice.length}`}
                strokeDashoffset={-slice.offset}>
                <title>{`${slice.label}: ${slice.count} (${percentage(slice.count, total)})`}</title>
              </circle>
            ))}
          </svg>
          <div className="pointer-events-none absolute inset-0 flex flex-col items-center justify-center">
            <span className="text-3xl font-semibold tracking-tight">{formatCount(total)}</span>
            <span className="mt-1 text-[0.625rem] text-[hsl(var(--muted-foreground))]">
              {props.loading ? tr('loading') : total === null ? tr('unavailable_238') : total === 0 ? tr('no_records') : props.centerLabel}
            </span>
            {total !== null && total > 0 && props.summary && (
              <span className="mt-2 rounded bg-[hsl(var(--success)/0.1)] px-2 py-1 text-[0.625rem] text-[hsl(var(--success))]">{props.summary}</span>
            )}
          </div>
        </div>
        {available ? (
          <ul className="w-full min-w-0 flex-1 space-y-3 text-xs">
            {props.segments.map((segment) => (
              <li key={segment.label}>
                <div className="flex items-center gap-2">
                  <span className="h-2 w-2 shrink-0 rounded-full" style={{ background: segment.color }} />
                  <span className="flex-1">{segment.inspect && (segment.count > 0 || segment.expanded)
                    ? <button type="button" onClick={segment.inspect} aria-expanded={segment.expanded} className="underline underline-offset-2">{segment.label}</button>
                    : segment.label}</span>
                  <strong className="font-medium tabular-nums">{formatCount(segment.count)}</strong>
                  <span className="w-12 text-right tabular-nums text-[hsl(var(--muted-foreground))]">{percentage(segment.count, total!) ?? '-'}</span>
                </div>
                {segment.detail && <p className="ml-4 mt-1 text-[0.625rem] text-[hsl(var(--muted-foreground))]">{segment.detail}</p>}
              </li>
            ))}
          </ul>
        ) : (
          <p className="max-w-52 text-center text-xs leading-5 text-[hsl(var(--muted-foreground))]">
            {props.loading ? tr('loading_current_status') : tr('status_data_is_temporarily_unavailable_no_distribution_is_estimated')}
          </p>
        )}
      </div>
      {available && props.children}
      <p className="flex items-start gap-2 border-t border-[hsl(var(--border))] pt-3 text-[0.625rem] leading-4 text-[hsl(var(--muted-foreground))]">
        <Info className="mt-0.5 h-3 w-3 shrink-0" />{props.note}
      </p>
    </Card>
  )
}
