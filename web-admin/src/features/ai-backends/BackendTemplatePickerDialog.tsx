// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { useTranslation } from '../../i18n'
/**
 * Template picker dialog for backend creation.
 * backend 创建流程的模板选择对话框。
 */

import { Button } from '@spear/web-ui/button'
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
    scenario: 'file_asr',
    title: 'File ASR',
    description: 'File transcription over HTTP, including asynchronous jobs, separate from realtime sessions.',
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
  const { t: tr } = useTranslation('ai-backends')
  return (
    <Dialog open={props.open} onOpenChange={props.onOpenChange}>
      {props.open ? (
        <DialogContent>
          <DialogHeader
            title={tr('add_backend')}
            description={tr('choose_a_backend_template_first_then_fill_in_only_the_settings_needed_for_t')}
          />

          <div className="space-y-4">
            {TEMPLATE_CATEGORY_META.map((section) => {
              const templates = listAiBackendTemplatesByScenario(section.scenario)
              return (
                <section key={section.scenario} className="space-y-2">
                  <div>
                    <div className="text-sm font-semibold">{tr(`category.${section.scenario}.title`)}</div>
                    <div className="text-xs text-[hsl(var(--muted-foreground))]">
                      {tr(`category.${section.scenario}.description`)}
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
                              <div className="text-sm font-semibold">{tr(`templates.${template.id}.title`)}</div>
                              <div className="mt-1 text-xs text-[hsl(var(--muted-foreground))]">
                                {tr(`templates.${template.id}.summary`)}
                              </div>
                            </div>
                            <span className="rounded-full border border-[hsl(var(--border))] px-2 py-0.5 text-[0.6875rem] uppercase tracking-wide text-[hsl(var(--muted-foreground))]">
                              {template.input_mode === 'guided' ? template.hosting : tr('custom')}
                            </span>
                          </div>

                          <div className="mt-3 text-xs text-[hsl(var(--muted-foreground))]">{tr('setup')} {tr(`templates.${template.id}.setup_hint`)}
                          </div>
                        </button>
                      ))}
                    </div>
                  ) : (
                    <div className="rounded-[var(--radius)] border border-dashed border-[hsl(var(--border))] px-3 py-2 text-xs text-[hsl(var(--muted-foreground))]">{tr('no_implemented_profiles_are_available_for_this_category')} </div>
                  )}
                </section>
              )
            })}
          </div>

          <div className="mt-4 flex justify-end border-t border-[hsl(var(--border))] pt-3">
            <Button variant="secondary" onClick={() => props.onOpenChange(false)}>{tr('cancel')} </Button>
          </div>
        </DialogContent>
      ) : null}
    </Dialog>
  )
}
