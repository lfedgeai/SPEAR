{{/*
Expand the chart name.
展开 Chart 名称。
*/}}
{{- define "spear.name" -}}
{{- .Chart.Name | trunc 63 | trimSuffix "-" -}}
{{- end -}}

{{/*
Create a default fully qualified release name.
生成默认的完整发布名称。
*/}}
{{- define "spear.fullname" -}}
{{- printf "%s-%s" .Release.Name (include "spear.name" .) | trunc 63 | trimSuffix "-" -}}
{{- end -}}

{{/*
Common chart label.
通用 Chart 标签。
*/}}
{{- define "spear.chart" -}}
{{- printf "%s-%s" .Chart.Name .Chart.Version | replace "+" "_" | trunc 63 | trimSuffix "-" -}}
{{- end -}}

{{/*
Common labels shared by all resources.
所有资源共享的通用标签。
*/}}
{{- define "spear.labels" -}}
helm.sh/chart: {{ include "spear.chart" . }}
app.kubernetes.io/name: {{ include "spear.name" . }}
app.kubernetes.io/instance: {{ .Release.Name }}
app.kubernetes.io/version: {{ .Chart.AppVersion | quote }}
app.kubernetes.io/managed-by: {{ .Release.Service }}
{{- end -}}

{{/*
Selector labels for workload identity.
用于工作负载选择器的标签。
*/}}
{{- define "spear.selectorLabels" -}}
app.kubernetes.io/name: {{ include "spear.name" . }}
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end -}}

{{/*
Component-scoped labels.
组件级标签。
*/}}
{{- define "spear.componentLabels" -}}
{{ include "spear.selectorLabels" . }}
app.kubernetes.io/component: {{ .component }}
{{- end -}}

{{/*
Return the SMS fullname.
返回 SMS 的完整名称。
*/}}
{{- define "spear.sms.fullname" -}}
{{- printf "%s-sms" (include "spear.fullname" .) | trunc 63 | trimSuffix "-" -}}
{{- end -}}

{{/*
Return the SPEARlet fullname.
返回 SPEARlet 的完整名称。
*/}}
{{- define "spear.spearlet.fullname" -}}
{{- printf "%s-spearlet" (include "spear.fullname" .) | trunc 63 | trimSuffix "-" -}}
{{- end -}}

{{/*
Return the RustFS fullname.
返回 RustFS 的完整名称。
*/}}
{{- define "spear.rustfs.fullname" -}}
{{- printf "%s-rustfs" (include "spear.fullname" .) | trunc 63 | trimSuffix "-" -}}
{{- end -}}
