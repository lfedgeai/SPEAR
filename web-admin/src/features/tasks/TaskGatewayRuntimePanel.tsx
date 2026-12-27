// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { statusLabel, locale, i18n, useTranslation } from '../../i18n'
import { useMemo, useState } from 'react'
import { useInfiniteQuery } from '@tanstack/react-query'
import { Link } from 'react-router-dom'

import {
  getGatewaySessionDetail,
  listGatewaySessions,
  listGatewayTriggers,
} from '@/api/gatewayRuntime'
import type {
  GatewaySessionDetailResponse,
  GatewaySessionSnapshot,
  GatewayTriggerSnapshot,
  ListGatewaySessionsResponse,
  ListGatewayTriggersResponse,
} from '@/api/types'
import { Badge } from '@/components/ui/badge'
import { Button } from '@spear/web-ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@spear/web-ui/card'

function formatMs(ts: number) {
  if (!ts) return '-'
  return new Date(ts).toLocaleString(locale())
}

function badgeVariantForStatus(status: string) {
  const normalized = status.trim().toLowerCase()
  if (normalized === 'open' || normalized === 'submitted') return 'success' as const
  if (normalized === 'failed' || normalized === 'closed') return 'destructive' as const
  return 'secondary' as const
}

function flattenPages<T>(
  pages: Array<{ success?: boolean } & Record<string, unknown>>,
  key: string,
) {
  const rows: T[] = []
  for (const page of pages) {
    const items = page[key]
    if (Array.isArray(items)) {
      rows.push(...(items as T[]))
    }
  }
  return rows
}

function RetentionHint(props: {
  retentionLimited: boolean
  evictedBeforeMs: number
  retentionLimit: number
  noun: string
}) {
  const { t: tr } = useTranslation('tasks')
  if (!props.retentionLimited) return null
  return (
    <div className="rounded-[var(--radius)] border border-[hsl(var(--border))] bg-[hsl(var(--muted))] p-3 text-xs text-[hsl(var(--muted-foreground))]">{tr('recent')} {props.noun} {tr('are_served_from_a_bounded_hot_view_older_records_before')}{' '}
      {formatMs(props.evictedBeforeMs)} {tr('may_already_be_evicted_retention_limit')}{' '}
      {props.retentionLimit}.
    </div>
  )
}

function SessionRow(props: {
  session: GatewaySessionSnapshot
  selected: boolean
  onSelect: (sessionId: string) => void
}) {
  const { t: tr } = useTranslation('tasks')
  const { session } = props
  return (
    <div className="rounded-[var(--radius)] border border-[hsl(var(--border))] p-3">
      <div className="flex items-start justify-between gap-3">
        <div className="space-y-1">
          <div className="font-mono text-xs">{session.session_id}</div>
          <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('endpoint_597')} {session.endpoint || '-'} {tr('source')} {session.source}
          </div>
          <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('created')} {formatMs(session.created_at_ms)} {tr('updated')} {formatMs(session.updated_at_ms)}
          </div>
          {session.failure_class ? (
            <div className="text-xs text-[hsl(var(--destructive))]">{tr('failure_class_601')} {session.failure_class}
            </div>
          ) : null}
          {session.close_reason ? (
            <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('close')} {session.close_code}: {session.close_reason}
            </div>
          ) : null}
        </div>
        <div className="flex flex-col items-end gap-2">
          <Badge variant={badgeVariantForStatus(session.status)}>{statusLabel(session.status)}</Badge>
          <Button variant={props.selected ? 'default' : 'secondary'} onClick={() => props.onSelect(session.session_id)}>
            {props.selected ? tr('inspecting') : tr('inspect')}
          </Button>
        </div>
      </div>
    </div>
  )
}

function TriggerRow(props: { trigger: GatewayTriggerSnapshot }) {
  const { t: tr } = useTranslation('tasks')
  const { trigger } = props
  return (
    <div className="rounded-[var(--radius)] border border-[hsl(var(--border))] p-3">
      <div className="flex items-start justify-between gap-3">
        <div className="space-y-1">
          <div className="font-mono text-xs">{trigger.trigger_id}</div>
          <div className="text-xs text-[hsl(var(--muted-foreground))]">
            {trigger.source} · {trigger.call_kind} {tr('function')} {trigger.function_name || '-'}
          </div>
          <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('created')} {formatMs(trigger.created_at_ms)} {tr('updated')} {formatMs(trigger.updated_at_ms)}
          </div>
          {trigger.requires_bootstrapped_instance ? (
            <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('requires_bootstrapped_instance')} </div>
          ) : null}
          {trigger.failure_class ? (
            <div className="text-xs text-[hsl(var(--destructive))]">{tr('failure_class_601')} {trigger.failure_class}
            </div>
          ) : null}
          {trigger.error_message ? (
            <div className="text-xs text-[hsl(var(--destructive))]">{trigger.error_message}</div>
          ) : null}
        </div>
        <div className="flex flex-col items-end gap-2">
          <Badge variant={badgeVariantForStatus(trigger.status)}>{statusLabel(trigger.status)}</Badge>
          {trigger.execution_id ? (
            <Link
              to={`/executions/${encodeURIComponent(trigger.execution_id)}`}
              className="font-mono text-xs text-[hsl(var(--primary))] hover:underline"
            >
              {trigger.execution_id}
            </Link>
          ) : (
            <span className="text-xs text-[hsl(var(--muted-foreground))]">{tr('no_execution')}</span>
          )}
        </div>
      </div>
    </div>
  )
}

