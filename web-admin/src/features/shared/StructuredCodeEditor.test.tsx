import { render, waitFor } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import StructuredCodeEditor from '@/features/shared/StructuredCodeEditor'

function readEditorText(container: HTMLElement) {
  return Array.from(container.querySelectorAll('.cm-line'))
    .map((element) => element.textContent || '')
    .join('\n')
}

describe('StructuredCodeEditor', () => {
  it('renders CodeMirror content in read-only mode', async () => {
    const { container } = render(
      <StructuredCodeEditor value={'{\n  "ok": true\n}'} language="json" readOnly />,
    )

    await waitFor(() => {
      expect(readEditorText(container)).toBe('{\n  "ok": true\n}')
    })
    expect(container.querySelector('.cm-content')?.getAttribute('contenteditable')).toBe('false')
  })

  it('syncs when the controlled value changes', async () => {
    const { container, rerender } = render(
      <StructuredCodeEditor value={'{\n  "ok": true\n}'} language="json" readOnly />,
    )

    await waitFor(() => {
      expect(readEditorText(container)).toBe('{\n  "ok": true\n}')
    })

    rerender(<StructuredCodeEditor value={'line-1\nline-2'} language="text" readOnly />)

    await waitFor(() => {
      expect(readEditorText(container)).toBe('line-1\nline-2')
    })
  })

  it('keeps the preview container scrollable for long content', () => {
    const { container } = render(
      <StructuredCodeEditor value={'line-1\nline-2'} language="text" readOnly className="max-h-[60vh]" />,
    )

    const root = container.firstElementChild
    expect(root?.className).toContain('overflow-auto')
  })
})
