import { useState } from 'react'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { toast } from 'sonner'

import { getAdminToken } from '@/api/client'
import {
  getExecutionArchiveSettings,
  updateExecutionArchiveSettings,
} from '@/api/settings'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Input } from '@/components/ui/input'

export default function SettingsPage() {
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
      toast.success('Saved')
    },
    onError: (error) => {
      const message =
        error instanceof Error ? error.message : 'Failed to update execution archive settings'
      toast.error(message)
    },
  })

  return (
    <div className="space-y-4">
      <div>
        <div className="text-lg font-semibold">Settings</div>
        <div className="text-sm text-[hsl(var(--muted-foreground))]">
          Local browser preferences and global SMS settings
        </div>
      </div>

      <Card>
        <CardHeader>
          <CardTitle>Admin token</CardTitle>
        </CardHeader>
        <CardContent className="space-y-3">
          <Input
            value={token}
            onChange={(e) => setToken(e.target.value)}
            placeholder="Optional Bearer token"
          />
          <div className="flex items-center gap-2">
            <Button
              onClick={() => {
                localStorage.setItem('ADMIN_TOKEN', token)
                toast.success('Saved')
              }}
            >
              Save
            </Button>
            <Button
              variant="secondary"
              onClick={() => {
                localStorage.removeItem('ADMIN_TOKEN')
                setToken('')
                toast.success('Cleared')
              }}
            >
              Clear
            </Button>
          </div>
          <div className="text-xs text-[hsl(var(--muted-foreground))]">
            Sent as Authorization: Bearer &lt;token&gt;.
          </div>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>Execution artifacts</CardTitle>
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
              aria-label="Enable execution artifacts"
              className="mt-0.5 h-4 w-4"
            />
            <span className="space-y-1">
              <span className="block font-medium">Enable execution artifact uploads</span>
              <span className="block text-xs text-[hsl(var(--muted-foreground))]">
                Controls whether spearlet uploads execution artifacts such as backend captures to
                SMS. Changes apply to connected spearlets after their next settings refresh.
              </span>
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
            >
              Save changes
            </Button>
            <Button
              variant="secondary"
              onClick={() => setExecutionArtifactsEnabledDraft(null)}
              disabled={
                executionArchiveSettingsQuery.isLoading ||
                updateExecutionArchiveSettingsMutation.isPending
              }
            >
              Reset
            </Button>
          </div>
          <div className="text-xs text-[hsl(var(--muted-foreground))]">
            Current persisted value:{' '}
            {executionArchiveSettingsQuery.isLoading
              ? 'Loading...'
              : executionArchiveSettingsQuery.data?.settings.execution_artifacts_enabled
                ? 'Enabled'
                : 'Disabled'}
          </div>
        </CardContent>
      </Card>
    </div>
  )
}
