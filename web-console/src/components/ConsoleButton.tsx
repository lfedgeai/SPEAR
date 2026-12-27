import { forwardRef } from 'react'
import { Button, type ButtonProps } from '@spear/web-ui/button'
import { cn } from '@spear/web-ui/cn'

/** Console styling hooks only; density and variants belong to the shared button.
 * 仅保留 Console 样式标记；密度与外观变体由共享按钮负责。 */
export const ConsoleButton = forwardRef<HTMLButtonElement, ButtonProps>(
  ({ size = 'default', className, ...props }, ref) => (
    <Button
      {...props}
      ref={ref}
      size={size}
      className={cn('cw-control', `cw-control-${size}`, className)}
    />
  ),
)

ConsoleButton.displayName = 'ConsoleButton'
