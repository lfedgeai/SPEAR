// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { i18n, useTranslation } from '../../i18n'
import { useState } from 'react'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { toast } from 'sonner'

import { getAdminToken } from '@/api/client'
import {
  getExecutionArchiveSettings,
  updateExecutionArchiveSettings,
} from '@/api/settings'
import { Button } from '@spear/web-ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@spear/web-ui/card'
import { Input } from '@spear/web-ui/input'
import { LanguagePreferences } from '@spear/web-ui/i18n/LanguagePreferences'
import { FontSizePreference } from '@spear/web-ui/FontSizePreference'

export default function SettingsPage() {
  const { t: tr } = useTranslation('settings')
  const queryClient = useQueryClient()
  const [token, setToken] = useState(() => getAdminToken())
  const [executionArtifactsEnabledDraft, setExecutionArtifactsEnabledDraft] = useState<
    boolean | null
  >(null)

  const executionArchiveSettingsQuery = useQuery({
    queryKey: ['settings', 'execution-archive'],
    queryFn: getExecutionArchiveSettings,
  })

  const persistedExecutionArtifactsEnabled =
    executionArchiveSettingsQuery.data?.settings.execution_artifacts_enabled ?? true
  const executionArtifactsEnabled =
    executionArtifactsEnabledDraft ?? persistedExecutionArtifactsEnabled

  const updateExecutionArchiveSettingsMutation = useMutation({
    mutationFn: updateExecutionArchiveSettings,
    onSuccess: (response) => {
      queryClient.setQueryData(['settings', 'execution-archive'], response)
      setExecutionArtifactsEnabledDraft(null)
      toast.success(i18n.t('settings:message_saved'))
    },
    onError: (error) => {
      const message =
        error instanceof Error ? error.message : i18n.t('settings:message_failed_to_update_execution_archive_settings')
      toast.error(message)
    },
  })

  return (
    <div className="space-y-4">
      <div>
        <div className="text-lg font-semibold">{tr('settings')}</div>
        <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('local_browser_preferences_and_global_sms_settings')} </div>
      </div>

      <Card>
        <CardContent className="space-y-4 pt-6">
          <LanguagePreferences />
          <FontSizePreference />
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>{tr('admin_token')}</CardTitle>
        </CardHeader>
        <CardContent className="space-y-3">
          <Input
            value={token}
            onChange={(e) => setToken(e.target.value)}
            placeholder={tr('optional_bearer_token')}
          />
          <div className="flex items-center gap-2">
            <Button
              onClick={() => {
                localStorage.setItem('ADMIN_TOKEN', token)
                toast.success(i18n.t('settings:message_saved'))
              }}
            >{tr('save')} </Button>
            <Button
              variant="secondary"
              onClick={() => {
                localStorage.removeItem('ADMIN_TOKEN')
                setToken('')
                toast.success(i18n.t('settings:message_cleared'))
              }}
            >{tr('clear')} </Button>
          </div>
          <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('sent_as_authorization_bearer_lt_token_gt')} </div>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>{tr('execution_artifacts')}</CardTitle>
        </CardHeader>
        <CardContent className="space-y-3">
          <label className="flex items-start gap-3 text-sm">
            <input
              type="checkbox"
              checked={executionArtifactsEnabled}
              onChange={(e) => setExecutionArtifactsEnabledDraft(e.target.checked)}
              disabled={
                executionArchiveSettingsQuery.isLoading ||
                updateExecutionArchiveSettingsMutation.isPending
              }
              aria-label={tr('enable_execution_artifacts')}
              className="mt-0.5 h-4 w-4"
            />
            <span className="space-y-1">
              <span className="block font-medium">{tr('enable_execution_artifact_uploads')}</span>
              <span className="block text-xs text-[hsl(var(--muted-foreground))]">{tr('controls_whether_spearlet_uploads_execution_artifacts_such_as_backend_captu')} </span>
            </span>
          </label>
          <div className="flex items-center gap-2">
            <Button
              onClick={() =>
                updateExecutionArchiveSettingsMutation.mutate({
                  execution_artifacts_enabled: executionArtifactsEnabled,
                })
              }
              disabled={
                executionArchiveSettingsQuery.isLoading ||
                updateExecutionArchiveSettingsMutation.isPending
              }
            >{tr('save_changes')} </Button>
            <Button
              variant="secondary"
              onClick={() => setExecutionArtifactsEnabledDraft(null)}
              disabled={
                executionArchiveSettingsQuery.isLoading ||
                updateExecutionArchiveSettingsMutation.isPending
              }
            >{tr('reset')} </Button>
          </div>
          <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('current_persisted_value')}{' '}
            {executionArchiveSettingsQuery.isLoading
              ? tr('loading')
              : executionArchiveSettingsQuery.data?.settings.execution_artifacts_enabled
                ? tr('enabled')
                : tr('disabled')}
          </div>
        </CardContent>
      </Card>
    </div>
  )
}
