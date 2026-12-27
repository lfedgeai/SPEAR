// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { i18n, useTranslation } from '../../i18n'
import type { WriteAiBackendInput } from '@/api/ai-backends'

import type { PlacementPolicyInput } from './AiBackendEditorForm'
import AiBackendEditorDialog from './AiBackendEditorDialog'

export default function RemoteBackendCreateDialog(props: {
  open: boolean
  onOpenChange: (open: boolean) => void
  onSubmit: (input: WriteAiBackendInput, placementPolicy?: PlacementPolicyInput) => Promise<void>
}) {
  const { t: tr } = useTranslation('ai-backends')
  return (
    <AiBackendEditorDialog
      open={props.open}
      initialHosting="remote"
      title={tr('create_remote_backend')}
      description={tr('configure_an_external_ai_endpoint_and_place_it_onto_the_nodes_that_should_r')}
      submitLabel={i18n.t('ai-backends:message_create_remote_backend')}
      onOpenChange={props.onOpenChange}
      onSubmit={props.onSubmit}
    />
  )
}
