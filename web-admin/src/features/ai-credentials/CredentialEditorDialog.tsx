// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { i18n, useTranslation } from '../../i18n'
import { useEffect, useMemo, useState } from 'react'
import { toast } from 'sonner'

import { upsertCredential, type CredentialInfo } from '@/api/credentials'
import { Button } from '@spear/web-ui/button'
import { Dialog, DialogContent, DialogHeader } from '@/components/ui/dialog'
import { Input } from '@spear/web-ui/input'

type Props = {
  open: boolean
  mode: 'create' | 'edit'
  credential?: CredentialInfo | null
  onOpenChange: (open: boolean) => void
  onSaved: () => void | Promise<void>
}

type FormState = {
  name: string
  secret: string
  description: string
  disabled: boolean
}

function buildFormState(mode: Props['mode'], credential?: CredentialInfo | null): FormState {
  if (mode === 'edit' && credential) {
    return {
      name: credential.name,
      secret: '',
      description: credential.description || '',
      disabled: credential.disabled,
    }
  }

  return {
    name: '',
    secret: '',
    description: '',
    disabled: false,
  }
}

export default function CredentialEditorDialog(props: Props) {
  const { t: tr } = useTranslation('ai-credentials')
  const [form, setForm] = useState<FormState>(() => buildFormState(props.mode, props.credential))
  const [saving, setSaving] = useState(false)

  useEffect(() => {
    if (!props.open) return
    setForm(buildFormState(props.mode, props.credential))
  }, [props.credential, props.mode, props.open])

  const canSubmit = useMemo(() => {
    if (!form.name.trim()) return false
    if (props.mode === 'create' && !form.secret.trim()) return false
    return true
  }, [form.name, form.secret, props.mode])

  const disableReason = !form.name.trim()
    ? tr('message_credential_name_is_required')
    : props.mode === 'create' && !form.secret.trim()
      ? tr('message_secret_is_required_for_new_credentials')
      : ''

  const title = props.mode === 'create' ? i18n.t('ai-credentials:message_create_credential') : i18n.t('ai-credentials:format_edit_v0', { v0: props.credential?.name || 'credential' })
  const description =
    props.mode === 'create'
      ? i18n.t('ai-credentials:message_create_a_reusable_credential_reference_for_shared_ai_backend_and_mcp_auth')
      : i18n.t('ai-credentials:message_update_metadata_disabled_status_or_optionally_rotate_the_secret_for_this_credent')

  return (
    <Dialog open={props.open} onOpenChange={props.onOpenChange}>
      <DialogContent className="w-[min(640px,calc(100vw-24px))]">
        <DialogHeader title={title} description={description} />

        <div className="min-h-0 flex-1 overflow-y-auto pr-1">
        <div className="space-y-4">
          <div className="space-y-1">
            <div className="text-sm font-medium">{tr('name')}</div>
            <Input
              value={form.name}
              disabled={props.mode === 'edit'}
              onChange={(e) => setForm((current) => ({ ...current, name: e.target.value }))}
              placeholder={tr('e_g_openai_default')}
            />
            {props.mode === 'edit' ? (
              <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('rename_is_not_supported_create_a_new_credential_if_you_need_a_different_ref')} </div>
            ) : null}
          </div>

          <div className="space-y-1">
            <div className="text-sm font-medium">{tr('secret')} {props.mode === 'create' ? '' : tr('optional')}
            </div>
            <Input
              value={form.secret}
              type="password"
              onChange={(e) => setForm((current) => ({ ...current, secret: e.target.value }))}
              placeholder={props.mode === 'create' ? 'sk-...' : tr('leave_blank_to_keep_current_secret')}
            />
            <div className="text-xs text-[hsl(var(--muted-foreground))]">
              {props.mode === 'create'
                ? tr('the_plaintext_secret_is_write_only_and_is_encrypted_before_sms_stores_it')
                : tr('provide_a_new_secret_only_when_you_want_to_rotate_the_current_credential')}
            </div>
          </div>

          <div className="space-y-1">
            <div className="text-sm font-medium">{tr('description')}</div>
            <Input
              value={form.description}
              onChange={(e) =>
                setForm((current) => ({ ...current, description: e.target.value }))
              }
              placeholder={tr('optional_operator_facing_note')}
            />
          </div>

          <label className="flex items-center gap-3 rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--border))] px-3 py-2 text-sm">
            <input
              type="checkbox"
              checked={form.disabled}
              onChange={(e) =>
                setForm((current) => ({ ...current, disabled: e.target.checked }))
              }
            />
            <span>{tr('mark_credential_as_disabled')} <span className="block text-xs text-[hsl(var(--muted-foreground))]">{tr('disabled_credentials_remain_stored_but_should_not_be_selected_for_new_backe')} </span>
            </span>
          </label>

        </div>
        </div>
        <div className="mt-4 flex shrink-0 items-center justify-end gap-2 border-t border-[hsl(var(--border))] pt-3">
          <Button variant="secondary" onClick={() => props.onOpenChange(false)} disabled={saving}>{tr('cancel')} </Button>
          <Button
            disabled={!canSubmit || saving}
            title={canSubmit ? '' : disableReason}
            onClick={async () => {
              setSaving(true)
              try {
                const resp = await upsertCredential({
                  name: form.name.trim(),
                  secret: form.secret.trim() ? form.secret.trim() : undefined,
                  description: form.description.trim() || undefined,
                  disabled: form.disabled,
                })
                if (!resp.success) throw new Error(resp.message || i18n.t('ai-credentials:message_save_failed'))
                toast.success(
                  props.mode === 'create' ? i18n.t('ai-credentials:message_credential_created') : i18n.t('ai-credentials:message_credential_updated'),
                )
                await props.onSaved()
                props.onOpenChange(false)
              } catch (error) {
                toast.error((error as Error).message)
              } finally {
                setSaving(false)
              }
            }}
          >
            {saving ? tr('saving') : tr('save')}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  )
}
