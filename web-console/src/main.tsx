// Entry for SPEAR Console.
// SPEAR Console 入口文件。

import React from 'react'
import ReactDOM from 'react-dom/client'
import App from './App'
import './index.css'
import './main.css'
import { startLanguageSync } from './i18n'
import { startFontSizeSync } from '@spear/web-ui/font-size'

// Language updates never recreate the conversation store or stream connection.
// 语言更新不重建会话存储或流连接。
const stopLanguageSync = startLanguageSync('console')
const stopFontSizeSync = startFontSizeSync()
if (import.meta.hot) import.meta.hot.dispose(() => {
  stopLanguageSync()
  stopFontSizeSync()
})

ReactDOM.createRoot(document.getElementById('root')!).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
)
