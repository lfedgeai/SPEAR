// Small shared console glyphs; decorative icons inherit the control's accessible label.
// Console 共用的小图标；装饰图标沿用所属控件的无障碍标签。
const paths = {
  panel: 'M9 4v16M3 4h18v16H3z',
  plus: 'M12 5v14M5 12h14',
  chat: 'M4 4h16v13H9l-5 4z',
  settings: 'M9 3h6l1 3 3 1 2 5-2 5-3 1-1 3H9l-1-3-3-1-2-5 2-5 3-1zM9 12a3 3 0 1 0 6 0 3 3 0 1 0-6 0',
  arrow: 'M12 19V5m-6 6 6-6 6 6',
  close: 'm6 6 12 12M6 18 18 6',
  copy: 'M8 8h12v13H8zM16 8V3H3v13h5',
  chevron: 'm9 5 7 7-7 7',
  more: 'M5 12h.01M12 12h.01M19 12h.01',
  edit: 'm15 4 5 5-11 11H4v-5zM12 7l5 5',
}

export function ConsoleIcon({ name }: { name: keyof typeof paths }) {
  return (
    <svg className="cw-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor"
      strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d={paths[name]} />
    </svg>
  )
}
