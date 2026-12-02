/**
 * Shared remote-backend endpoint and credential fields.
 * 远端 backend 共用的 endpoint 与凭据字段。
 */

import type { Dispatch, SetStateAction } from 'react'

import { Input } from '@/components/ui/input'
import CredentialRefPicker from '@/features/credentials/CredentialRefPicker'

import type { AiBackendEditorFormState } from './AiBackendEditorForm'

export default function RemoteBackendFields(props: {
  form: AiBackendEditorFormState
  setForm: Dispatch<SetStateAction<AiBackendEditorFormState>>
}) {
  return (
    <>
      <div className="space-y-1">
        <div className="text-sm font-medium">Base URL</div>
        <Input
          value={props.form.base_url}
          onChange={(event) =>
            props.setForm((current) => ({ ...current, base_url: event.target.value }))
          }
          placeholder="e.g. https://api.openai.com/v1"
        />
      </div>

      <div className="space-y-1">
        <div className="text-sm font-medium">Credential ref</div>
        <CredentialRefPicker
          value={props.form.credential_ref}
          onChange={(value) =>
            props.setForm((current) => ({ ...current, credential_ref: value }))
          }
          helperText="Credentials are shared refs that can be reused across OpenAI, DeepSeek, Qwen, other compatible backends, and MCP servers."
        />
      </div>
    </>
  )
}
