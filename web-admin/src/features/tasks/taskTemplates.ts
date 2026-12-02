/**
 * Task creation templates and registry helpers.
 * Task 创建模板与注册表辅助函数。
 */

export type TaskExecutableType =
  | 'no-executable'
  | 'binary'
  | 'script'
  | 'container'
  | 'wasm'
  | 'process'

export type TaskUriScheme = 'object' | 'https' | 's3' | 'minio'

export type TaskTemplateId =
  | 'metadata-only'
  | 'binary'
  | 'script'
  | 'container'
  | 'wasm'
  | 'process'

export type TaskTemplatePreset = {
  id: TaskTemplateId
  title: string
  summary: string
  setup_hint: string
  group: 'recommended' | 'advanced'
  executable_type: TaskExecutableType
  source_options: TaskUriScheme[]
  default_advanced_open?: boolean
}

export const TASK_TEMPLATES: TaskTemplatePreset[] = [
  {
    id: 'wasm',
    title: 'WASM',
    summary: 'Run a WebAssembly module from object storage or a remote URI.',
    setup_hint: 'Recommended for managed WASM workloads and the built-in sample packaging flow.',
    group: 'recommended',
    executable_type: 'wasm',
    source_options: ['object', 'https', 's3', 'minio'],
  },
  {
    id: 'metadata-only',
    title: 'Custom',
    summary: 'Create an empty task definition first, then fill runtime or routing details manually.',
    setup_hint: 'Best for expert flows that start from a blank task shell instead of a runnable artifact.',
    group: 'advanced',
    executable_type: 'no-executable',
    source_options: ['object', 'https', 's3', 'minio'],
    default_advanced_open: true,
  },
  {
    id: 'binary',
    title: 'Binary',
    summary: 'Run a compiled binary from object storage or a remote URI.',
    setup_hint: 'Best for packaged native executables with a stable entry binary.',
    group: 'recommended',
    executable_type: 'binary',
    source_options: ['object', 'https', 's3', 'minio'],
  },
  {
    id: 'script',
    title: 'Script',
    summary: 'Run a script artifact referenced from object storage or a remote URI.',
    setup_hint: 'Useful when the runtime or wrapper script is managed outside the control plane.',
    group: 'recommended',
    executable_type: 'script',
    source_options: ['object', 'https', 's3', 'minio'],
  },
  {
    id: 'container',
    title: 'Container',
    summary: 'Attach a container-oriented artifact reference for scheduled execution.',
    setup_hint: 'Use when the task runtime consumes a container image or container bundle reference.',
    group: 'recommended',
    executable_type: 'container',
    source_options: ['object', 'https', 's3', 'minio'],
  },
  {
    id: 'process',
    title: 'Process',
    summary: 'Reference an existing process-style entry with optional executable metadata.',
    setup_hint: 'Use for external process handoff or runtimes that resolve the process target later.',
    group: 'recommended',
    executable_type: 'process',
    source_options: ['object', 'https', 's3', 'minio'],
  },
]

export function resolveTaskTemplateByExecutableType(
  executableType: TaskExecutableType,
): TaskTemplatePreset {
  return (
    TASK_TEMPLATES.find((template) => template.executable_type === executableType) ??
    TASK_TEMPLATES[0]
  )
}

export function resolveTaskTemplateById(templateId: TaskTemplateId): TaskTemplatePreset {
  return TASK_TEMPLATES.find((template) => template.id === templateId) ?? TASK_TEMPLATES[0]
}
