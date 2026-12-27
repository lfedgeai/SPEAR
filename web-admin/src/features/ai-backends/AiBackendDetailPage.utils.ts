// Resolve local UI messages at invocation time, not module initialization.
// 本地界面文案在调用时解析，不在模块初始化时固化。
import { i18n } from '../../i18n'
/**
 * AI backend detail page helper utilities.
 * AI backend 详情页辅助工具。
 */

import type { AiBackendSummary } from "@/api/ai-backends"

export type BackendDetailSummaryView = {
  operations: string[]
  features: string[]
  transports: string[]
  baseUrl: string
  credentialRef: string
}

export type BackendDetailProviderField = {
  label: string
  value: string
}

export function resolveBackendDetailSummary(
  backend: AiBackendSummary,
): BackendDetailSummaryView {
  const endpoint = backend.hosting === "remote" ? backend.remote?.config : backend.spec
  return {
    operations: endpoint?.operations || [],
    features: endpoint?.features || [],
    transports: endpoint?.transports || [],
    baseUrl: endpoint?.base_url || "",
    credentialRef: endpoint?.credential_ref || "",
  }
}

export function resolveBackendProviderFields(
  backend: AiBackendSummary,
): BackendDetailProviderField[] {
  if (backend.local?.runtime === "llamacpp") {
    const fields: BackendDetailProviderField[] = []
    const config = backend.local.config
    if (config.model_url) fields.push({ label: i18n.t('ai-backends:message_model_url'), value: config.model_url })
    if (config.model_path) fields.push({ label: i18n.t('ai-backends:message_model_path'), value: config.model_path })
    if (config.skip_download !== undefined) {
      fields.push({ label: i18n.t('ai-backends:message_skip_download'), value: String(config.skip_download) })
    }
    if (config.download_timeout_s !== undefined) {
      fields.push({ label: i18n.t('ai-backends:message_download_timeout'), value: String(config.download_timeout_s) })
    }
    if (config.threads !== undefined) {
      fields.push({ label: i18n.t('ai-backends:message_threads'), value: String(config.threads) })
    }
    if (config.ctx_size !== undefined) {
      fields.push({ label: i18n.t('ai-backends:message_context_size'), value: String(config.ctx_size) })
    }
    return fields
  }

  if (backend.local?.runtime === "vllm") {
    const fields: BackendDetailProviderField[] = []
    const config = backend.local.config
    if (config.mode) fields.push({ label: i18n.t('ai-backends:message_mode'), value: config.mode })
    if (config.managed_externally !== undefined) {
      fields.push({
        label: i18n.t('ai-backends:message_managed_externally'),
        value: String(config.managed_externally),
      })
    }
    return fields
  }

  return []
}
