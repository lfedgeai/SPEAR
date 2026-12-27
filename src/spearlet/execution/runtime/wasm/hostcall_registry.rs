//! Shared hostcall registry for the WASM runtime.
//! WASM runtime 的共享 hostcall 注册表。

/// Support policy for one public hostcall.
/// 单个公开 hostcall 的支持策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HostcallSupportPolicy {
    /// The hostcall must be implemented by both Wasmi and WasmEdge backends.
    /// 该 hostcall 必须同时由 Wasmi 与 WasmEdge backend 实现。
    BothRequired,
    /// The hostcall is intentionally implemented only by the Wasmi backend.
    /// 该 hostcall 有意仅由 Wasmi backend 实现。
    #[expect(
        dead_code,
        reason = "Reserved for future public hostcalls that intentionally stay Wasmi-only."
    )]
    WasmiOnly,
    /// The hostcall is intentionally implemented only by the WasmEdge backend.
    /// 该 hostcall 有意仅由 WasmEdge backend 实现。
    #[expect(
        dead_code,
        reason = "Reserved for future public hostcalls that intentionally stay WasmEdge-only."
    )]
    WasmEdgeOnly,
}

#[cfg(test)]
impl HostcallSupportPolicy {
    /// Return whether one backend is expected to implement this hostcall.
    /// 返回某个 backend 是否应该实现该 hostcall。
    pub(crate) fn supports_backend(self, backend: RuntimeWasmBackend) -> bool {
        match (self, backend) {
            (Self::BothRequired, _) => true,
            (Self::WasmiOnly, RuntimeWasmBackend::Wasmi) => true,
            (Self::WasmEdgeOnly, RuntimeWasmBackend::WasmEdge) => true,
            _ => false,
        }
    }

    /// Return a short stable label for diagnostics and tests.
    /// 返回用于诊断与测试的简短稳定标签。
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::BothRequired => "both_required",
            Self::WasmiOnly => "wasmi_only",
            Self::WasmEdgeOnly => "wasmedge_only",
        }
    }
}

/// Runtime backend identity used by hostcall registry parity checks.
/// hostcall registry 对齐校验使用的 runtime backend 标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg(test)]
pub(crate) enum RuntimeWasmBackend {
    /// Wasmi backend.
    /// Wasmi backend。
    Wasmi,
    /// WasmEdge backend.
    /// WasmEdge backend。
    WasmEdge,
}

#[cfg(test)]
impl RuntimeWasmBackend {
    /// Return the stable backend name used in diagnostics.
    /// 返回诊断信息中使用的稳定 backend 名称。
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Wasmi => "wasmi",
            Self::WasmEdge => "wasmedge",
        }
    }
}

/// Declarative metadata for one public runtime hostcall.
/// 单个公开 runtime hostcall 的声明式元数据。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct HostcallSpec {
    /// Import module name exposed to guest code.
    /// 暴露给 guest 代码的 import 模块名。
    pub(crate) module: &'static str,
    /// Import function name exposed to guest code.
    /// 暴露给 guest 代码的 import 函数名。
    pub(crate) name: &'static str,
    /// Backend support contract for this hostcall.
    /// 该 hostcall 的 backend 支持契约。
    pub(crate) support_policy: HostcallSupportPolicy,
}

/// Canonical public `spear` hostcalls exposed by the runtime.
/// runtime 对外暴露的标准 `spear` hostcalls。
const SPEAR_HOSTCALL_SPECS: &[HostcallSpec] = &[
    // Handle-based ProjectFS on both engines / 两个引擎均支持基于句柄的 ProjectFS。
    HostcallSpec {
        module: "spear",
        name: "fs_list",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "fs_stat",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "fs_open",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "fs_read",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "fs_pread",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "fs_seek",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "fs_close",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "fs_abort",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "fs_write",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "fs_mkdir",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "fs_remove",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "fs_move",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "time_now_ms",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "wall_time_s",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "random_i64",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "random_bytes",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "log",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "sleep_ms",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "user_stream_open",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "user_stream_read",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "user_stream_write",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "user_stream_close",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "user_stream_ctl_open",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "user_stream_ctl_read",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "spear_epoll_create",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "spear_epoll_ctl",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "spear_epoll_wait",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "spear_epoll_close",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "spear_fd_ctl",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "rtasr_create",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "rtasr_ctl",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "rtasr_write",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "rtasr_read",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "rtasr_close",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "mic_create",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "mic_ctl",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "mic_read",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "mic_close",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "cchat_create",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "cchat_write_msg",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "cchat_write_json_msg",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "cchat_write_fn",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "cchat_ctl",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "cchat_send",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    // File transcription is available through both runtime bindings.
    // 文件转写通过两个运行时的绑定提供。
    HostcallSpec {
        module: "spear",
        name: "asr_create",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "asr_write",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "asr_ctl",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "asr_send",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "asr_recv",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "asr_close",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "cchat_recv",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
    HostcallSpec {
        module: "spear",
        name: "cchat_close",
        support_policy: HostcallSupportPolicy::BothRequired,
    },
];

/// Return the canonical public `spear` hostcall registry.
/// 返回标准公开 `spear` hostcall 注册表。
pub(crate) fn spear_hostcall_specs() -> &'static [HostcallSpec] {
    SPEAR_HOSTCALL_SPECS
}

/// Return all canonical public `spear` hostcall names.
/// 返回所有标准公开 `spear` hostcall 名称。
pub(crate) fn public_spear_hostcall_names() -> Vec<&'static str> {
    spear_hostcall_specs()
        .iter()
        .map(|spec| spec.name)
        .collect()
}

/// Return the canonical public `spear` hostcalls expected for one backend.
/// 返回某个 backend 预期应支持的标准公开 `spear` hostcall。
#[cfg(test)]
pub(crate) fn expected_hostcall_specs_for_backend(
    backend: RuntimeWasmBackend,
) -> Vec<HostcallSpec> {
    let _known_backends = [RuntimeWasmBackend::Wasmi, RuntimeWasmBackend::WasmEdge];
    spear_hostcall_specs()
        .iter()
        .copied()
        .filter(|spec| spec.support_policy.supports_backend(backend))
        .collect()
}
