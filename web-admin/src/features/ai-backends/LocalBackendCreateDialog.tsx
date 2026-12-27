// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { i18n, useTranslation } from '../../i18n'
import type { WriteAiBackendInput } from '@/api/ai-backends'

import type { PlacementPolicyInput } from './AiBackendEditorForm'
import AiBackendEditorDialog from './AiBackendEditorDialog'

export default function LocalBackendCreateDialog(props: {
  open: boolean
  onOpenChange: (open: boolean) => void
  onSubmit: (input: WriteAiBackendInput, placementPolicy?: PlacementPolicyInput) => Promise<void>
}) {
  const { t: tr } = useTranslation('ai-backends')
  return (
    <AiBackendEditorDialog
      open={props.open}
      initialHosting="local"
      title={tr('create_local_backend')}
      description={tr('configure_a_node_local_runtime_such_as_llama_cpp_or_vllm_and_place_it_onto_')}
      submitLabel={i18n.t('ai-backends:message_create_local_backend')}
      onOpenChange={props.onOpenChange}
      onSubmit={props.onSubmit}
    />
  )
}
