/**
 * Object domain types used by the Web Admin.
 * Web Admin 使用的对象域类型。
 */

export type ObjectState = 'ready' | 'deleting'

export type ObjectSource = 'user_uploaded' | 'execution_artifact'

export type ObjectKind = 'generic_file' | 'executable_wasm' | 'capture_artifact'

export type ObjectUsage = 'task_executable'

export type ObjectExecutableType = 'binary' | 'script' | 'container' | 'wasm' | 'process'

export type ObjectClassification = {
  /** Logical source of this object / 该对象的逻辑来源 */
  source: ObjectSource
  /** Logical kind of this object / 该对象的逻辑类型 */
  kind: ObjectKind
  /** Task executable types supported by this object / 该对象支持的任务可执行类型集合 */
  taskExecutableTypes: ObjectExecutableType[]
}

export type ObjectConsumerKind = 'task_executable' | 'project_file'

export type ObjectConsumerStatus = 'active'

export type ObjectConsumer = {
  /** Consumer kind currently exposed by the backend / 后端当前暴露的使用者类型 */
  kind: ObjectConsumerKind
  /** Stable consumer identifier / 稳定的使用者标识 */
  consumerId: string
  /** Human-readable display name / 面向用户的展示名称 */
  consumerDisplayName: string
  /** Lifecycle status of the consumer relationship / 使用关系的生命周期状态 */
  consumerStatus: ObjectConsumerStatus
  /** Referencing task identifier when the consumer is a task / 当使用者是 task 时的任务标识 */
  taskId?: string
  /** Referencing Project for file grants / 文件授权所属的 Project */
  projectId?: string
  /** Referencing task name when available / 可用时的引用任务名称 */
  taskName?: string
  /** Public task status string / 对外展示的任务状态字符串 */
  taskStatus?: string
  /** Referencing task endpoint when available / 可用时的引用任务 endpoint */
  endpoint?: string
}

export type ObjectSummary = {
  /** Logical object key / 逻辑对象键 */
  key: string
  /** Optional display name from the current backend adapter / 当前后端适配层提供的可选展示名 */
  name?: string
  /** Object size in bytes / 对象大小（字节） */
  size: number
  /** Object checksum when available / 对象校验和（如可用） */
  checksum?: string
  /** Reference count when available / 引用计数（如可用） */
  refCount?: number
  /** Whether the object is pinned / 对象是否被固定 */
  pinned?: boolean
  /** Object lifecycle state / 对象生命周期状态 */
  state: ObjectState
  /** Updated timestamp in epoch seconds / 更新时间戳（秒） */
  updatedAt?: number
  /** Free-form metadata / 扩展元数据 */
  metadata?: Record<string, unknown>
  /** Stable source/kind classification / 稳定的来源与类型分类 */
  classification?: ObjectClassification
}

export type ObjectDetail = ObjectSummary & {
  /** Created timestamp in epoch seconds / 创建时间戳（秒） */
  createdAt?: number
  /** Number of active object consumers / 活跃对象使用者数量 */
  activeConsumerCount?: number
  /** Whether normal delete is currently blocked / 当前普通删除是否被阻断 */
  blockingDelete?: boolean
  /** Consumer kinds currently referencing this object / 当前引用该对象的使用者类型 */
  consumerKinds?: ObjectConsumerKind[]
  /** Raw backend payload for troubleshooting / 用于排障的原始后端载荷 */
  raw?: Record<string, unknown>
}

export type ListObjectsParams = {
  /** Optional prefix or fuzzy query / 可选前缀或模糊查询 */
  prefix?: string
  /** Optional source filter / 可选来源过滤 */
  source?: ObjectSource
  /** Optional kind filter / 可选类型过滤 */
  kind?: ObjectKind
  /** Optional usage filter / 可选用途过滤 */
  usage?: ObjectUsage
  /** Optional task executable type filter / 可选 task executable type 过滤 */
  executableType?: ObjectExecutableType
  /** Maximum items per page / 每页最大条数 */
  limit?: number
  /** Opaque page token / 不透明分页令牌 */
  pageToken?: string
}

export type ListObjectsResult = {
  /** Returned object summaries / 返回的对象摘要 */
  items: ObjectSummary[]
  /** Continuation token when more results exist / 存在更多结果时的续页令牌 */
  nextPageToken?: string
  /** Total items when available / 可用时的总数 */
  totalCount?: number
}

export type ObjectConsumersResult = {
  /** Object key used for the lookup / 本次查询使用的对象 key */
  key: string
  /** Active consumers currently referencing the object / 当前引用该对象的活跃使用者 */
  consumers: ObjectConsumer[]
  /** Count of active consumers / 活跃使用者数量 */
  activeConsumerCount: number
  /** Whether deletion is blocked by those consumers / 是否被这些使用者阻断删除 */
  blockingDelete: boolean
}
