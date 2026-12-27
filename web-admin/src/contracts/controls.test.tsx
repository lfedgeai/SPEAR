// Shared styling must preserve native form semantics in both applications.
// 共享样式必须保留两个应用的原生表单语义。
import { createRef } from 'react'
import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import '@testing-library/jest-dom/vitest'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { Button } from '@spear/web-ui/button'
import { Input } from '@spear/web-ui/input'
import { Select } from '@spear/web-ui/select'
import { Textarea } from '@spear/web-ui/textarea'

afterEach(cleanup)

describe('Shared controls', () => {
  it.each(['default', 'sm', 'icon', 'icon-sm'] as const)(
    'exposes shared density and native behavior for %s buttons', size => {
      const ref = createRef<HTMLButtonElement>()
      const click = vi.fn()
      const { rerender } = render(
        <Button ref={ref} size={size} onClick={click} aria-label="Run">Run</Button>,
      )
      const button = screen.getByRole('button', { name: 'Run' })
      expect(ref.current).toBe(button)
      expect(button).toHaveAttribute('type', 'button')
      expect(button).toHaveClass('spear-control', `spear-control-${size}`)
      fireEvent.click(button)
      expect(click).toHaveBeenCalledTimes(1)
      rerender(<Button size={size} type="submit" disabled onClick={click}>Run</Button>)
      expect(button).toHaveAttribute('type', 'submit')
      expect(button).toBeDisabled()
      fireEvent.click(button)
      expect(click).toHaveBeenCalledTimes(1)
    },
  )

  it.each(['default', 'secondary', 'destructive', 'ghost', 'outline'] as const)(
    'keeps custom classes and accessibility for the %s variant', variant => {
      render(<Button variant={variant} className="consumer-hook" aria-pressed>Toggle</Button>)
      const button = screen.getByRole('button', { name: 'Toggle' })
      expect(button).toHaveClass('spear-control', 'consumer-hook')
      expect(button).toHaveAttribute('aria-pressed', 'true')
    },
  )

  it('forwards input, select and textarea refs, values and changes', () => {
    const input = createRef<HTMLInputElement>()
    const select = createRef<HTMLSelectElement>()
    const textarea = createRef<HTMLTextAreaElement>()
    const change = vi.fn()
    render(<>
      <Input ref={input} aria-label="Name" defaultValue="first" onChange={change} />
      <Select ref={select} aria-label="Mode" defaultValue="a" onChange={change}>
        <option value="a">A</option><option value="b">B</option>
      </Select>
      <Textarea ref={textarea} aria-label="Content" defaultValue={'body\n'} onChange={change} />
    </>)
    expect(input.current).toBe(screen.getByRole('textbox', { name: 'Name' }))
    expect(select.current).toBe(screen.getByRole('combobox', { name: 'Mode' }))
    expect(textarea.current).toBe(screen.getByRole('textbox', { name: 'Content' }))
    expect(input.current).toHaveClass('spear-field')
    expect(select.current).toHaveClass('spear-field')
    expect(textarea.current?.value).toBe('body\n')
    fireEvent.change(input.current!, { target: { value: 'second' } })
    fireEvent.change(select.current!, { target: { value: 'b' } })
    fireEvent.change(textarea.current!, { target: { value: 'changed\n' } })
    expect(change).toHaveBeenCalledTimes(3)
    expect(input.current?.value).toBe('second')
    expect(select.current?.value).toBe('b')
    expect(textarea.current?.value).toBe('changed\n')
  })
})
