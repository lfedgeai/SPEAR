// Keep asynchronous results attached to their request, not the visible conversation.
// 将异步结果绑定到请求身份，避免切换对话后显示旧数据。
import { useEffect, useMemo, useState } from 'react'
import {
  fetchTaskRuntimeSummary, fetchTaskSessionDetail,
  type TaskRuntimeSummary, type GatewaySessionDetailResponse,
} from '../api/spearApi'

type Result<T> = { request: object; data: T | null; error: string }
const errorText = (error: unknown) => String(error instanceof Error ? error.message : error)

export function useInspectorRuntime(taskId: string, endpoint: string, status: string) {
  const request = useMemo(() => ({ taskId, endpoint, status }), [taskId, endpoint, status])
  const [summary, setSummary] = useState<Result<TaskRuntimeSummary> | null>(null)
  const [selection, setSelection] = useState({ taskId: '', endpoint: '', sessionId: '' })
  const [detail, setDetail] = useState<Result<GatewaySessionDetailResponse> | null>(null)
  const currentSummary = summary?.request === request ? summary : null
  const runtimeSummary = currentSummary?.data ?? null
  const sessions = runtimeSummary?.sessions.sessions
  const selectedSessionId =
    selection.taskId === taskId && selection.endpoint === endpoint &&
    sessions?.some(session => session.session_id === selection.sessionId)
      ? selection.sessionId : sessions?.[0]?.session_id ?? ''
  const detailRequest = useMemo(
    () => ({ taskId, selectedSessionId, request }),
    [taskId, selectedSessionId, request],
  )
  const currentDetail = detail?.request === detailRequest ? detail : null

  useEffect(() => {
    if (!request.taskId) return
    let cancelled = false
    void fetchTaskRuntimeSummary(request.taskId, request.endpoint).then(
      data => { if (!cancelled) setSummary({ request, data, error: '' }) },
      error => { if (!cancelled) setSummary({ request, data: null, error: errorText(error) }) },
    )
    return () => { cancelled = true }
  }, [request])

  useEffect(() => {
    if (!detailRequest.taskId || !detailRequest.selectedSessionId) return
    let cancelled = false
    void fetchTaskSessionDetail(detailRequest.taskId, detailRequest.selectedSessionId).then(
      data => { if (!cancelled) setDetail({ request: detailRequest, data, error: '' }) },
      error => { if (!cancelled) setDetail({ request: detailRequest, data: null, error: errorText(error) }) },
    )
    return () => { cancelled = true }
  }, [detailRequest])

  return {
    runtimeSummary,
    runtimeLoading: !!taskId && !currentSummary,
    runtimeError: currentSummary?.error ?? '',
    selectedSessionId,
    setSelectedSessionId: (sessionId: string) => setSelection({ taskId, endpoint, sessionId }),
    sessionDetail: currentDetail?.data ?? null,
    sessionDetailLoading: !!selectedSessionId && !currentDetail,
    sessionDetailError: currentDetail?.error ?? '',
  }
}
