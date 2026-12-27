// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { statusLabel, useTranslation } from '../../i18n'
/**
 * Node status panel for unified AI backend detail pages.
 * 统一 AI backend 详情页的节点状态面板。
 */

import { Link } from 'react-router-dom'

import type { AiBackendNodeStatusSnapshot } from '@/api/ai-backends'
import { Badge } from '@/components/ui/badge'
import { Card, CardContent, CardHeader, CardTitle } from '@spear/web-ui/card'

function StatusBadge(props: { status: string; available: boolean }) {
  const { t: tr } = useTranslation('ai-backends')
  if (props.available && props.status === 'ready') return <Badge variant="success">{tr('ready')}</Badge>
  if (props.status === 'error') return <Badge variant="destructive">{tr('error')}</Badge>
  if (props.status === 'degraded') return <Badge variant="secondary">{tr('degraded')}</Badge>
  return <Badge variant="secondary">{statusLabel(props.status)}</Badge>
}

export default function NodeStatusPanel(props: {
  statuses: AiBackendNodeStatusSnapshot[]
}) {
  const { t: tr } = useTranslation('ai-backends')
  return (
    <Card>
      <CardHeader>
        <CardTitle>{tr('node_status')}</CardTitle>
      </CardHeader>
      <CardContent>
        {props.statuses.length > 0 ? (
          <div className="overflow-auto rounded-[var(--radius)] border border-[hsl(var(--border))]">
            <table className="w-full text-sm">
              <thead className="bg-[hsl(var(--muted))] text-left text-xs text-[hsl(var(--muted-foreground))]">
                <tr>
                  <th className="px-3 py-2">{tr('node')}</th>
                  <th className="px-3 py-2">{tr('status')}</th>
                  <th className="px-3 py-2">{tr('runtime_backend')}</th>
                  <th className="px-3 py-2">{tr('endpoint')}</th>
                  <th className="px-3 py-2">{tr('observed_gen')}</th>
                  <th className="px-3 py-2">{tr('reason')}</th>
                </tr>
              </thead>
              <tbody>
                {props.statuses.map((status) => (
                  <tr key={`${status.backend_id}:${status.node_uuid}`} className="border-t border-[hsl(var(--border))]">
                    <td className="px-3 py-2 font-mono text-xs">
                      <Link
                        to={`/nodes/${encodeURIComponent(status.node_uuid)}`}
                        className="hover:underline"
                      >
                        {status.node_uuid}
                      </Link>
                    </td>
                    <td className="px-3 py-2">
                      <StatusBadge status={status.status} available={status.available} />
                    </td>
                    <td className="px-3 py-2 font-mono text-xs">
                      {status.runtime_backend_name || '-'}
                    </td>
                    <td className="px-3 py-2 font-mono text-xs">{status.endpoint || '-'}</td>
                    <td className="px-3 py-2 text-xs">{status.observed_generation}</td>
                    <td className="px-3 py-2 text-xs text-[hsl(var(--muted-foreground))]">
                      {status.status_reason || '-'}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        ) : (
          <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('no_node_status_reported')}</div>
        )}
      </CardContent>
    </Card>
  )
}
