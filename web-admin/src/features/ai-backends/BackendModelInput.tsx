import { useId } from 'react'
import { useTranslation } from 'react-i18next'
import { Input } from '@spear/web-ui/input'
import { modelPresetFor } from './modelPresets'

// The form owns the text, including names absent from the native suggestion list.
// 文本由表单持有，即使模型名不在原生候选列表中也会保留。
export function BackendModelInput(props: {
  provider: string
  profile: string
  value: string
  onChange: (value: string) => void
}) {
  const { t } = useTranslation('ai-backends')
  const id = useId()
  const preset = modelPresetFor(props.provider, props.profile)
  return (
    <>
      <Input aria-label={t('model')} placeholder={t('fields.model.placeholder')}
        list={preset ? id : undefined} value={props.value}
        onChange={(event) => props.onChange(event.target.value)} />
      {preset && (
        <datalist id={id}>
          {preset.candidates.map(model => <option key={model} value={model} />)}
        </datalist>
      )}
    </>
  )
}
