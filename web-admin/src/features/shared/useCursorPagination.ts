import { useMemo, useState } from 'react'

/**
 * Minimal cursor pagination state shared by admin list pages.
 * 供管理端列表页复用的最小 cursor 分页状态。
 */
export function useCursorPagination(defaultPageSize = 20) {
  const [page, setPage] = useState(1)
  const [pageSize, setPageSizeState] = useState(defaultPageSize)
  const [pageTokens, setPageTokens] = useState<Array<string | undefined>>([undefined])

  const pageToken = useMemo(() => pageTokens[page - 1], [page, pageTokens])

  function reset(nextPageSize?: number) {
    if (typeof nextPageSize === 'number') {
      setPageSizeState(nextPageSize)
    }
    setPage(1)
    setPageTokens([undefined])
  }

  function goPrev() {
    setPage((current) => Math.max(1, current - 1))
  }

  function goNext(nextPageToken?: string) {
    if (!nextPageToken) return
    setPageTokens((current) => {
      const next = current.slice(0, page)
      next[page] = nextPageToken
      return next
    })
    setPage((current) => current + 1)
  }

  function setPageSize(nextPageSize: number) {
    reset(nextPageSize)
  }

  return {
    page,
    pageSize,
    pageToken,
    reset,
    goPrev,
    goNext,
    setPageSize,
  }
}
