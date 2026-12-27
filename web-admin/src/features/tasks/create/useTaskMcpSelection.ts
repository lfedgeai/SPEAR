// Keep catalog defaults live until the user overrides them / 用户明确选择前跟随目录默认值。
import { useMemo, useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { listMcpServers } from '@/api/mcp'

export function useTaskMcpSelection() {
  const mcpServersQuery = useQuery({
    queryKey: ['mcp-servers-for-task'],
    queryFn: () => listMcpServers(),
    staleTime: 10_000,
  })
  const mcpServers = useMemo(() => {
    if (!mcpServersQuery.data?.success) return []
    return mcpServersQuery.data.servers ?? []
  }, [mcpServersQuery.data])
  // Null inherits catalog defaults; an empty set is an intentional user choice.
  // null 继承目录默认值；空集合表示用户明确取消选择。
  const [mcpAllowedOverride, setMcpAllowed] = useState<Set<string> | null>(null)
  const [mcpDefaultOverride, setMcpDefaultEnabled] = useState<Set<string> | null>(null)
  const catalogDefaults = useMemo(
    () => new Set(mcpServers.filter((server) => server.is_enabled_by_default).map((server) => server.server_id)),
    [mcpServers],
  )
  const mcpAllowed = mcpAllowedOverride ?? catalogDefaults
  const mcpDefaultEnabled = mcpDefaultOverride ?? catalogDefaults
  function reset() {
    setMcpAllowed(null)
    setMcpDefaultEnabled(null)
  }
  return { mcpServersQuery, mcpServers, mcpAllowed, mcpDefaultEnabled, setMcpAllowed, setMcpDefaultEnabled, reset }
}

export type TaskMcpSelection = ReturnType<typeof useTaskMcpSelection>
