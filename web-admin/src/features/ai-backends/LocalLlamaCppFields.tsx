// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { useTranslation } from '../../i18n'
import type { Dispatch, SetStateAction } from 'react'

import { Input } from '@spear/web-ui/input'

import type { AiBackendEditorFormState } from './AiBackendEditorForm'

export default function LocalLlamaCppFields(props: {
  form: AiBackendEditorFormState
  setForm: Dispatch<SetStateAction<AiBackendEditorFormState>>
}) {
  const { t: tr } = useTranslation('ai-backends')
  const { form, setForm } = props
  return (
    <div className="space-y-3 rounded-[var(--radius)] border border-[hsl(var(--border))] p-3">
      <div>
        <div className="text-sm font-medium">{tr('local_llama_cpp_runtime')}</div>
        <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('these_fields_are_stored_as_typed_local_config_and_normalized_into_runtime_m')} </div>
      </div>

      <div className="grid grid-cols-2 gap-3">
        <div className="space-y-1">
          <div className="text-sm font-medium">{tr('model_url')}</div>
          <Input
            value={form.model_url}
            onChange={(event) =>
              setForm((current) => ({
                ...current,
                model_url: event.target.value,
              }))
            }
            placeholder={tr('e_g_https_host_path_model_gguf')}
          />
        </div>
        <div className="space-y-1">
          <div className="text-sm font-medium">{tr('model_path')}</div>
          <Input
            value={form.model_path}
            onChange={(event) =>
              setForm((current) => ({
                ...current,
                model_path: event.target.value,
              }))
            }
            placeholder={tr('e_g_models_llama_model_gguf')}
          />
        </div>
      </div>

      <label className="flex items-center gap-2 text-sm">
        <input
          type="checkbox"
          checked={form.skip_download}
          onChange={(event) =>
            setForm((current) => ({
              ...current,
              skip_download: event.target.checked,
            }))
          }
        />
        <span>{tr('skip_download')}</span>
      </label>

      <div className="grid grid-cols-3 gap-3">
        <div className="space-y-1">
          <div className="text-sm font-medium">{tr('download_timeout_s')}</div>
          <Input
            value={form.download_timeout_s}
            onChange={(event) =>
              setForm((current) => ({
                ...current,
                download_timeout_s: event.target.value,
              }))
            }
            placeholder="3600"
          />
        </div>
        <div className="space-y-1">
          <div className="text-sm font-medium">{tr('threads')}</div>
          <Input
            value={form.threads}
            onChange={(event) =>
              setForm((current) => ({
                ...current,
                threads: event.target.value,
              }))
            }
            placeholder="8"
          />
        </div>
        <div className="space-y-1">
          <div className="text-sm font-medium">{tr('context_size')}</div>
          <Input
            value={form.ctx_size}
            onChange={(event) =>
              setForm((current) => ({
                ...current,
                ctx_size: event.target.value,
              }))
            }
            placeholder="4096"
          />
        </div>
      </div>

      <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('provide_either_model_url_or_model_path_model_url_is_downloaded_automaticall')} </div>
    </div>
  )
}
