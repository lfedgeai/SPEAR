import { locale, useTranslation } from '@/i18n'

type Metric = {
  id: string
  label: string
  value: number | null | undefined
  tone?: 'neutral' | 'success' | 'warning'
}

type Props = {
  total: number | null | undefined
  scope: string
  metrics?: Metric[]
  loading?: boolean
  error?: boolean
}

const dotColors = {
  neutral: 'bg-[hsl(var(--muted-foreground))]',
  success: 'bg-[hsl(var(--success))]',
  warning: 'bg-[hsl(var(--warning))]',
}

/** Read-only resource summary; pages own queries, scope and refresh behavior.
 * 只读资源概况；查询、统计范围和刷新行为由页面负责。 */
export function ListSummary({ total, scope, metrics = [], loading = false, error = false }: Props) {
  const { t } = useTranslation('shared')
  const items: Metric[] = [{ id: 'total', label: t('summary.total'), value: total }, ...metrics]

  return (
    <div className="flex min-h-10 flex-wrap items-center justify-between gap-x-6 gap-y-2 py-1">
      <dl aria-label={t('summary.label')} aria-busy={loading} className="flex flex-wrap items-center gap-x-5 gap-y-2">
        {items.map(({ id, label, value, tone }) => {
          const known = !loading && !error && typeof value === 'number' && Number.isSafeInteger(value) && value >= 0
          return (
            <div key={id} className="flex items-center gap-2 border-l border-[hsl(var(--border))] pl-5 first:border-0 first:pl-0">
              <dt className="inline-flex items-center gap-2 text-[0.8125rem] text-[hsl(var(--muted-foreground))]">
                {tone ? <span aria-hidden="true" className={`h-1.5 w-1.5 rounded-full ${dotColors[tone]}`} /> : null}
                {label}
              </dt>
              <dd className="text-base font-semibold tabular-nums" aria-label={known ? undefined : t(loading ? 'summary.loading' : 'summary.unavailable')}>
                {known ? value.toLocaleString(locale()) : loading ? '...' : '-'}
              </dd>
            </div>
          )
        })}
      </dl>
      <p className="text-xs text-[hsl(var(--muted-foreground))]">
        {error ? t('summary.unavailable') : scope}
      </p>
    </div>
  )
}
