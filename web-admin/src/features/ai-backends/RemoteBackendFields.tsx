// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { i18n, useTranslation } from '../../i18n'
/**
 * Shared remote-backend endpoint and credential fields.
 * 远端 backend 共用的 endpoint 与凭据字段。
 */

import type { Dispatch, SetStateAction } from 'react'

import { Input } from '@spear/web-ui/input'
import CredentialRefPicker from '@/features/credentials/CredentialRefPicker'

import type { AiBackendEditorFormState } from './AiBackendEditorForm'

export default function RemoteBackendFields(props: {
  form: AiBackendEditorFormState
  setForm: Dispatch<SetStateAction<AiBackendEditorFormState>>
}) {
  const { t: tr } = useTranslation('ai-backends')
  return (
    <>
      <div className="space-y-1">
        <div className="text-sm font-medium">{tr('base_url')}</div>
        <Input
          value={props.form.base_url}
          onChange={(event) =>
            props.setForm((current) => ({ ...current, base_url: event.target.value }))
          }
          placeholder={tr('e_g_https_api_openai_com_v1')}
        />
      </div>

      <div className="space-y-1">
        <div className="text-sm font-medium">{tr('credential_ref')}</div>
        <CredentialRefPicker
          value={props.form.credential_ref}
          onChange={(value) =>
            props.setForm((current) => ({ ...current, credential_ref: value }))
          }
          helperText={i18n.t('ai-backends:message_credentials_are_shared_refs_that_can_be_reused_across_openai_deepseek_qwen_other')}
        />
      </div>
    </>
  )
}
