// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { i18n, useTranslation } from '../../i18n'
/** Actionable observations and catalog inventory, never inferred health.
 * 可操作的状态观察与目录统计，不推测健康状态。 */
import { Activity, ArrowRight, CircleHelp, Info, Server } from 'lucide-react'
import { Link } from 'react-router-dom'
import type { DashboardSnapshot } from '@/api/dashboard'
import { Card } from '@spear/web-ui/card'
import { colors, formatCount, validCount } from './dashboardModel'

export function OverviewDetails({ data, loading }: { data?: DashboardSnapshot; loading: boolean }) {
  const { t: tr } = useTranslation('dashboard')
  const instances = data?.instances?.data
  const nodes = data?.nodes?.data
  const builtin = validCount(data?.mcp?.builtin)
  const external = validCount(data?.mcp?.external?.data)
  const total = builtin !== null && external !== null ? builtin + external : null
  const checks = [
    { label: tr('stale_terminating'), count: instances?.stale_terminating, icon: Activity, to: '?termination=stale', action: tr('inspect_records'), color: colors.offline },
    { label: i18n.t('dashboard:message_instances_with_stale_heartbeats'), count: instances?.stale, icon: Activity, to: '/tasks', action: i18n.t('dashboard:message_inspect_tasks'), color: colors.warning },
    { label: i18n.t('dashboard:message_offline_nodes'), count: nodes?.offline, icon: Server, to: '/nodes', action: i18n.t('dashboard:message_inspect_nodes'), color: colors.offline },
    { label: i18n.t('dashboard:message_instances_with_unknown_status'), count: instances?.unknown, icon: CircleHelp, to: '/tasks', action: i18n.t('dashboard:message_inspect_tasks'), color: colors.unknown },
    { label: i18n.t('dashboard:message_nodes_with_unknown_status'), count: nodes?.unknown, icon: CircleHelp, to: '/nodes', action: i18n.t('dashboard:message_inspect_nodes'), color: colors.unknown },
  ]
  const issues = checks.filter((check) => validCount(check.count) !== null && check.count! > 0)
  const complete = checks.every((check) => validCount(check.count) !== null)

  return (
    <div className="grid gap-4 lg:grid-cols-2">
      <Card className="p-5">
        <div className="flex items-start justify-between gap-3">
          <div><h2 className="text-sm font-semibold">{tr('needs_attention')}</h2><p className="mt-1 text-xs text-[hsl(var(--muted-foreground))]">{tr('observations_from_the_current_snapshot')}</p></div>
          {issues.length > 0 && <span className="rounded bg-[hsl(var(--warning)/0.1)] px-2 py-1 text-[0.625rem] text-[hsl(var(--warning))]">{issues.length} {tr('categories')}</span>}
        </div>
        {issues.map((issue) => (
          <Link key={issue.label} to={issue.to} className="mt-3 flex items-center gap-3 rounded-md border border-[hsl(var(--border))] p-3 hover:bg-[hsl(var(--accent))]">
            <issue.icon className="h-4 w-4 shrink-0" style={{ color: issue.color }} />
            <div className="flex-1"><div className="text-xs font-medium">{issue.label}</div><div className="mt-1 text-[0.625rem] text-[hsl(var(--muted-foreground))]">{issue.action}</div></div>
            <span className="text-sm font-semibold">{formatCount(issue.count)}</span><ArrowRight className="h-3 w-3 text-[hsl(var(--muted-foreground))]" />
          </Link>
        ))}
        {(issues.length === 0 || !complete) && (
          <p className="mt-6 text-xs leading-5 text-[hsl(var(--muted-foreground))]">
            {loading ? tr('loading_runtime_observations') : !complete
              ? tr('some_runtime_checks_are_unavailable_missing_data_is_not_treated_as_healthy')
              : tr('no_attention_items_in_the_current_snapshot')}
          </p>
        )}
      </Card>
      <Card className="p-5">
        <div className="flex items-start justify-between gap-3">
          <div><h2 className="text-sm font-semibold">{tr('mcp_capability_catalog')}</h2><p className="mt-1 text-xs text-[hsl(var(--muted-foreground))]">{tr('built_in_capabilities_and_external_integrations')}</p></div>
          <Link to="/mcp" className="flex shrink-0 items-center gap-1 text-xs text-[hsl(var(--muted-foreground))] hover:underline">{tr('open_catalog')}<ArrowRight className="h-3 w-3" /></Link>
        </div>
        <div className="my-6 flex items-center gap-6">
          <div className="border-r border-[hsl(var(--border))] pr-6">
            <div className="text-3xl font-semibold">{formatCount(total)}</div>
            <div className="mt-1 text-[0.625rem] text-[hsl(var(--muted-foreground))]">{tr('total_entries')}</div>
          </div>
          <div className="flex-1 space-y-3 text-xs">
            {total !== null && total > 0 && (
              <div className="flex h-2 overflow-hidden rounded bg-[hsl(var(--muted))]" aria-hidden="true">
                <span style={{ width: `${builtin! / total * 100}%`, background: colors.builtin }} />
                <span className="flex-1" style={{ background: colors.external }} />
              </div>
            )}
            <div className="flex justify-between gap-2"><span>{tr('built_in_capabilities')}</span><strong>{formatCount(builtin)}</strong></div>
            <div className="flex justify-between gap-2"><span>{tr('external_mcp_servers')}</span><strong>{formatCount(external)}</strong></div>
          </div>
        </div>
        {external === null && <p className="mb-3 text-xs text-[hsl(var(--muted-foreground))]">{loading ? tr('loading_catalog') : tr('external_catalog_unavailable_total_is_unknown')}</p>}
        <p className="flex gap-2 border-t border-[hsl(var(--border))] pt-3 text-[0.625rem] leading-4 text-[hsl(var(--muted-foreground))]">
          <Info className="mt-0.5 h-3 w-3 shrink-0" />{tr('counts_describe_configuration_not_connectivity_core_is_included_tool_access')} </p>
      </Card>
    </div>
  )
}
