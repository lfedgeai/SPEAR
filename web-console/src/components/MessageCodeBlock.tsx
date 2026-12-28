import { useTranslation } from '../i18n'
import { ConsoleButton } from './ConsoleButton'
import { ConsoleIcon } from './ConsoleIcon'

// Copy the code body, not the language label or surrounding markup.
// 仅复制代码正文，不包含语言标签或外围标记。
export function MessageCodeBlock({ code, lang }: { code: string; lang?: string }) {
  const { t } = useTranslation('console')
  return <div className="cw-codeWrap">
    <div className="cw-codeHeader">
      <span className="cw-codeLang">{lang}</span>
      <ConsoleButton variant="ghost" size="sm"
        onClick={() => navigator.clipboard?.writeText(code).catch(() => {})}>
        <ConsoleIcon name="copy" />{t('copy')}
      </ConsoleButton>
    </div>
    <pre className="cw-code"><code>{code}</code></pre>
  </div>
}
