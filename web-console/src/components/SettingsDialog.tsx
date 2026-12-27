// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { useTranslation } from '../i18n'
import { type Theme } from '../hooks/useTheme'
import { ConsoleButton as Button } from './ConsoleButton'
import { LanguagePreferences } from '@spear/web-ui/i18n/LanguagePreferences'
import { FontSizePreference } from '@spear/web-ui/FontSizePreference'

export function SettingsDialog(props: {
  theme: Theme
  onChangeTheme: (theme: Theme) => void
  onClose: () => void
}) {
  const { t: tr } = useTranslation('console')
  return (
    <div className="cw-modalBackdrop" role="dialog" aria-modal="true">
      <div className="cw-modal cw-settingsModal">
        <div className="cw-modalHeader">
          <div className="cw-modalHeading">
            <div className="cw-modalEyebrow">{tr('preferences')}</div>
            <div className="cw-modalTitle">{tr('settings')}</div>
            <div className="cw-modalDescription">{tr('adjust_the_console_appearance_to_match_the_environment_you_prefer')} </div>
          </div>
          <div className="cw-modalHeaderRight">
            <Button variant="secondary" onClick={props.onClose}>
              <span className="cw-btnGlyph">×</span>
              <span className="cw-btnText">{tr('close')}</span>
            </Button>
          </div>
        </div>
        <div className="cw-modalBody">
          <LanguagePreferences />
          <FontSizePreference />
          <div className="cw-modalRow">
            <div className="cw-label">{tr('appearance')}</div>
            <div className="cw-settingsGroup">
              <Button
                variant={props.theme === 'dark' ? 'default' : 'secondary'}
                onClick={() => props.onChangeTheme('dark')}
              >
                <span className="cw-btnGlyph">◐</span>
                <span className="cw-btnText">{tr('dark')}</span>
              </Button>
              <Button
                variant={props.theme === 'light' ? 'default' : 'secondary'}
                onClick={() => props.onChangeTheme('light')}
              >
                <span className="cw-btnGlyph">☼</span>
                <span className="cw-btnText">{tr('light')}</span>
              </Button>
            </div>
          </div>
        </div>
        <div className="cw-modalFooter">
          <Button onClick={props.onClose}>
            <span className="cw-btnGlyph">✓</span>
            <span className="cw-btnText">{tr('done')}</span>
          </Button>
        </div>
      </div>
    </div>
  )
}
