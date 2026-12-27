import { defaultKeymap, history, historyKeymap } from '@codemirror/commands'
import { json } from '@codemirror/lang-json'
import { HighlightStyle, indentOnInput, syntaxHighlighting } from '@codemirror/language'
import { EditorState, type Extension } from '@codemirror/state'
import { EditorView, drawSelection, highlightActiveLine, keymap, lineNumbers } from '@codemirror/view'
import { tags as t } from '@lezer/highlight'
import { useEffect, useMemo, useRef } from 'react'

import { cn } from '@/lib/utils'

type StructuredCodeLanguage = 'json' | 'text'

type StructuredCodeEditorProps = {
  value: string
  language?: StructuredCodeLanguage
  readOnly?: boolean
  className?: string
  onChange?: (value: string) => void
}

const structuredCodeHighlightStyle = HighlightStyle.define([
  { tag: t.propertyName, color: '#38bdf8' },
  { tag: t.string, color: 'hsl(var(--success))' },
  { tag: t.number, color: 'hsl(var(--warning))' },
  { tag: [t.bool, t.null], color: '#a78bfa' },
  { tag: [t.brace, t.squareBracket, t.separator], color: 'hsl(var(--foreground))' },
])

const structuredCodeTheme = EditorView.theme({
  '&': {
    backgroundColor: 'transparent',
    color: 'hsl(var(--foreground))',
    // Follow the shared font preference without rebuilding editor state.
    // 跟随共享字号偏好，不重建编辑器状态。
    fontSize: '0.75rem',
  },
  '&.cm-focused': {
    outline: 'none',
  },
  '.cm-scroller': {
    fontFamily:
      'ui-monospace, SFMono-Regular, SFMono-Regular, Menlo, Monaco, Consolas, Liberation Mono, monospace',
    overflow: 'auto',
  },
  '.cm-gutters': {
    backgroundColor: 'transparent',
    border: 'none',
    color: 'hsl(var(--muted-foreground))',
  },
  '.cm-content': {
    paddingBlock: '12px',
  },
  '.cm-line': {
    paddingInline: '12px',
  },
  '.cm-activeLine': {
    backgroundColor: 'hsl(var(--accent) / 0.55)',
  },
  '.cm-activeLineGutter': {
    backgroundColor: 'transparent',
  },
  '.cm-selectionBackground, ::selection': {
    backgroundColor: 'hsl(var(--accent))',
  },
  '.cm-cursor': {
    borderLeftColor: 'hsl(var(--foreground))',
  },
})

function languageExtension(language: StructuredCodeLanguage): Extension {
  if (language === 'json') {
    return json()
  }
  return []
}

function buildStructuredCodeExtensions(input: {
  language: StructuredCodeLanguage
  readOnly: boolean
  onChange?: (value: string) => void
}): Extension[] {
  // Keep the editor foundation intentionally small so the shared preview stays lightweight.
  // 仅保留轻量的编辑器基础能力，避免共享预览组件变得过重。
  return [
    lineNumbers(),
    history(),
    drawSelection(),
    indentOnInput(),
    highlightActiveLine(),
    syntaxHighlighting(structuredCodeHighlightStyle),
    keymap.of([...defaultKeymap, ...historyKeymap]),
    EditorView.lineWrapping,
    EditorState.readOnly.of(input.readOnly),
    EditorView.editable.of(!input.readOnly),
    EditorView.updateListener.of((update) => {
      if (update.docChanged) {
        input.onChange?.(update.state.doc.toString())
      }
    }),
    structuredCodeTheme,
    languageExtension(input.language),
  ]
}

export default function StructuredCodeEditor(props: StructuredCodeEditorProps) {
  const initialValueRef = useRef(props.value)
  const hostRef = useRef<HTMLDivElement | null>(null)
  const viewRef = useRef<EditorView | null>(null)

  const extensions = useMemo(
    () =>
      buildStructuredCodeExtensions({
        language: props.language || 'text',
        readOnly: props.readOnly ?? true,
        onChange: props.onChange,
      }),
    [props.language, props.onChange, props.readOnly],
  )

  useEffect(() => {
    if (!hostRef.current) {
      return
    }
    const state = EditorState.create({
      doc: initialValueRef.current,
      extensions,
    })
    const view = new EditorView({
      state,
      parent: hostRef.current,
    })
    viewRef.current = view
    return () => {
      view.destroy()
      if (viewRef.current === view) {
        viewRef.current = null
      }
    }
  }, [extensions])

  useEffect(() => {
    const view = viewRef.current
    if (!view) {
      return
    }
    const current = view.state.doc.toString()
    if (current === props.value) {
      return
    }
    // Sync external value changes without recreating the whole editor state.
    // 在不重建整个 editor state 的情况下同步外部 value 变更。
    view.dispatch({
      changes: {
        from: 0,
        to: current.length,
        insert: props.value,
      },
    })
  }, [props.value])

  return (
    <div
      className={cn(
        'max-h-[520px] overflow-auto rounded-[var(--radius)] border border-[hsl(var(--border))] bg-[hsl(var(--secondary))]',
        props.className,
      )}
    >
      <div ref={hostRef} />
    </div>
  )
}
