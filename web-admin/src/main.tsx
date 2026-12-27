import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'

import App from '@/app/App'
import '@/index.css'
import { startLanguageSync } from '@/i18n'
import { startFontSizeSync } from '@spear/web-ui/font-size'

// Keep preference listeners outside component lifecycles and clean up during HMR.
// 偏好监听器不依赖组件生命周期，热更新时统一清理。
const stopLanguageSync = startLanguageSync('admin')
const stopFontSizeSync = startFontSizeSync()
if (import.meta.hot) import.meta.hot.dispose(() => {
  stopLanguageSync()
  stopFontSizeSync()
})

const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      refetchOnWindowFocus: false,
      retry: 1,
      staleTime: 10_000,
    },
  },
})

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <QueryClientProvider client={queryClient}>
      <App />
    </QueryClientProvider>
  </StrictMode>,
)
