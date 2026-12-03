import { render, waitFor } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import StructuredDataPreview from '@/features/shared/StructuredDataPreview'
import {
  detectStructuredDataPreviewLanguage,
  formatStructuredDataPreview,
} from '@/features/shared/structuredDataPreviewHelpers'

function readEditorText(container: HTMLElement) {
  return Array.from(container.querySelectorAll('.cm-line'))
    .map((element) => element.textContent || '')
    .join('\n')
}

describe('StructuredDataPreview', () => {
  it('pretty prints object values as JSON', () => {
    const { container } = render(<StructuredDataPreview value={{ ok: true, nested: { count: 2 } }} />)

    return waitFor(() => {
      expect(readEditorText(container)).toBe(
        '{\n  "ok": true,\n  "nested": {\n    "count": 2\n  }\n}',
      )
    })
  })

  it('pretty prints JSON strings in auto mode', () => {
    expect(formatStructuredDataPreview('{"ok":true,"items":[1,2]}')).toBe(
      '{\n  "ok": true,\n  "items": [\n    1,\n    2\n  ]\n}',
    )
  })

  it('keeps auto-mode plain text on the text language path', () => {
    expect(detectStructuredDataPreviewLanguage('line-1\nline-2')).toBe('text')
    expect(detectStructuredDataPreviewLanguage('{"ok":true}')).toBe('json')
  })

  it('keeps plain text unchanged in text mode', async () => {
    expect(formatStructuredDataPreview('line-1\nline-2', 'text')).toBe('line-1\nline-2')

    const { container } = render(<StructuredDataPreview value={'line-1\nline-2'} format="text" />)

    await waitFor(() => {
      expect(readEditorText(container)).toBe('line-1\nline-2')
    })
  })
})
