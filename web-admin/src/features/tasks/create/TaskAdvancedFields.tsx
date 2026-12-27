// Advanced scheduling and runtime overrides / 高级调度与运行参数。
import { useState } from 'react'
import { i18n, useTranslation } from '@/i18n'
import { Button } from '@spear/web-ui/button'
import { Input } from '@spear/web-ui/input'
import { CreateTaskField, CreateTaskSection } from './TaskFormLayout'
import type { TaskDraft } from './useTaskDraft'
import { buildTaskAdvancedSummary } from '../taskTemplateStrategies'

export function TaskAdvancedFields({ draft, initiallyOpen }: { draft: TaskDraft; initiallyOpen: boolean }) {
  const { form, setForm, endpointOk, changeEndpoint } = draft
  const { t: tr } = useTranslation('tasks')
  const [advancedOpen, setAdvancedOpen] = useState(initiallyOpen)
  const advancedSummary = buildTaskAdvancedSummary(form)
  return (
    <CreateTaskSection
      title={tr('advanced')}
      description={
        advancedOpen
          ? tr('override_the_generated_endpoint_tune_scheduling_and_add_optional_runtime_pa')
          : advancedSummary
      }
      actions={
        <Button
          variant="secondary"
          size="sm"
          onClick={() => setAdvancedOpen((value) => !value)}
          data-testid="task-advanced-toggle"
        >
          {advancedOpen ? tr('hide_advanced') : tr('show_advanced')}
        </Button>
      }
    >
      {advancedOpen ? (
        <div className="grid grid-cols-2 gap-3" data-testid="task-advanced-content">
          <CreateTaskField
            label={tr('endpoint')}
            className="col-span-2"
            hint={i18n.t('tasks:message_must_match_a_za_z0_9')}
          >
            <Input
              placeholder={tr('endpoint_e_g_echo_01')}
              value={form.endpoint}
              onChange={e => changeEndpoint(e.target.value)}
            />
            {form.endpoint && !endpointOk ? (
              <div className="mt-1 text-xs text-[hsl(var(--destructive))]">{tr('endpoint_must_match_a_za_z0_9')} </div>
            ) : null}
          </CreateTaskField>
          <CreateTaskField label={tr('version')}>
            <Input
              placeholder={tr('version')}
              value={form.version}
              onChange={(e) => setForm((f) => ({ ...f, version: e.target.value }))}
            />
          </CreateTaskField>
          <CreateTaskField label={tr('priority')}>
            <select
              className="h-9 w-full rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--background))] px-3 text-sm"
              value={form.priority}
              onChange={(e) => setForm((f) => ({ ...f, priority: e.target.value }))}
            >
              <option value="low">{tr('low')}</option>
              <option value="normal">{tr('normal')}</option>
              <option value="high">{tr('high')}</option>
              <option value="urgent">{tr('urgent')}</option>
            </select>
          </CreateTaskField>
          <CreateTaskField label={tr('desired_replicas_668')}>
            <Input
              type="number"
              min={1}
              placeholder={tr('desired_replicas')}
              value={form.desired_replicas}
              onChange={(e) =>
                setForm((f) => ({ ...f, desired_replicas: e.target.value }))
              }
            />
          </CreateTaskField>
          <CreateTaskField label={tr('scheduling_strategy')}>
            <select
              className="h-9 w-full rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--background))] px-3 text-sm"
              value={form.scheduling_strategy}
              onChange={(e) =>
                setForm((f) => ({ ...f, scheduling_strategy: e.target.value }))
              }
              aria-label={tr('scheduling_strategy_670')}
            >
              <option value="spread">{tr('spread')}</option>
            </select>
          </CreateTaskField>
          <CreateTaskField label={tr('capabilities')} className="col-span-2" hint={i18n.t('tasks:message_comma_separated')}>
            <Input
              placeholder={tr('capabilities_comma_separated')}
              value={form.capabilities}
              onChange={(e) =>
                setForm((f) => ({ ...f, capabilities: e.target.value }))
              }
            />
          </CreateTaskField>
          {form.executable_type !== 'no-executable' ? (
            <>
              <CreateTaskField
                label={tr('executable_name')}
                className="col-span-2"
                hint={i18n.t('tasks:message_optional')}
              >
                <Input
                  placeholder={tr('executable_name_optional')}
                  value={form.executable_name}
                  onChange={(e) =>
                    setForm((f) => ({ ...f, executable_name: e.target.value }))
                  }
                />
              </CreateTaskField>
              <CreateTaskField
                label={tr('checksum_sha_256')}
                className="col-span-2"
                hint={i18n.t('tasks:message_optional')}
              >
                <Input
                  placeholder={tr('checksum_sha256_optional')}
                  value={form.checksum}
                  onChange={(e) => setForm((f) => ({ ...f, checksum: e.target.value }))}
                />
              </CreateTaskField>
              <CreateTaskField
                label={tr('arguments')}
                className="col-span-2"
                hint={i18n.t('tasks:message_comma_separated')}
              >
                <Input
                  placeholder={tr('args_comma_separated')}
                  value={form.args}
                  onChange={(e) => setForm((f) => ({ ...f, args: e.target.value }))}
                />
              </CreateTaskField>
              <CreateTaskField
                label={tr('environment_variables')}
                className="col-span-2"
                hint={i18n.t('tasks:message_one_key_value_pair_per_line')}
              >
                <textarea
                  className="h-24 w-full resize-none rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--background))] px-3 py-2 text-sm"
                  placeholder={tr('env_key_value_per_line')}
                  value={form.env}
                  onChange={(e) => setForm((f) => ({ ...f, env: e.target.value }))}
                />
              </CreateTaskField>
            </>
          ) : null}
        </div>
      ) : null}
    </CreateTaskSection>
  )
}
