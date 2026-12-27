// Executable type, source and object picker / 可执行类型、来源与对象选择。
import { useState } from 'react'
import { Button } from '@spear/web-ui/button'
import { Input } from '@spear/web-ui/input'
import { i18n, useTranslation } from '@/i18n'
import { CreateTaskField, CreateTaskSection } from './TaskFormLayout'
import ObjectPickerModal from '@/features/objects/ObjectPickerModal'
import { schemePrefix, type TaskCreateFormState } from '../taskTemplateStrategies'
import { resolveTaskTemplateByExecutableType, TASK_TEMPLATES, type TaskUriScheme } from '../taskTemplates'
import type { TaskDraft } from './useTaskDraft'

export function TaskExecutableFields({ form, setForm, scheme, setScheme }: TaskDraft) {
  const { t: tr } = useTranslation('tasks')
  const [pickerOpen, setPickerOpen] = useState(false)
  const activeTaskTemplate = resolveTaskTemplateByExecutableType(form.executable_type)
  return <>
    <CreateTaskSection
      title={tr('executable')}
      description={tr(`templates.${activeTaskTemplate.id}.summary`)}
    >
      <div className="grid grid-cols-2 gap-3">
        <CreateTaskField
          label={tr('executable_type')}
          className="col-span-2"
          hint={tr(`templates.${activeTaskTemplate.id}.setup_hint`)}
        >
          <select
            className="h-9 w-full rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--background))] px-3 text-sm"
            value={form.executable_type}
            onChange={(e) => {
              const nextType = e.target.value as TaskCreateFormState['executable_type']
              setForm((f) => ({
                ...f,
                executable_type: nextType,
                executable_object_key:
                  nextType === 'no-executable' ? '' : f.executable_object_key,
                executable_uri:
                  nextType === 'no-executable'
                    ? ''
                    : scheme === 'object'
                      ? ''
                      : f.executable_uri || schemePrefix(scheme),
              }))
              setPickerOpen(false)
            }}
            data-testid="task-executable-type"
            aria-label={tr('executable_type')}
          >
            {TASK_TEMPLATES.map((template) => (
              <option key={template.id} value={template.executable_type}>
                {template.executable_type}
              </option>
            ))}
          </select>
        </CreateTaskField>

        {form.executable_type !== 'no-executable' ? (
          <>
            <div className="col-span-2 grid grid-cols-3 gap-2">
              <CreateTaskField label={tr('executable_source')}>
                <select
                  className="h-9 w-full rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--background))] px-3 text-sm"
                  value={scheme}
                  onChange={(e) => {
                    const next = e.target.value as TaskUriScheme
                    setScheme(next)
                    setForm((f) => {
                      const nextPrefix = schemePrefix(next)
                      const knownPrefixes = [
                        schemePrefix('https'),
                        schemePrefix('s3'),
                        schemePrefix('minio'),
                      ]
                      if (next === 'object') {
                        return { ...f, executable_uri: '' }
                      }
                      if (!f.executable_uri || knownPrefixes.includes(f.executable_uri)) {
                        return { ...f, executable_uri: nextPrefix }
                      }
                      return f
                    })
                    setPickerOpen(false)
                  }}
                  data-testid="task-uri-scheme"
                  aria-label={tr('scheme')}
                >
                  {activeTaskTemplate.source_options.map((option) => (
                    <option key={option} value={option}>
                      {option}
                    </option>
                  ))}
                </select>
              </CreateTaskField>
              {scheme === 'object' ? (
                <CreateTaskField
                  label={tr('object_key')}
                  className="col-span-2"
                  hint={i18n.t('tasks:message_select_an_object_from_the_catalog')}
                >
                  <Input
                    placeholder={tr('object_key_639')}
                    value={form.executable_object_key}
                    onChange={(e) =>
                      setForm((f) => ({ ...f, executable_object_key: e.target.value }))
                    }
                    data-testid="task-executable-object-key"
                  />
                </CreateTaskField>
              ) : (
                <CreateTaskField label={tr('executable_uri')} className="col-span-2">
                  <Input
                    placeholder={tr('executable_uri')}
                    value={form.executable_uri}
                    onChange={(e) =>
                      setForm((f) => ({ ...f, executable_uri: e.target.value }))
                    }
                    data-testid="task-executable-uri"
                  />
                </CreateTaskField>
              )}
            </div>

            {scheme === 'object' ? (
              <div className="col-span-2">
                <div className="flex items-center justify-between rounded-[var(--radius)] border border-[hsl(var(--border))] bg-[hsl(var(--muted))] px-3 py-2">
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('pick_an_object_from_the_catalog_and_attach_it_to_this_task')} </div>
                  <Button
                    variant="secondary"
                    size="sm"
                    onClick={() => setPickerOpen((v) => !v)}
                    data-testid="task-choose-object"
                  >{tr('choose_object')} </Button>
                </div>
                {form.executable_object_key ? (
                  <div className="mt-2 rounded-[var(--radius)] border border-[hsl(var(--border))] bg-[hsl(var(--background))] px-3 py-2 text-xs text-[hsl(var(--muted-foreground))]">{tr('selected_object')} <div className="mt-1 break-all font-mono text-[hsl(var(--foreground))]">
                      {form.executable_object_key}
                    </div>
                  </div>
                ) : null}
              </div>
            ) : null}

          </>
        ) : (
          <div className="col-span-2 rounded-[calc(var(--radius)-4px)] border border-dashed border-[hsl(var(--border))] px-3 py-3 text-sm text-[hsl(var(--muted-foreground))]">{tr('no_executable_selected_this_task_will_rely_on_control_plane_metadata_only')} </div>
        )}
      </div>
    </CreateTaskSection>
    <ObjectPickerModal
      open={pickerOpen}
      onOpenChange={setPickerOpen}
      executableType={form.executable_type !== 'no-executable' ? form.executable_type : undefined}
      onSelect={(object) => {
        setForm((current) => ({
          ...current,
          executable_object_key: object.key,
          executable_name: current.executable_name || object.name || current.executable_name,
        }))
      }}
    />
  </>
}
