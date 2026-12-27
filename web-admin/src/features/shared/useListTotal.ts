import { useQuery, type QueryKey } from '@tanstack/react-query'

/** Cache an unfiltered count within the resource's existing query family.
 * 在资源现有查询族中缓存未筛选总数，沿用资源失效通知。 */
export function useListTotal(queryKey: QueryKey, loadTotal: () => Promise<number | undefined>, enabled = true) {
  return useQuery({
    queryKey: [...queryKey, 'summary'],
    // React Query requires a defined result; missing counts are not zero.
    // React Query 要求返回值非 undefined；缺失计数不能当作零。
    queryFn: async () => (await loadTotal()) ?? null,
    enabled,
    staleTime: 15_000,
    refetchInterval: 15_000,
    retry: 1,
  })
}
