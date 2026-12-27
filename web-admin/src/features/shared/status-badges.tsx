// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { statusLabel, useTranslation } from '../../i18n'
import { Badge } from '@/components/ui/badge'

function normalized(status: string) {
  return (status || '').toLowerCase()
}

export function TaskStatusBadge({ status }: { status: string }) {
  useTranslation()
  const s = normalized(status)
  if (s === 'active' || s === 'registered') return <Badge variant="success">{statusLabel(status)}</Badge>
  if (s === 'inactive' || s === 'deleting') return <Badge variant="secondary">{statusLabel(status)}</Badge>
  return <Badge variant="destructive">{statusLabel(status || 'unknown')}</Badge>
}

export function ExecutionStatusBadge({ status }: { status: string }) {
  const { t: tr } = useTranslation('shared')
  const s = normalized(status)
  if (s === 'completed') return <Badge variant="success">{tr('completed')}</Badge>
  if (s === 'running') return <Badge>{tr('running')}</Badge>
  if (s === 'pending') return <Badge variant="secondary">{tr('pending')}</Badge>
  if (s === 'cancelled' || s === 'timeout') return <Badge variant="secondary">{statusLabel(status)}</Badge>
  return <Badge variant="destructive">{statusLabel(status || 'unknown')}</Badge>
}

export function InstanceStatusBadge({ status }: { status: string }) {
  const { t: tr } = useTranslation('shared')
  const s = normalized(status)
  if (s === 'running') return <Badge variant="success">{tr('running')}</Badge>
  if (s === 'idle' || s === 'ready') return <Badge>{tr('ready')}</Badge>
  if (s === 'terminating' || s === 'stopping') return <Badge variant="secondary">{statusLabel(status)}</Badge>
  if (s === 'terminated' || s === 'absent') return <Badge variant="secondary">{statusLabel(status)}</Badge>
  return <Badge variant="destructive">{statusLabel(status || 'unknown')}</Badge>
}
