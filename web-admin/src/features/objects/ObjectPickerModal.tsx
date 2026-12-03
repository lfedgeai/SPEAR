import { useMemo, useState } from 'react'
import { useInfiniteQuery } from '@tanstack/react-query'

import { listObjects } from '@/api/objects'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogHeader } from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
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
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (lastPage) => lastPage.nextPageToken,
  })

  const rows = useMemo(
    () => objectsQuery.data?.pages.flatMap((page) => page.items) ?? [],
    [objectsQuery.data],
  )

  return (
    <Dialog open={props.open} onOpenChange={props.onOpenChange}>
      <DialogContent>
        <DialogHeader
          title="Choose object"
          description="Pick an object compatible with the current task executable type."
        />

        <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-hidden">
          <Input
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Filter by object key or name"
            data-testid="object-picker-filter"
          />

          <div className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-[var(--radius)] border border-[hsl(var(--border))] bg-[hsl(var(--background))]">
            <div className="grid grid-cols-12 border-b border-[hsl(var(--border))] bg-[hsl(var(--muted))] px-3 py-2 text-xs font-medium text-[hsl(var(--muted-foreground))]">
              <div className="col-span-6">Executable Object</div>
              <div className="col-span-2">Size</div>
              <div className="col-span-2">Updated</div>
              <div className="col-span-2">Action</div>
            </div>

            {objectsQuery.isLoading ? (
              <div className="min-h-[280px] p-3 text-sm text-[hsl(var(--muted-foreground))]">
                Loading…
              </div>
            ) : objectsQuery.isError ? (
              <div className="min-h-[280px] p-3 text-sm text-[hsl(var(--muted-foreground))]">
                Failed to load objects
              </div>
            ) : rows.length === 0 ? (
              <div className="min-h-[280px] p-3 text-sm text-[hsl(var(--muted-foreground))]">
                No task-executable objects
              </div>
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
                      >
                        Use
                      </Button>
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
                    >
                      Load more
                    </Button>
                  </div>
                ) : null}
              </div>
            )}
          </div>
        </div>
      </DialogContent>
    </Dialog>
  )
}
