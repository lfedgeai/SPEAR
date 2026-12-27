// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { locale, i18n, useTranslation } from '../../i18n'
import { useQuery } from '@tanstack/react-query'
import { Activity, Boxes, FileBox, Globe, Info, ListTodo, Plug, RefreshCw, Server } from 'lucide-react'
import { Link, useSearchParams } from 'react-router-dom'
import { getDashboard } from '@/api/dashboard'
import { Button } from '@spear/web-ui/button'
import { Card } from '@spear/web-ui/card'
import { colors, formatCount, percentage, validCount } from './dashboardModel'
import { HealthChart } from './HealthChart'
import { OverviewDetails } from './OverviewDetails'
import { TerminationRecords } from './TerminationRecords'

/** Global counts come only from the server; failed refreshes retain an explicitly stale snapshot.
 * 全局计数仅来自服务端；刷新失败时明确标记保留的旧快照。 */
export default function DashboardPage() {
  const { t: tr } = useTranslation('dashboard')
  const [params, setParams] = useSearchParams()
  const group = params.get('termination')
  const staleGroup = group === 'stale' ? true : group === 'fresh' ? false : null
  const inspectGroup = (stale: boolean) => ({
    expanded: staleGroup === stale,
    inspect: () => setParams(previous => {
      const next = new URLSearchParams(previous)
      if (staleGroup === stale) next.delete('termination')
      else next.set('termination', stale ? 'stale' : 'fresh')
      return next
    }),
  })
  const query = useQuery({
    queryKey: ['dashboard'], queryFn: ({ signal }) => getDashboard(signal),
    refetchInterval: 15_000, retry: 1,
  })
  const data = query.data
  const instances = data?.instances?.data
  const nodes = data?.nodes?.data
  const builtin = validCount(data?.mcp?.builtin)
  const external = validCount(data?.mcp?.external?.data)
  const mcpTotal = builtin !== null && external !== null ? builtin + external : null
  const metrics = [
    { id: 'instances', title: tr('message_instances'), value: instances?.total, icon: Activity, to: '/tasks', detail: tr('healthy_count', { value: formatCount(instances?.healthy) }), note: tr('message_browse_instances_through_their_tasks') },
    { id: 'nodes', title: tr('metric_nodes'), value: nodes?.total, icon: Server, to: '/nodes', detail: tr('online_count', { value: formatCount(nodes?.online) }) },
    { id: 'projects', title: tr('metric_projects'), value: data?.projects?.data, icon: Boxes, to: '/projects', detail: tr('message_includes_subprojects') },
    { id: 'tasks', title: tr('metric_tasks'), value: data?.tasks?.data, icon: ListTodo, to: '/tasks', detail: tr('message_across_all_projects') },
    { id: 'objects', title: tr('metric_objects'), value: data?.objects?.data, icon: FileBox, to: '/objects', detail: tr('message_spear_objects_only') },
    { id: 'mcp', title: 'MCP', value: mcpTotal, icon: Plug, to: '/mcp', detail: tr('mcp_counts', { builtin: formatCount(builtin), external: formatCount(external) }) },
  ]
  const instanceSegments = instances ? [
    { label: tr('message_healthy'), count: instances.healthy, color: colors.healthy, detail: tr('instance_counts', { running: formatCount(instances.running), idle: formatCount(instances.idle) }) },
    { label: i18n.t('dashboard:message_stale_heartbeat'), count: instances.stale, color: colors.warning },
    { label: tr('message_terminating'), count: instances.terminating, color: colors.terminating, ...inspectGroup(false) },
    { label: tr('stale_terminating'), count: instances.stale_terminating, color: colors.offline, ...inspectGroup(true) },
    { label: i18n.t('dashboard:message_unknown'), count: instances.unknown, color: colors.unknown },
  ] : []
  const nodeSegments = nodes ? [
    { label: i18n.t('dashboard:message_online'), count: nodes.online, color: colors.healthy },
    { label: i18n.t('dashboard:message_offline'), count: nodes.offline, color: colors.offline },
    { label: i18n.t('dashboard:message_maintenance'), count: nodes.maintenance, color: colors.warning },
    { label: i18n.t('dashboard:message_unknown'), count: nodes.unknown, color: colors.unknown },
  ] : []
  const instanceRate = instances && percentage(instances.healthy, instances.total)
  const nodeRate = nodes && percentage(nodes.online, nodes.total)
  const sampledAt = data?.sampled_at_ms
  const partial = data && metrics.some((metric) => validCount(metric.value) === null)

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <p className="mb-2 text-[0.625rem] font-medium tracking-[0.18em] text-[hsl(var(--muted-foreground))]">{tr('workspace_overview')}</p>
          <h1 className="text-2xl font-semibold tracking-tight">{tr('global_overview')}</h1>
          <p className="mt-2 text-sm text-[hsl(var(--muted-foreground))]">{tr('resource_inventory_and_runtime_health_at_a_glance')}</p>
        </div>
        <div className="flex items-center gap-2">
          <span className="flex items-center gap-1.5 text-xs text-[hsl(var(--muted-foreground))]"><Globe className="h-3.5 w-3.5" />{tr('all_projects')}</span>
          <Button variant="secondary" size="sm" disabled={query.isFetching} onClick={() => query.refetch()}>
            <RefreshCw className={`mr-1.5 h-3.5 w-3.5 ${query.isFetching ? 'animate-spin' : ''}`} />{tr('refresh')} </Button>
        </div>
      </div>
      {(query.isError || partial) && (
        <div role="status" className="rounded-md border border-[hsl(var(--warning)/0.3)] bg-[hsl(var(--warning)/0.05)] p-3 text-xs">
          {query.isError
            ? data ? tr('refresh_failed_showing_the_last_successful_snapshot_values_may_be_stale') : tr('dashboard_is_temporarily_unavailable_no_counts_have_been_estimated')
            : tr('some_data_sources_are_unavailable_missing_counts_are_shown_as_a_dash_not_ze')}
        </div>
      )}
      <div className="grid grid-cols-2 gap-3 md:grid-cols-3 xl:grid-cols-6">
        {metrics.map((metric) => (
          <Link key={metric.id} to={metric.to} title={metric.note} className="rounded-[var(--radius)] focus-visible:outline focus-visible:outline-2">
            <Card className="h-full p-4 transition-colors hover:bg-[hsl(var(--accent))]">
              <div className="flex items-center justify-between text-xs text-[hsl(var(--muted-foreground))]"><span>{metric.title}</span><metric.icon className="h-4 w-4" /></div>
              <div className="my-3 text-3xl font-semibold tracking-tight" aria-label={tr('metric_count', { name: metric.title })}>{formatCount(metric.value)}</div>
              <div className="text-[0.625rem] text-[hsl(var(--muted-foreground))]">{query.isPending ? tr('loading') : validCount(metric.value) === null ? tr('temporarily_unavailable') : metric.detail}</div>
            </Card>
          </Link>
        ))}
      </div>
      <section>
        <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
          <h2 className="text-sm font-semibold">{tr('runtime_health')}</h2>
          <span className="text-[0.625rem] text-[hsl(var(--muted-foreground))]">
            {typeof sampledAt === 'number' && sampledAt > 0 ? tr('snapshot', { time: new Date(sampledAt).toLocaleString(locale()) }) : ''}{tr('refreshes_every_15s')} </span>
        </div>
        <div className="grid gap-4 xl:grid-cols-2">
          <HealthChart title={tr('instance_health')} description={tr('current_instances_across_all_projects')}
            total={instances?.total ?? null} segments={instanceSegments} centerLabel={tr('current_instances')}
            summary={instanceRate ? tr('healthy_count', { value: instanceRate }) : null}
            note={tr('healthy_running_or_idle_with_a_valid_heartbeat_terminated_records_are_exclu')}
            to="/tasks" linkLabel={tr('browse_tasks')} loading={query.isPending}>
            {staleGroup !== null && <TerminationRecords key={String(staleGroup)} stale={staleGroup} />}
          </HealthChart>
          <HealthChart title={tr('node_status')} description={tr('registered_compute_nodes')}
            total={nodes?.total ?? null} segments={nodeSegments} centerLabel={tr('registered_nodes')}
            summary={nodeRate ? tr('online_count', { value: nodeRate }) : null}
            note={tr('online_requires_an_online_active_state_and_a_valid_heartbeat_maintenance_an')}
            to="/nodes" linkLabel={tr('view_nodes')} loading={query.isPending} />
        </div>
      </section>
      <OverviewDetails data={data} loading={query.isPending} />
      <p className="flex items-start gap-2 rounded-md border border-dashed border-[hsl(var(--border))] p-3 text-[0.625rem] leading-5 text-[hsl(var(--muted-foreground))]">
        <Info className="mt-1 h-3 w-3 shrink-0" />{tr('projects_include_subprojects_objects_count_spear_objects_only_not_projectfs')} </p>
    </div>
  )
}
