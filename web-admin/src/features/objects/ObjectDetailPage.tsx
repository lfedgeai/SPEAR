// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { i18n, useTranslation } from '../../i18n'
import { Link, useNavigate, useParams } from 'react-router-dom'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { Download, Trash2 } from 'lucide-react'
import { toast } from 'sonner'

import {
  deleteObject,
  getObjectDownloadUrl,
  headObject,
  listObjectConsumers,
  pinObject,
  releaseObject,
  retainObject,
  unpinObject,
} from '@/api/objects'
import { Badge } from '@/components/ui/badge'
import { Button } from '@spear/web-ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@spear/web-ui/card'
import { formatObjectSize, formatObjectTs } from '@/features/objects/object-format'
import StructuredDataPreview from '@/features/shared/StructuredDataPreview'

/**
 * Object detail page backed by metadata-first loading.
 * 以元数据优先方式加载的对象详情页。
 */
export default function ObjectDetailPage() {
  const { t: tr } = useTranslation('objects')
  const navigate = useNavigate()
  const qc = useQueryClient()
  const { key } = useParams()
  const objectKey = key || ''

  const objectQuery = useQuery({
    queryKey: ['object', objectKey],
    queryFn: () => headObject(objectKey),
    enabled: !!objectKey,
  })
  const consumersQuery = useQuery({
    queryKey: ['objectConsumers', objectKey],
    queryFn: () => listObjectConsumers(objectKey),
    enabled: !!objectKey,
  })

  const detail = objectQuery.data
  const consumerCount =
    consumersQuery.data?.activeConsumerCount ?? detail?.activeConsumerCount ?? 0
  const blockingDelete =
    !!detail &&
    ((detail.refCount ?? 0) > 0 ||
      !!detail.pinned ||
      detail.blockingDelete === true ||
      consumersQuery.data?.blockingDelete === true)
  const deleteHint = detail
    ? detail.pinned
      ? i18n.t('objects:message_delete_is_blocked_while_the_object_is_pinned')
      : (detail.refCount ?? 0) > 0
        ? i18n.t('objects:message_delete_is_blocked_while_the_object_still_has_retained_references')
        : consumerCount > 0
          ? i18n.t('objects:consumer_blocked', { count: consumerCount })
          : null
    : null

  async function runObjectAction(action: () => Promise<unknown>, successMessage: string) {
    try {
      await action()
      toast.success(successMessage)
      await Promise.all([
        qc.invalidateQueries({ queryKey: ['object', objectKey] }),
        qc.invalidateQueries({ queryKey: ['objectConsumers', objectKey] }),
        qc.invalidateQueries({ queryKey: ['objects'] }),
      ])
    } catch (error) {
      toast.error((error as Error).message)
    }
  }

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between">
        <div>
          <div className="text-lg font-semibold">{tr('object')}</div>
          <div className="text-sm text-[hsl(var(--muted-foreground))]">
            <Link to="/objects" className="hover:underline">{tr('objects')} </Link>
            <span className="mx-2">/</span>
            <span className="font-mono text-xs">{objectKey}</span>
          </div>
        </div>
        <div className="flex items-center gap-2">
          <a
            className="inline-flex"
            href={getObjectDownloadUrl(objectKey)}
            target="_blank"
            rel="noreferrer"
          >
            <Button variant="secondary" size="sm">
              <Download className="h-4 w-4" />{tr('download')} </Button>
          </a>
          {detail ? (
            <>
              <Button
                variant="secondary"
                size="sm"
                onClick={() =>
                  runObjectAction(
                    () => (detail.pinned ? unpinObject(objectKey) : pinObject(objectKey)),
                    detail.pinned ? i18n.t('objects:message_object_unpinned') : i18n.t('objects:message_object_pinned'),
                  )
                }
              >
                {detail.pinned ? tr('unpin') : tr('pin')}
              </Button>
              <Button
                variant="secondary"
                size="sm"
                onClick={() => runObjectAction(() => retainObject(objectKey), i18n.t('objects:message_reference_retained'))}
              >{tr('retain')} </Button>
              <Button
                variant="secondary"
                size="sm"
                onClick={() => runObjectAction(() => releaseObject(objectKey), i18n.t('objects:message_reference_released'))}
                disabled={(detail.refCount ?? 0) <= 0}
              >{tr('release')} </Button>
            </>
          ) : null}
          <Button
            variant="destructive"
            size="sm"
            onClick={async () => {
              try {
                await deleteObject(objectKey)
                toast.success(i18n.t('objects:message_deleted'))
                await qc.invalidateQueries({ queryKey: ['objects'] })
                navigate('/objects')
              } catch (error) {
                toast.error((error as Error).message)
              }
            }}
            disabled={!detail || blockingDelete}
          >
            <Trash2 className="h-4 w-4" />{tr('delete')} </Button>
        </div>
      </div>

      <Card>
        <CardHeader>
          <div className="flex items-center justify-between">
            <CardTitle>{tr('summary')}</CardTitle>
            <Button variant="secondary" size="sm" onClick={() => objectQuery.refetch()}>{tr('refresh')} </Button>
          </div>
        </CardHeader>
        <CardContent>
          {objectQuery.isLoading ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('loading')}</div>
          ) : objectQuery.isError || !detail ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('failed_to_load_object_metadata')} </div>
          ) : (
            <div className="grid grid-cols-2 gap-3 text-sm">
              <div>
                <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('key')}</div>
                <div className="mt-1 break-all font-mono">{detail.key}</div>
              </div>
              <div>
                <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('name')}</div>
                <div className="mt-1">{detail.name || '-'}</div>
              </div>
              <div>
                <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('size')}</div>
                <div className="mt-1">{formatObjectSize(detail.size)}</div>
              </div>
              <div>
                <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('state')}</div>
                <div className="mt-1">
                  <Badge variant={detail.state === 'deleting' ? 'secondary' : 'success'}>
                    {detail.state}
                  </Badge>
                </div>
              </div>
              <div>
                <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('source')}</div>
                <div className="mt-1">{detail.classification?.source || '-'}</div>
              </div>
              <div>
                <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('kind')}</div>
                <div className="mt-1">{detail.classification?.kind || '-'}</div>
              </div>
              <div>
                <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('checksum')}</div>
                <div className="mt-1 font-mono text-xs">{detail.checksum || '-'}</div>
              </div>
              <div>
                <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('reference_count')}</div>
                <div className="mt-1">{detail.refCount ?? '-'}</div>
              </div>
              <div>
                <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('active_consumers')}</div>
                <div className="mt-1">{consumerCount}</div>
              </div>
              <div>
                <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('executable_types')}</div>
                <div className="mt-1">
                  {detail.classification?.taskExecutableTypes?.length
                    ? detail.classification.taskExecutableTypes.join(', ')
                    : '-'}
                </div>
              </div>
              <div>
                <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('pinned')}</div>
                <div className="mt-1">{detail.pinned ? tr('yes') : tr('no')}</div>
              </div>
              <div>
                <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('delete_ready')}</div>
                <div className="mt-1">{blockingDelete ? tr('no') : tr('yes')}</div>
              </div>
              <div>
                <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('created')}</div>
                <div className="mt-1">{formatObjectTs(detail.createdAt)}</div>
              </div>
              <div className="col-span-2">
                <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('updated')}</div>
                <div className="mt-1">{formatObjectTs(detail.updatedAt)}</div>
              </div>
              {deleteHint ? (
                <div className="col-span-2 rounded-md border border-[hsl(var(--border))] bg-[hsl(var(--muted))] px-3 py-2 text-xs text-[hsl(var(--muted-foreground))]">
                  {deleteHint}
                </div>
              ) : null}
            </div>
          )}
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>{tr('used_by')}</CardTitle>
        </CardHeader>
        <CardContent>
          {consumersQuery.isLoading ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('loading')}</div>
          ) : consumersQuery.isError ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('failed_to_load_object_consumers')} </div>
          ) : consumersQuery.data && consumersQuery.data.consumers.length > 0 ? (
            <div className="space-y-3">
              {consumersQuery.data.consumers.map((consumer) => (
                <div
                  key={consumer.consumerId}
                  className="rounded-md border border-[hsl(var(--border))] px-3 py-3 text-sm"
                >
                  <div className="flex items-center justify-between gap-3">
                    <div>
                      <div className="font-medium">{consumer.consumerDisplayName}</div>
                      <div className="text-xs text-[hsl(var(--muted-foreground))]">
                        {consumer.kind}
                      </div>
                    </div>
                    <Badge variant="secondary">{consumer.taskStatus || consumer.consumerStatus}</Badge>
                  </div>
                  <div className="mt-2 text-xs text-[hsl(var(--muted-foreground))]">
                    {consumer.taskId ? (
                      <Link className="hover:underline" to={`/tasks/${consumer.taskId}`}>
                        {consumer.taskId}
                      </Link>
                    ) : consumer.projectId ? (
                      <Link className="hover:underline" to={`/projects?project_id=${encodeURIComponent(consumer.projectId)}`}>
                        {consumer.projectId}
                      </Link>
                    ) : (
                      consumer.consumerId
                    )}
                    {consumer.endpoint ? ` · ${consumer.endpoint}` : ''}
                  </div>
                </div>
              ))}
            </div>
          ) : (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('no_active_consumers')} </div>
          )}
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>{tr('metadata')}</CardTitle>
        </CardHeader>
        <CardContent>
          {objectQuery.isLoading ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('loading')}</div>
          ) : objectQuery.isError || !detail ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('failed_to_load_metadata')} </div>
          ) : detail.metadata && Object.keys(detail.metadata).length > 0 ? (
            <StructuredDataPreview className="max-h-[360px]" value={detail.metadata} />
          ) : (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('no_metadata')}</div>
          )}
        </CardContent>
      </Card>
    </div>
  )
}
