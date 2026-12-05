import { Button } from '@/components/ui/button'

type ListPaginationProps = {
  page: number
  pageSize: number
  currentCount: number
  totalCount?: number
  hasNextPage?: boolean
  loading?: boolean
  pageSizeOptions?: number[]
  itemLabel?: string
  onPageChange: (page: number) => void
  onPageSizeChange: (pageSize: number) => void
}

/**
 * Shared list pagination footer for both offset and cursor based pages.
 * 供 offset 与 cursor 两类列表共用的分页底栏。
 */
export function ListPagination(props: ListPaginationProps) {
  const pageSizeOptions = props.pageSizeOptions ?? [10, 20, 50, 100]
  const hasKnownTotal = typeof props.totalCount === 'number'
  const rangeStart = props.currentCount === 0 ? 0 : (props.page - 1) * props.pageSize + 1
  const rangeEnd = (props.page - 1) * props.pageSize + props.currentCount
  const canGoPrev = props.page > 1 && !props.loading
  const canGoNext = hasKnownTotal
    ? rangeEnd < (props.totalCount ?? 0) && !props.loading
    : !!props.hasNextPage && !props.loading
  const itemLabel = props.itemLabel ?? 'items'

  return (
    <div className="mt-3 flex flex-col gap-3 text-sm md:flex-row md:items-center md:justify-between">
      <div className="text-[hsl(var(--muted-foreground))]">
        {hasKnownTotal ? (
          <>
            Showing {rangeStart}-{rangeEnd} of {props.totalCount} {itemLabel}
          </>
        ) : (
          <>
            Page {props.page}, showing {props.currentCount} {itemLabel}
          </>
        )}
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <select
          className="h-9 rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--background))] px-3 text-sm"
          value={String(props.pageSize)}
          onChange={(event) => {
            props.onPageSizeChange(Number(event.target.value))
          }}
          aria-label="Page size"
        >
          {pageSizeOptions.map((value) => (
            <option key={value} value={String(value)}>
              {value} / page
            </option>
          ))}
        </select>
        <Button
          variant="secondary"
          size="sm"
          disabled={!canGoPrev}
          onClick={() => props.onPageChange(Math.max(1, props.page - 1))}
        >
          Previous
        </Button>
        <div className="min-w-16 text-center text-[hsl(var(--muted-foreground))]">
          Page {props.page}
        </div>
        <Button
          variant="secondary"
          size="sm"
          disabled={!canGoNext}
          onClick={() => props.onPageChange(props.page + 1)}
        >
          Next
        </Button>
      </div>
    </div>
  )
}
