/**
 * Template picker dialog for backend creation.
 * backend 创建流程的模板选择对话框。
 */

import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogHeader } from '@/components/ui/dialog'
import {
  listAiBackendTemplatesByScenario,
  type AiBackendTemplateId,
  type AiBackendTemplateScenario,
} from './backendTemplates'

const TEMPLATE_CATEGORY_META: Array<{
  scenario: AiBackendTemplateScenario
  title: string
  description: string
}> = [
  {
    scenario: 'chat',
    title: 'Chat',
    description: 'Text and multimodal chat backends for standard request-response generation.',
  },
  {
    scenario: 'asr',
    title: 'ASR',
    description: 'Speech-to-text backends for non-realtime or file-based transcription flows.',
  },
  {
    scenario: 'realtime_asr',
    title: 'Realtime ASR',
    description: 'Low-latency speech recognition backends that usually rely on websocket transport.',
  },
  {
    scenario: 'advanced',
    title: 'Advanced',
    description: 'Full editor for custom providers and detailed routing controls.',
  },
]

export default function BackendTemplatePickerDialog(props: {
  open: boolean
  onOpenChange: (open: boolean) => void
  onSelectTemplate: (templateId: AiBackendTemplateId) => void
}) {
  return (
    <Dialog open={props.open} onOpenChange={props.onOpenChange}>
      {props.open ? (
        <DialogContent>
          <DialogHeader
            title="Add Backend"
            description="Choose a backend template first, then fill in only the settings needed for that path."
          />

          <div className="space-y-4">
            {TEMPLATE_CATEGORY_META.map((section) => {
              const templates = listAiBackendTemplatesByScenario(section.scenario)
              return (
                <section key={section.scenario} className="space-y-2">
                  <div>
                    <div className="text-sm font-semibold">{section.title}</div>
                    <div className="text-xs text-[hsl(var(--muted-foreground))]">
                      {section.description}
                    </div>
                  </div>

                  {templates.length > 0 ? (
                    <div className="grid gap-3 md:grid-cols-2">
                      {templates.map((template) => (
                        <button
                          key={template.id}
                          type="button"
                          className="rounded-[var(--radius)] border border-[hsl(var(--border))] bg-[hsl(var(--background))] p-4 text-left transition-colors hover:bg-[hsl(var(--muted))] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[hsl(var(--ring))] focus-visible:ring-offset-2 focus-visible:ring-offset-[hsl(var(--background))]"
                          onClick={() => props.onSelectTemplate(template.id)}
                        >
                          <div className="flex items-start justify-between gap-3">
                            <div>
                              <div className="text-sm font-semibold">{template.title}</div>
                              <div className="mt-1 text-xs text-[hsl(var(--muted-foreground))]">
                                {template.summary}
                              </div>
                            </div>
                            <span className="rounded-full border border-[hsl(var(--border))] px-2 py-0.5 text-[11px] uppercase tracking-wide text-[hsl(var(--muted-foreground))]">
                              {template.input_mode === 'guided' ? template.hosting : 'custom'}
                            </span>
                          </div>

                          <div className="mt-3 text-xs text-[hsl(var(--muted-foreground))]">
                            Setup: {template.setup_hint}
                          </div>
                        </button>
                      ))}
                    </div>
                  ) : (
                    <div className="rounded-[var(--radius)] border border-dashed border-[hsl(var(--border))] px-3 py-2 text-xs text-[hsl(var(--muted-foreground))]">
                      No guided templates yet for this category. Use `Custom Backend` if you need this
                      path today.
                    </div>
                  )}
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
