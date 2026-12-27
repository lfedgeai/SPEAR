// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { useTranslation } from '../../i18n'
import { useEffect, useMemo, useState } from 'react'
import { useInfiniteQuery } from '@tanstack/react-query'

import { listObjects } from '@/api/objects'
import { Button } from '@spear/web-ui/button'
import { Dialog, DialogContent, DialogHeader } from '@/components/ui/dialog'
import { Input } from '@spear/web-ui/input'
import { formatObjectSize, formatObjectTs } from '@/features/objects/object-format'
import type { ObjectExecutableType, ObjectSummary } from '@/features/objects/object-types'

/**
 * Reusable object picker for task creation and future forms.
 * 用于任务创建及后续表单复用的对象选择器。
 */
export default function ObjectPickerModal(props: {
  open: boolean
  onOpenChange: (open: boolean) => void
  onSelect: (object: ObjectSummary) => void
  executableType?: ObjectExecutableType
}) {
  const { t: tr } = useTranslation('objects')
  const [query, setQuery] = useState('')

  const objectsQuery = useInfiniteQuery({
    queryKey: ['object-picker', query, props.executableType, props.open],
    queryFn: ({ pageParam }) =>
      listObjects({
        prefix: query || undefined,
        usage: 'task_executable',
        executableType: props.executableType,
        limit: 60,
        pageToken: pageParam,
      }),
    enabled: props.open,
    staleTime: 5_000,
    refetchOnMount: 'always',
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (lastPage) => lastPage.nextPageToken,
  })

  const rows = useMemo(
    () => objectsQuery.data?.pages.flatMap((page) => page.items) ?? [],
    [objectsQuery.data],
  )

  useEffect(() => {
    if (!props.open) return
    void objectsQuery.refetch()
  }, [objectsQuery, props.open])

  return (
    <Dialog open={props.open} onOpenChange={props.onOpenChange}>
      <DialogContent>
        <DialogHeader
          title={tr('choose_object')}
          description={tr('pick_an_object_compatible_with_the_current_task_executable_type')}
        />

        <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-hidden">
          <Input
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={tr('filter_by_object_key_or_name')}
            data-testid="object-picker-filter"
          />

          <div className="flex min-h-0 flex-1 flex-col overflow-x-auto overflow-y-hidden rounded-[var(--radius)] border border-[hsl(var(--border))] bg-[hsl(var(--background))]">
            <div className="min-w-[720px]" data-testid="object-picker-layout">
              <div className="grid grid-cols-12 border-b border-[hsl(var(--border))] bg-[hsl(var(--muted))] px-3 py-2 text-xs font-medium text-[hsl(var(--muted-foreground))]">
                <div className="col-span-6">{tr('executable_object')}</div>
                <div className="col-span-2">{tr('size')}</div>
                <div className="col-span-2">{tr('updated')}</div>
                <div className="col-span-2">{tr('action')}</div>
              </div>

              {objectsQuery.isLoading ? (
                <div className="min-h-[280px] p-3 text-sm text-[hsl(var(--muted-foreground))]">{tr('loading')} </div>
              ) : objectsQuery.isError ? (
                <div className="min-h-[280px] p-3 text-sm text-[hsl(var(--muted-foreground))]">{tr('failed_to_load_objects')} </div>
              ) : rows.length === 0 ? (
                <div className="min-h-[280px] p-3 text-sm text-[hsl(var(--muted-foreground))]">{tr('no_task_executable_objects')} </div>
              ) : (
                <div
                  className="min-h-[280px] overflow-y-auto"
                  data-testid="object-picker-scroll-region"
                >
                  {rows.map((object) => (
                    <div
                      key={object.key}
                      className="grid grid-cols-12 items-center gap-2 border-b border-[hsl(var(--border))] px-3 py-2 text-sm last:border-b-0"
                    >
                      <div className="col-span-6 min-w-0">
                        <div className="truncate font-medium">{object.name || object.key}</div>
                        <div className="mt-1 truncate font-mono text-xs text-[hsl(var(--muted-foreground))]">
                          {object.key}
                        </div>
                      </div>
                      <div className="col-span-2 text-xs text-[hsl(var(--muted-foreground))]">
                        {formatObjectSize(object.size)}
                      </div>
                      <div className="col-span-2 text-xs text-[hsl(var(--muted-foreground))]">
                        {formatObjectTs(object.updatedAt)}
                      </div>
                      <div className="col-span-2 flex justify-end">
                        <Button
                          variant="ghost"
                          size="sm"
                          onClick={() => {
                            props.onSelect(object)
                            props.onOpenChange(false)
                          }}
                          data-testid={`object-picker-use-${object.key}`}
                        >{tr('use')} </Button>
                      </div>
                    </div>
                  ))}

                  {objectsQuery.hasNextPage ? (
                    <div className="flex items-center justify-end border-t border-[hsl(var(--border))] bg-[hsl(var(--background))] px-3 py-2">
                      <Button
                        variant="secondary"
                        size="sm"
                        onClick={() => objectsQuery.fetchNextPage()}
                        disabled={objectsQuery.isFetching}
                        data-testid="object-picker-load-more"
                      >{tr('load_more')} </Button>
                    </div>
                  ) : null}
                </div>
              )}
            </div>
          </div>
        </div>
      </DialogContent>
    </Dialog>
  )
}
