export type StructuredDataPreviewFormat = 'auto' | 'json' | 'text'

export function formatStructuredDataPreview(
  value: unknown,
  format: StructuredDataPreviewFormat = 'auto',
) {
  if (value == null) {
    return ''
  }
  if (typeof value !== 'string') {
    return JSON.stringify(value, null, 2)
  }
  if (format === 'text') {
    return value
  }
  try {
    return JSON.stringify(JSON.parse(value), null, 2)
  } catch {
    return value
  }
}

export function detectStructuredDataPreviewLanguage(
  value: unknown,
  format: StructuredDataPreviewFormat = 'auto',
) {
  if (format === 'text') {
    return 'text' as const
  }
  if (format === 'json') {
    return 'json' as const
  }
  if (typeof value !== 'string') {
    return 'json' as const
  }
  try {
    JSON.parse(value)
    return 'json' as const
  } catch {
    return 'text' as const
  }
}
