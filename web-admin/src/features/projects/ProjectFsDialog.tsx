// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { i18n, useTranslation } from '../../i18n'
/** Explicit mutation confirmation, with no automatic overwrite.
 * 显式确认修改，不自动覆盖文件。 */
import { useState } from 'react'
import { validFsPath, type FsEntry, type FsWriteMode } from '@/api/project-fs'
import { Dialog, DialogContent, DialogHeader } from '@/components/ui/dialog'
import { Button } from '@spear/web-ui/button'
import { Input } from '@spear/web-ui/input'

export type FsAction =
  | { kind: 'mkdir' | 'create'; directory: string }
  | { kind: 'move' | 'remove' | 'replace' | 'append'; entry: FsEntry }

export default function ProjectFsDialog({ action, busy, error, progress, onCancelTransfer, onCancel, onSubmit }: {
  action: FsAction; busy: boolean; error: string; progress: string; onCancel: () => void
  onCancelTransfer?: () => void
  onSubmit: (path: string, file?: File, mode?: FsWriteMode) => void
}) {
  const { t: tr } = useTranslation('projects')
  const [path, setPath] = useState('entry' in action ? action.entry.path : `${action.directory === '/' ? '' : action.directory}/`)
  const [file, setFile] = useState<File>()
  const upload = ['create', 'replace', 'append'].includes(action.kind)
  const title = { mkdir: i18n.t('projects:message_new_folder'), create: i18n.t('projects:message_upload_file'), move: i18n.t('projects:message_move_or_rename'), remove: i18n.t('projects:message_delete_entry'), replace: i18n.t('projects:message_replace_file'), append: i18n.t('projects:message_append_file') }[action.kind]
  return <Dialog open onOpenChange={open => { if (!open && !busy) onCancel() }}>
    <DialogContent className="max-w-lg">
      <DialogHeader className="static" title={title}
        description={action.kind === 'remove' ? tr('delete_this_entry_directories_must_be_empty_this_cannot_be_undone')
          : upload ? tr('content_is_saved_only_after_close_is_confirmed_append_includes_the_existing')
            : tr('use_an_absolute_path_names_allow_letters_digits_dots_underscores_and_hyphen')} />
      <div className="space-y-4">
        <label className="block space-y-2 text-sm">{tr('path')} <Input aria-label={tr('filesystem_path')} value={path} disabled={busy || ['remove', 'replace', 'append'].includes(action.kind)}
            onChange={e => setPath(e.target.value)} />
        </label>
        {upload ? <label className="block space-y-2 text-sm">{tr('local_file')} <Input type="file" aria-label={tr('local_file')} disabled={busy} onChange={e => {
            const selected = e.target.files?.[0]
            setFile(selected)
            if (selected && action.kind === 'create') {
              setPath(`${action.directory === '/' ? '' : action.directory}/${selected.name}`)
            }
          }} />
        </label> : null}
        {progress ? <p role="status" className="text-sm">{progress}</p> : null}
        {error ? <p role="alert" className="break-words text-sm text-[hsl(var(--destructive))]">{error}</p> : null}
        <div className="flex justify-end gap-2">
          {onCancelTransfer ? <Button variant="secondary" onClick={onCancelTransfer}>{tr('cancel_transfer')}</Button> : null}
          <Button variant="secondary" disabled={busy} onClick={onCancel}>{tr('cancel')}</Button>
          <Button variant={action.kind === 'remove' ? 'destructive' : 'default'}
            disabled={busy || !validFsPath(path) || (upload && !file)}
            onClick={() => onSubmit(path, file, upload ? action.kind as FsWriteMode : undefined)}>
            {busy ? tr('working') : tr('confirm')}
          </Button>
        </div>
      </div>
    </DialogContent>
  </Dialog>
}
