import { useRef, useState } from 'react'
import { deleteExecutionHistory, deleteExecutionHistoryBatch } from '@/api/control'
import type { ExecutionSummary } from '@/api/types'

export type DeletionResult = {
  deleted: string[]
  failed: Array<{ row: ExecutionSummary; message?: string }>
  uncertain: boolean
}

export function canDeleteHistory(status: string) {
  return ['completed', 'failed', 'cancelled', 'timeout'].includes(status.toLowerCase())
}

/** Page-local destructive state; the page remounts this hook when scope changes.
 * 仅属于当前页的删除状态；列表范围变化时页面重新挂载此 hook。 */
export function useExecutionDeletion(rows: ExecutionSummary[], onDeleted: () => Promise<unknown>) {
  const [selectedIds, setSelectedIds] = useState<string[]>([])
  const [removed, setRemoved] = useState<string[]>([])
  const [target, setTarget] = useState<{ rows: ExecutionSummary[]; batch: boolean } | null>(null)
  const [result, setResult] = useState<DeletionResult | null>(null)
  const [busy, setBusy] = useState(false)
  const inFlight = useRef(false)
  const visibleRows = rows.filter(row => !removed.includes(row.execution_id))
  const eligible = visibleRows.filter(row => canDeleteHistory(row.status))
  const selected = eligible.filter(row => selectedIds.includes(row.execution_id))
  const selectedSet = new Set(selected.map(row => row.execution_id))

  function toggle(id: string) {
    if (inFlight.current || !eligible.some(row => row.execution_id === id)) return
    setSelectedIds(selectedSet.has(id) ? selectedIds.filter(value => value !== id) : [...selectedIds, id])
  }

  function requestDelete(targetRows: ExecutionSummary[], batch = true) {
    if (inFlight.current || !targetRows.length) return
    setTarget({ rows: targetRows, batch })
  }

  async function confirm() {
    if (!target || inFlight.current) return
    inFlight.current = true
    setBusy(true)
    let next: DeletionResult
    try {
      const responses = target.batch
        ? (await deleteExecutionHistoryBatch(target.rows.map(row => row.execution_id))).results
        : [await deleteExecutionHistory({ execution_id: target.rows[0].execution_id })]
      next = { deleted: [], failed: [], uncertain: false }
      for (const row of target.rows) {
        const response = responses.find(item => item.execution_id === row.execution_id)
        if (response?.success) next.deleted.push(row.execution_id)
        else next.failed.push({ row, message: response?.message })
      }
    } catch (error) {
      // Transport errors cannot prove that the server did not delete anything.
      // 网络错误不能证明服务端未执行删除；保留全部目标以便幂等重试。
      const message = (error as { message?: string } | null)?.message
      next = { deleted: [], failed: target.rows.map(row => ({ row, message })), uncertain: true }
    }
    setResult(next)
    setRemoved(previous => [...previous, ...next.deleted])
    setSelectedIds(next.failed.map(item => item.row.execution_id))
    setTarget(null)
    try {
      await onDeleted()
    } finally {
      inFlight.current = false
      setBusy(false)
    }
  }

  return {
    rows: visibleRows, eligible, selected, selectedSet, target, result, busy,
    toggle, requestDelete, confirm,
    clear: () => { if (!inFlight.current) setSelectedIds([]) },
    toggleAll: () => {
      if (!inFlight.current) setSelectedIds(selected.length === eligible.length ? [] : eligible.map(row => row.execution_id))
    },
    cancel: () => { if (!inFlight.current) setTarget(null) },
    dismissResult: () => setResult(null),
  }
}
