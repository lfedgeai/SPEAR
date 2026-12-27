// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { useTranslation } from '../../i18n'
/** Require explicit legacy revocation before exposing independent storage.
 * 展示独立存储前要求显式撤销旧授权，不自动迁移内容。 */
import { useQuery } from '@tanstack/react-query'
import { listProjectFiles } from '@/api/projects'
import { Button } from '@spear/web-ui/button'
import { Card, CardContent } from '@spear/web-ui/card'
import ProjectFilesPanel from './ProjectFilesPanel'
import ProjectFsBrowser from './ProjectFsBrowser'

export default function ProjectStoragePanel({ projectId }: { projectId: string }) {
  const { t: tr } = useTranslation('projects')
  const grants = useQuery({ queryKey: ['project-files', projectId], queryFn: () => listProjectFiles(projectId) })
  if (grants.isPending) return <p className="text-sm">{tr('checking_existing_file_grants')}</p>
  if (grants.isError) return <Card><CardContent className="space-y-2 pt-4">
    <p role="alert">{grants.error.message}</p>
    <Button variant="secondary" onClick={() => grants.refetch()}>{tr('retry_file_grants')}</Button>
  </CardContent></Card>
  if (grants.data.files.length) return <div className="space-y-3">
    <p className="text-sm text-[hsl(var(--muted-foreground))]">{tr('revoke_existing_object_grants_before_using_the_independent_filesystem_sms_e')}</p>
    <ProjectFilesPanel projectId={projectId} />
  </div>
  return <ProjectFsBrowser key={projectId} projectId={projectId} />
}