/**
 * Task-scoped gateway runtime inspection panel.
 * Task 维度的 gateway runtime 观测面板。
 */
export function TaskGatewayRuntimePanel(props: { taskId: string; endpoint?: string }) {
  const { t: tr } = useTranslation('tasks')
  const [selectedSessionId, setSelectedSessionId] = useState('')

  const sessionsQuery = useInfiniteQuery<ListGatewaySessionsResponse>({
    queryKey: ['gateway-sessions', props.taskId, props.endpoint],
    queryFn: ({ pageParam }) =>
      listGatewaySessions({
        task_id: props.taskId,
        endpoint: props.endpoint,
        limit: 10,
        page_token: pageParam ? String(pageParam) : undefined,
      }),
    enabled: !!props.taskId,
    initialPageParam: '',
    getNextPageParam: (lastPage) => (lastPage.has_more ? lastPage.next_page_token : undefined),
  })

  const triggersQuery = useInfiniteQuery<ListGatewayTriggersResponse>({
    queryKey: ['gateway-triggers', props.taskId],
    queryFn: ({ pageParam }) =>
      listGatewayTriggers({
        task_id: props.taskId,
        limit: 10,
        page_token: pageParam ? String(pageParam) : undefined,
      }),
    enabled: !!props.taskId,
    initialPageParam: '',
    getNextPageParam: (lastPage) => (lastPage.has_more ? lastPage.next_page_token : undefined),
  })

  const sessionDetailQuery = useInfiniteQuery<GatewaySessionDetailResponse>({
    queryKey: ['gateway-session-detail', props.taskId, selectedSessionId],
    queryFn: ({ pageParam }) =>
      getGatewaySessionDetail({
        task_id: props.taskId,
        session_id: selectedSessionId,
        trigger_limit: 10,
        trigger_page_token: pageParam ? String(pageParam) : undefined,
      }),
    enabled: !!props.taskId && !!selectedSessionId,
    initialPageParam: '',
    getNextPageParam: (lastPage) => (lastPage.has_more ? lastPage.next_page_token : undefined),
  })

  const sessions = useMemo(
    () =>
      flattenPages<GatewaySessionSnapshot>(
        (sessionsQuery.data?.pages || []) as Array<Record<string, unknown>>,
        'sessions',
      ),
    [sessionsQuery.data],
  )
  const triggers = useMemo(
    () =>
      flattenPages<GatewayTriggerSnapshot>(
        (triggersQuery.data?.pages || []) as Array<Record<string, unknown>>,
        'triggers',
      ),
    [triggersQuery.data],
  )
  const relatedTriggers = useMemo(
    () =>
      flattenPages<GatewayTriggerSnapshot>(
        (sessionDetailQuery.data?.pages || []) as Array<Record<string, unknown>>,
        'triggers',
      ),
    [sessionDetailQuery.data],
  )
  const selectedSession = sessionDetailQuery.data?.pages[0]?.session

  return (
    <div className="grid gap-4 xl:grid-cols-2">
      <Card>
        <CardHeader className="flex flex-row items-center justify-between">
          <CardTitle>{tr('gateway_sessions')}</CardTitle>
          <Button variant="secondary" onClick={() => sessionsQuery.refetch()}>{tr('refresh')} </Button>
        </CardHeader>
        <CardContent className="space-y-3">
          <RetentionHint
            retentionLimited={Boolean(sessionsQuery.data?.pages.some((page) => page.retention_limited))}
            evictedBeforeMs={sessionsQuery.data?.pages[0]?.evicted_before_created_at_ms || 0}
            retentionLimit={sessionsQuery.data?.pages[0]?.retention_limit || 0}
            noun="sessions"
          />
          {!sessionsQuery.data ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">
              {sessionsQuery.isLoading ? tr('loading') : tr('no_data')}
            </div>
          ) : sessions.length === 0 ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('no_gateway_sessions_have_been_captured_for_this_task_yet')} </div>
          ) : (
            sessions.map((session) => (
              <SessionRow
                key={session.session_id}
                session={session}
                selected={selectedSessionId === session.session_id}
                onSelect={setSelectedSessionId}
              />
            ))
          )}
          {sessionsQuery.hasNextPage ? (
            <Button
              variant="secondary"
              onClick={() => sessionsQuery.fetchNextPage()}
              disabled={sessionsQuery.isFetchingNextPage}
            >
              {sessionsQuery.isFetchingNextPage ? tr('loading') : tr('load_more_sessions')}
            </Button>
          ) : null}
        </CardContent>
      </Card>

      <Card>
        <CardHeader className="flex flex-row items-center justify-between">
          <CardTitle>{tr('recent_triggers')}</CardTitle>
          <Button variant="secondary" onClick={() => triggersQuery.refetch()}>{tr('refresh')} </Button>
        </CardHeader>
        <CardContent className="space-y-3">
          <RetentionHint
            retentionLimited={Boolean(triggersQuery.data?.pages.some((page) => page.retention_limited))}
            evictedBeforeMs={triggersQuery.data?.pages[0]?.evicted_before_created_at_ms || 0}
            retentionLimit={triggersQuery.data?.pages[0]?.retention_limit || 0}
            noun="triggers"
          />
          {!triggersQuery.data ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">
              {triggersQuery.isLoading ? tr('loading') : tr('no_data')}
            </div>
          ) : triggers.length === 0 ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('no_gateway_triggers_have_been_recorded_for_this_task_yet')} </div>
          ) : (
            triggers.map((trigger) => <TriggerRow key={trigger.trigger_id} trigger={trigger} />)
          )}
          {triggersQuery.hasNextPage ? (
            <Button
              variant="secondary"
              onClick={() => triggersQuery.fetchNextPage()}
              disabled={triggersQuery.isFetchingNextPage}
            >
              {triggersQuery.isFetchingNextPage ? tr('loading') : tr('load_more_triggers')}
            </Button>
          ) : null}
        </CardContent>
      </Card>

      <Card className="xl:col-span-2">
        <CardHeader className="flex flex-row items-center justify-between">
          <CardTitle>{tr('selected_session_detail')}</CardTitle>
          {selectedSession ? (
            <Badge variant={badgeVariantForStatus(selectedSession.status)}>{selectedSession.status}</Badge>
          ) : null}
        </CardHeader>
        <CardContent className="space-y-3">
          {!selectedSessionId ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('select_one_session_to_inspect_its_related_trigger_outcomes')} </div>
          ) : sessionDetailQuery.isLoading && !sessionDetailQuery.data ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('loading')}</div>
          ) : !selectedSession ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('failed_to_load_the_selected_session_detail')} </div>
          ) : (
            <>
              <RetentionHint
                retentionLimited={Boolean(
                  sessionDetailQuery.data?.pages.some((page) => page.retention_limited),
                )}
                evictedBeforeMs={sessionDetailQuery.data?.pages[0]?.evicted_before_created_at_ms || 0}
                retentionLimit={sessionDetailQuery.data?.pages[0]?.retention_limit || 0}
                noun={i18n.t('tasks:message_session_triggers')}
              />
              <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('session')}</div>
                  <div className="font-mono text-xs">{selectedSession.session_id}</div>
                </div>
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('endpoint')}</div>
                  <div className="font-mono text-xs">{selectedSession.endpoint || '-'}</div>
                </div>
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('failure_class')}</div>
                  <div className="text-sm">{selectedSession.failure_class || '-'}</div>
                </div>
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('disconnected')}</div>
                  <div className="text-sm">{formatMs(selectedSession.disconnected_at_ms)}</div>
                </div>
              </div>
              {relatedTriggers.length === 0 ? (
                <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('no_related_triggers_for_this_session')} </div>
              ) : (
                relatedTriggers.map((trigger) => (
                  <TriggerRow key={`${selectedSession.session_id}-${trigger.trigger_id}`} trigger={trigger} />
                ))
              )}
              {sessionDetailQuery.hasNextPage ? (
                <Button
                  variant="secondary"
                  onClick={() => sessionDetailQuery.fetchNextPage()}
                  disabled={sessionDetailQuery.isFetchingNextPage}
                >
                  {sessionDetailQuery.isFetchingNextPage ? tr('loading') : tr('load_more_related_triggers')}
                </Button>
              ) : null}
            </>
          )}
        </CardContent>
      </Card>
    </div>
  )
}
