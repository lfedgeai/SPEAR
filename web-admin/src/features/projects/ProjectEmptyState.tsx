import { Folder, FolderPlus, FolderSearch, ListTodo, MousePointer2, Plus } from 'lucide-react'
import { Button } from '@spear/web-ui/button'
import { Card, CardContent } from '@spear/web-ui/card'
import { useTranslation } from '@/i18n'

type Props = {
  state: 'select' | 'empty' | 'missing'
  onCreate: () => void
}

/** Present project guidance only; fetching, selection and creation stay in the page.
 * 仅展示项目引导，查询、选择和创建流程仍由页面管理。 */
export default function ProjectEmptyState({ state, onCreate }: Props) {
  const { t } = useTranslation('projects')
  const Icon = state === 'empty' ? FolderPlus : state === 'missing' ? FolderSearch : Folder

  return (
    <Card>
      <CardContent className="flex min-h-[360px] items-center justify-center px-6 pb-12 pt-12 text-center sm:min-h-[475px]">
        <div className="w-full max-w-md">
          <div aria-hidden="true" className="relative mx-auto mb-6 flex h-20 w-20 items-center justify-center rounded-2xl bg-[hsl(var(--muted))] text-[hsl(var(--muted-foreground))]">
            <Icon className="h-10 w-10" strokeWidth={1.5} />
            {state === 'select' ? (
              <span className="absolute -bottom-1 -right-1 flex h-8 w-8 items-center justify-center rounded-lg border border-[hsl(var(--border))] bg-[hsl(var(--card))] text-[hsl(var(--foreground))]">
                <MousePointer2 className="h-4 w-4" />
              </span>
            ) : null}
          </div>
          <h2 className="text-xl font-semibold tracking-tight sm:text-2xl">{t(`emptyState.${state}.title`)}</h2>
          {/* Match the directory's stacked layout below lg without device detection.
           * 在 lg 以下跟随目录的上下布局，无需设备检测逻辑。 */}
          {state === 'select' ? (
            <p className="mt-3 text-balance text-sm leading-7 text-[hsl(var(--muted-foreground))]">
              <span className="lg:hidden">{t('emptyState.select.above')}</span>
              <span className="hidden lg:inline">{t('emptyState.select.left')}</span>
            </p>
          ) : (
            <p className="mt-3 text-balance text-sm leading-7 text-[hsl(var(--muted-foreground))]">{t(`emptyState.${state}.description`)}</p>
          )}
          <Button className="mt-6" variant={state === 'empty' ? 'default' : 'outline'} onClick={onCreate}>
            <Plus aria-hidden="true" className="h-4 w-4" />{t('create_project')}
          </Button>
          {state === 'select' ? <p className="mt-4 text-xs text-[hsl(var(--muted-foreground))]">{t('emptyState.createHint')}</p> : null}
          <div className="mx-auto mt-7 flex max-w-xs flex-wrap justify-center gap-x-6 gap-y-3 border-t border-[hsl(var(--border))] pt-5 text-xs text-[hsl(var(--muted-foreground))]">
            <span className="inline-flex items-center gap-2"><ListTodo aria-hidden="true" className="h-4 w-4" />{t('emptyState.tasks')}</span>
            <span className="inline-flex items-center gap-2"><Folder aria-hidden="true" className="h-4 w-4" />{t('emptyState.files')}</span>
          </div>
        </div>
      </CardContent>
    </Card>
  )
}
