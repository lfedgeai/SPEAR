import { isValidElement, memo } from 'react'
import Markdown, { type Components } from 'react-markdown'
import { MessageCodeBlock } from './MessageCodeBlock'

const components: Components = {
  pre({ children }) {
    // CommonMark wraps block code in pre > code; inline code stays untouched.
    // CommonMark 使用 pre > code 表示块级代码，行内代码保留默认渲染。
    if (!isValidElement<{ children?: string; className?: string }>(children) ||
        children.type !== 'code') return <pre>{children}</pre>
    return <MessageCodeBlock code={children.props.children ?? ''}
      lang={children.props.className?.replace(/^language-/, '')} />
  },
  img: ({ alt }) => alt ?? null,
  a: ({ href, children }) => href ? <a href={href}>{children}</a> : <>{children}</>,
}

// Render accumulated text only; history and the stream retain their original data.
// 仅渲染累计文本，历史记录与流式协议均保留原始数据。
export const MessageMarkdown = memo(function MessageMarkdown({ text }: { text: string }) {
  return <div className="cw-markdown">
    <Markdown skipHtml components={components}>{text}</Markdown>
  </div>
})
