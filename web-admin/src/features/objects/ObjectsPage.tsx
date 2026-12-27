// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { i18n, useTranslation } from '../../i18n'
import { useMemo, useRef, useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { Download, Search, Trash2, Upload } from 'lucide-react'
import { useNavigate } from 'react-router-dom'
import { toast } from 'sonner'

import {
  deleteObject,
  getObjectDownloadUrl,
  listObjects,
  pinObject,
  putObject,
  releaseObject,
  retainObject,
  unpinObject,
} from '@/api/objects'
import { Badge } from '@/components/ui/badge'
import { Button } from '@spear/web-ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@spear/web-ui/card'
import { Input } from '@spear/web-ui/input'
import { formatObjectSize, formatObjectTs } from '@/features/objects/object-format'
import { ListPagination } from '@/features/shared/ListPagination'
import { ListSummary } from '@/features/shared/ListSummary'
import { useListTotal } from '@/features/shared/useListTotal'
import { useCursorPagination } from '@/features/shared/useCursorPagination'

/**
 * Object catalog list page.
 * 对象目录列表页。
 */
export default function ObjectsPage() {
  const { t: tr } = useTranslation('objects')
  const navigate = useNavigate()
  const qc = useQueryClient()
  const inputRef = useRef<HTMLInputElement | null>(null)
  const [selectedFiles, setSelectedFiles] = useState<File[]>([])
  const [uploading, setUploading] = useState(false)
  const [query, setQuery] = useState('')
  const pagination = useCursorPagination(20)

  const objectsQuery = useQuery({
    queryKey: ['objects', query, pagination.pageSize, pagination.pageToken],
    queryFn: () =>
      listObjects({
        prefix: query || undefined,
        source: 'user_uploaded',
        limit: pagination.pageSize,
        pageToken: pagination.pageToken,
      }),
    staleTime: 5_000,
  })

  const rows = useMemo(() => objectsQuery.data?.items || [], [objectsQuery.data])
  // Retain the catalog's source boundary; ProjectFS is a separate filesystem.
  // 保留目录的来源边界；ProjectFS 是独立文件系统。
  const overall = useListTotal(['objects', 'user_uploaded'], async () =>
    (await listObjects({ source: 'user_uploaded', limit: 1 })).totalCount)
  const totalCount = objectsQuery.data?.totalCount
  const nextPageToken = objectsQuery.data?.nextPageToken

  async function runObjectAction(action: () => Promise<unknown>, successMessage: string) {
    try {
      await action()
      toast.success(successMessage)
      await qc.invalidateQueries({ queryKey: ['objects'] })
    } catch (error) {
      toast.error((error as Error).message)
    }
  }

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <div className="text-lg font-semibold">{tr('objects')}</div>
          <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('browse_user_uploaded_object_metadata_and_trigger_object_lifecycle_operation')} </div>
        </div>
        <Button variant="secondary" onClick={() => Promise.all([objectsQuery.refetch(), overall.refetch()])}>{tr('refresh')} </Button>
      </div>
      <ListSummary total={overall.data} loading={overall.isPending} error={overall.isError}
        scope={tr('shared:summary.scopes.objects')} />

      <Card>
        <CardHeader>
          <CardTitle>{tr('upload')}</CardTitle>
        </CardHeader>
        <CardContent className="space-y-3">
          <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('uploaded_objects_are_classified_at_write_time_so_task_pickers_only_offer_ex')} </div>
          <input
            ref={inputRef}
            type="file"
            multiple
            data-testid="objects-input"
            className="hidden"
            onChange={(event) => {
              const files = event.target.files ? Array.from(event.target.files) : []
              setSelectedFiles(files)
            }}
          />
          <div className="flex flex-wrap items-center gap-2">
            <Button
              variant="secondary"
              onClick={() => inputRef.current?.click()}
              disabled={uploading}
            >{tr('choose_files')} </Button>
            <div className="text-sm text-[hsl(var(--muted-foreground))]">
              {selectedFiles.length === 0
                ? tr('no_object_selected')
                : selectedFiles.length === 1
                  ? selectedFiles[0].name
                  : i18n.t('objects:format_v0_files_selected', { v0: selectedFiles.length })}
            </div>
            <div className="ml-auto flex items-center gap-2">
              <Button
                variant="secondary"
                onClick={() => setSelectedFiles([])}
                disabled={uploading || selectedFiles.length === 0}
              >{tr('clear')} </Button>
              <Button
                onClick={async () => {
                  if (selectedFiles.length === 0) return
                  try {
                    setUploading(true)
                    let ok = 0
                    let fail = 0
                    for (const file of selectedFiles) {
                      try {
                        await putObject(file)
                        ok += 1
                      } catch (error) {
                        fail += 1
                        toast.error(`${file.name}: ${(error as Error).message}`)
                      }
                    }
                    await Promise.all([
                      qc.invalidateQueries({ queryKey: ['objects'] }),
                      qc.invalidateQueries({ queryKey: ['object-picker'] }),
                    ])
                    setSelectedFiles([])
                    if (ok > 0 && fail === 0) toast.success(i18n.t('objects:message_all_uploads_completed'))
                    if (ok > 0 && fail > 0) toast.warning(i18n.t('objects:message_uploads_completed_with_failures'))
                    if (ok === 0 && fail > 0) toast.error(i18n.t('objects:message_all_uploads_failed'))
                  } finally {
                    setUploading(false)
                  }
                }}
                disabled={uploading || selectedFiles.length === 0}
                data-testid="objects-upload"
              >
                <Upload className="h-4 w-4" />
                {uploading ? tr('uploading') : tr('upload')}
              </Button>
            </div>
          </div>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>{tr('catalog')}</CardTitle>
        </CardHeader>
        <CardContent className="space-y-3">
          <div className="flex items-center gap-2">
            <div className="relative w-full max-w-md">
              <Search className="absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-[hsl(var(--muted-foreground))]" />
              <Input
                value={query}
                onChange={(e) => {
                  setQuery(e.target.value)
                  pagination.reset()
                }}
                placeholder={tr('search_uploaded_object_key')}
                className="pl-9"
                data-testid="objects-search"
              />
            </div>
          </div>

          <div className="overflow-x-auto overflow-y-hidden rounded-[var(--radius)] border border-[hsl(var(--border))] bg-[hsl(var(--background))]">
            <div className="min-w-[1120px]" data-testid="objects-catalog-layout">
              <div className="grid grid-cols-12 border-b border-[hsl(var(--border))] bg-[hsl(var(--muted))] px-3 py-2 text-xs font-medium text-[hsl(var(--muted-foreground))]">
                <div className="col-span-4">{tr('object')}</div>
                <div className="col-span-2">{tr('size')}</div>
                <div className="col-span-2">{tr('state_type')}</div>
                <div className="col-span-1">{tr('refs')}</div>
                <div className="col-span-3">{tr('updated_actions')}</div>
              </div>

              {rows.length === 0 ? (
                <div className="p-6 text-sm text-[hsl(var(--muted-foreground))]">
                  {objectsQuery.isLoading
                    ? tr('loading_222')
                    : objectsQuery.isError
                      ? tr('failed_to_load_objects')
                      : tr('no_objects')}
                </div>
              ) : (
                <div className="max-h-[560px] overflow-auto">
                  {rows.map((object) => (
                    <div
                      key={object.key}
                      data-testid={`objects-row-${object.key}`}
                      className="grid grid-cols-12 items-center gap-2 border-b border-[hsl(var(--border))] px-3 py-2 text-sm last:border-b-0"
                    >
                      <button
                        type="button"
                        className="col-span-4 min-w-0 text-left"
                        onClick={() => navigate(`/objects/${encodeURIComponent(object.key)}`)}
                      >
                        <div className="truncate font-medium">{object.name || object.key}</div>
                        <div className="mt-1 truncate font-mono text-xs text-[hsl(var(--muted-foreground))]">
                          {object.key}
                        </div>
                      </button>
                      <div className="col-span-2 text-[hsl(var(--muted-foreground))]">
                        {formatObjectSize(object.size)}
                      </div>
                      <div className="col-span-2 text-[hsl(var(--muted-foreground))]">
                        <div className="flex flex-wrap items-center gap-2">
                          <Badge variant={object.state === 'deleting' ? 'secondary' : 'success'}>
                            {object.state}
                          </Badge>
                          {object.pinned ? <Badge variant="secondary">{tr('pinned')}</Badge> : null}
                          {object.classification?.kind === 'executable_wasm' ? (
                            <Badge variant="secondary">WASM</Badge>
                          ) : object.classification?.kind === 'capture_artifact' ? (
                            <Badge variant="secondary">{tr('artifact')}</Badge>
                          ) : (
                            <Badge variant="secondary">{tr('file')}</Badge>
                          )}
                        </div>
                      </div>
                      <div className="col-span-1 text-[hsl(var(--muted-foreground))]">
                        {object.refCount ?? 0}
                      </div>
                      <div className="col-span-3 min-w-0">
                        <div className="flex flex-col items-end gap-2">
                          <div className="w-full text-xs text-[hsl(var(--muted-foreground))] text-right">
                            {formatObjectTs(object.updatedAt)}
                          </div>
                          <div className="flex flex-wrap justify-end gap-2">
                            <a
                              className="inline-flex"
                              href={getObjectDownloadUrl(object.key)}
                              target="_blank"
                              rel="noreferrer"
                            >
                              <Button variant="ghost" size="sm">
                                <Download className="h-4 w-4" />{tr('download')} </Button>
                            </a>
                            <Button
                              variant="ghost"
                              size="sm"
                              onClick={() =>
                                runObjectAction(
                                  () =>
                                    object.pinned
                                      ? unpinObject(object.key)
                                      : pinObject(object.key),
                                  object.pinned ? i18n.t('objects:message_object_unpinned') : i18n.t('objects:message_object_pinned'),
                                )
                              }
                              data-testid={`objects-pin-${object.key}`}
                            >
                              {object.pinned ? tr('unpin') : tr('pin')}
                            </Button>
                            <Button
                              variant="ghost"
                              size="sm"
                              onClick={() =>
                                runObjectAction(() => retainObject(object.key), i18n.t('objects:message_reference_retained'))
                              }
                              data-testid={`objects-retain-${object.key}`}
                            >{tr('retain')} </Button>
                            <Button
                              variant="ghost"
                              size="sm"
                              onClick={() =>
                                runObjectAction(() => releaseObject(object.key), i18n.t('objects:message_reference_released'))
                              }
                              disabled={(object.refCount ?? 0) <= 0}
                              data-testid={`objects-release-${object.key}`}
                            >{tr('release')} </Button>
                            <Button
                              variant="destructive"
                              size="sm"
                              onClick={() => runObjectAction(() => deleteObject(object.key), i18n.t('objects:message_deleted'))}
                              disabled={(object.refCount ?? 0) > 0 || !!object.pinned}
                              data-testid={`objects-delete-${object.key}`}
                            >
                              <Trash2 className="h-4 w-4" />{tr('delete')} </Button>
                          </div>
                        </div>
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </div>
          </div>
          <ListPagination
            page={pagination.page}
            pageSize={pagination.pageSize}
            currentCount={rows.length}
            totalCount={totalCount}
            hasNextPage={!!nextPageToken}
            loading={objectsQuery.isLoading}
            itemLabel="objects"
            onPageChange={(nextPage) => {
              if (nextPage < pagination.page) {
                pagination.goPrev()
                return
              }
              if (nextPage > pagination.page) {
                pagination.goNext(nextPageToken)
              }
            }}
            onPageSizeChange={pagination.setPageSize}
          />
        </CardContent>
      </Card>
    </div>
  )
}
