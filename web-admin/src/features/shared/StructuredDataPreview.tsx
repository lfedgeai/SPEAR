// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { useTranslation } from '../../i18n'
import { lazy, Suspense } from 'react'

const StructuredCodeEditor = lazy(() => import('@/features/shared/StructuredCodeEditor'))
import {
  detectStructuredDataPreviewLanguage,
  formatStructuredDataPreview,
  type StructuredDataPreviewFormat,
} from '@/features/shared/structuredDataPreviewHelpers'

type StructuredDataPreviewProps = {
  value: unknown
  format?: StructuredDataPreviewFormat
  className?: string
  emptyText?: string
}

export default function StructuredDataPreview(props: StructuredDataPreviewProps) {
  const { t: tr } = useTranslation('shared')
  const formatted = formatStructuredDataPreview(props.value, props.format)
  if (!formatted) {
    return (
      <div className="text-sm text-[hsl(var(--muted-foreground))]">
        {props.emptyText || tr('no_data')}
      </div>
    )
  }
  const language = detectStructuredDataPreviewLanguage(props.value, props.format)

  return (
    // Keep data normalization here and lazy-load the editor view so ordinary pages do not pay the full CodeMirror cost upfront.
    // 在这里保留数据格式化职责，并对 editor 视图做懒加载，避免普通页面一开始就承担完整 CodeMirror 体积成本。
    <Suspense
      fallback={
        <pre
          className={[
            'max-h-[520px] overflow-auto rounded-[var(--radius)] border border-[hsl(var(--border))] bg-[hsl(var(--secondary))] p-3 text-xs leading-5',
            props.className || '',
          ]
            .filter(Boolean)
            .join(' ')}
        >
          {formatted}
        </pre>
      }
    >
      <StructuredCodeEditor
        value={formatted}
        language={language}
        readOnly
        className={props.className}
      />
    </Suspense>
  )
}
