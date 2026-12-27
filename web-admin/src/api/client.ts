type ApiError = {
  /** HTTP status code / HTTP 状态码 */
  status: number
  /** Error message from server or synthesized message / 服务端错误信息或本地拼接信息 */
  message: string
}

/**
 * Read admin token from browser storage.
 * 从浏览器存储读取管理端 token。
 */
export function getAdminToken() {
  return localStorage.getItem('ADMIN_TOKEN') || ''
}

/**
 * Fetch an authenticated response from SMS Web Admin API.
 * 从 SMS Web Admin API 获取已认证请求的响应。
 */
export async function fetchResponse(path: string, init?: RequestInit): Promise<Response> {
  const baseUrl = (import.meta.env.VITE_SMS_ADMIN_BASE_URL as string | undefined) || ''
  const url = baseUrl ? `${baseUrl}${path}` : path

  const token = getAdminToken()
  const headers = new Headers(init?.headers)
  if (token) headers.set('Authorization', `Bearer ${token}`)

  const resp = await fetch(url, { ...init, headers })
  if (!resp.ok) {
    const text = await resp.text().catch(() => '')
    throw { status: resp.status, message: text || `HTTP ${resp.status}` } satisfies ApiError
  }
  return resp
}

/** Share authentication and errors for JSON and binary transfers.
 * JSON 与二进制传输复用认证和错误处理。 */
export async function fetchJson<T>(path: string, init?: RequestInit): Promise<T> {
  return (await (await fetchResponse(path, init)).json()) as T
}
