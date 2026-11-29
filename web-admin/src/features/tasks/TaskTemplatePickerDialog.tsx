/**
 * Template picker dialog for task creation.
 * task 创建流程的模板选择对话框。
 */

import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogHeader } from '@/components/ui/dialog'
import { TASK_TEMPLATES, type TaskTemplateId } from './taskTemplates'

const TASK_TEMPLATE_GROUPS = [
  {
    id: 'recommended',
    title: 'Recommended',
    description: 'Start from a runnable workload template with sensible defaults.',
  },
  {
    id: 'advanced',
    title: 'Advanced',
    description: 'Use expert-oriented entry points when you want to assemble the task manually.',
  },
] as const

export default function TaskTemplatePickerDialog(props: {
  open: boolean
  onOpenChange: (open: boolean) => void
  onSelectTemplate: (templateId: TaskTemplateId) => void
}) {
  return (
    <Dialog open={props.open} onOpenChange={props.onOpenChange}>
      {props.open ? (
        <DialogContent className="overflow-hidden">
          <DialogHeader
            title="Create Task"
            description="Choose a task template first, then fill in only the settings needed for that workload."
          />

          <div
            className="min-h-0 flex-1 space-y-5 overflow-y-auto pr-1"
            data-testid="task-template-scroll-region"
          >
            {TASK_TEMPLATE_GROUPS.map((group) => {
              const templates = TASK_TEMPLATES.filter((template) => template.group === group.id)
              if (templates.length === 0) return null
              return (
                <section key={group.id} className="space-y-3">
                  <div>
                    <div className="text-sm font-semibold">{group.title}</div>
                    <div className="text-xs text-[hsl(var(--muted-foreground))]">
                      {group.description}
                    </div>
                  </div>

                  <div className="grid gap-3 md:grid-cols-2">
                    {templates.map((template) => (
                      <button
                        key={template.id}
                        type="button"
                        className="rounded-[var(--radius)] border border-[hsl(var(--border))] bg-[hsl(var(--background))] p-4 text-left transition-colors hover:bg-[hsl(var(--muted))] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[hsl(var(--ring))] focus-visible:ring-offset-2 focus-visible:ring-offset-[hsl(var(--background))]"
                        onClick={() => props.onSelectTemplate(template.id)}
                        data-testid={`task-template-${template.id}`}
                      >
                        <div className="flex items-start justify-between gap-3">
                          <div>
                            <div className="text-sm font-semibold">{template.title}</div>
                            <div className="mt-1 text-xs text-[hsl(var(--muted-foreground))]">
                              {template.summary}
                            </div>
                          </div>
                          <span className="rounded-full border border-[hsl(var(--border))] px-2 py-0.5 text-[11px] uppercase tracking-wide text-[hsl(var(--muted-foreground))]">
                            {template.executable_type}
                          </span>
                        </div>

                        <div className="mt-3 text-xs text-[hsl(var(--muted-foreground))]">
                          Setup: {template.setup_hint}
                        </div>
                      </button>
                    ))}
                  </div>
                </section>
              )
            })}
          </div>

          <div className="mt-4 flex justify-end border-t border-[hsl(var(--border))] pt-3">
            <Button variant="secondary" onClick={() => props.onOpenChange(false)}>
              Cancel
            </Button>
          </div>
        </DialogContent>
      ) : null}
    </Dialog>
  )
}
