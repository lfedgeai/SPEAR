import { useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { Link } from 'react-router-dom'
import { getTerminations } from '@/api/dashboard'
import { locale, useTranslation } from '@/i18n'

/** Fetch a page only while the legend group is open. / 仅在展开图例分类时读取一页明细。 */
export function TerminationRecords({ stale }: { stale: boolean }) {
  const { t } = useTranslation('dashboard')
  const [cursors, setCursors] = useState([''])
  const after = cursors[cursors.length - 1]
  const query = useQuery({
    queryKey: ['dashboard-terminations', stale, after],
    queryFn: ({ signal }) => getTerminations(stale, after, signal),
    refetchInterval: 15_000,
  })
  const page = query.data
  return <section className="mb-4 space-y-2 text-xs" aria-label={t(stale ? 'stale_terminating' : 'message_terminating')}>
    {query.isError ? <p role="status">{t('temporarily_unavailable')}</p> : !page ? <p>{t('loading')}</p> : <>
      {!page.records.length && <p>{t('no_records')}</p>}
      {page.records.map(row => <div key={row.instance_id} className="flex flex-wrap justify-between gap-2">
        <Link className="break-all font-mono underline" to={`/instances/${encodeURIComponent(row.instance_id)}`}>{row.instance_id}</Link>
        <span>{t('last_heartbeat', { time: new Date(row.last_seen_ms).toLocaleString(locale()) })}</span>
      </div>)}
    </>}
    <div className="flex gap-3">
      {cursors.length > 1 && <button onClick={() => setCursors(prev => prev.slice(0, -1))}>{t('previous_page')}</button>}
      {page?.next && !query.isError && <button onClick={() => setCursors(prev => [...prev, page.next])}>{t('next_page')}</button>}
    </div>
  </section>
}
