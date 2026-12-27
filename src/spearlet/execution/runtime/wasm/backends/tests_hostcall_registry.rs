use crate::spearlet::execution::runtime::wasm::hostcall_registry;
use std::collections::BTreeSet;

#[cfg(feature = "wasmedge")]
use super::wasmedge_hostcalls_impl;
#[cfg(feature = "wasmi")]
use super::wasmi;

fn expected_backend_hostcalls(
    backend: hostcall_registry::RuntimeWasmBackend,
) -> BTreeSet<&'static str> {
    hostcall_registry::expected_hostcall_specs_for_backend(backend)
        .iter()
        .map(|spec| spec.name)
        .collect()
}

#[cfg(feature = "wasmedge")]
fn current_backend_hostcalls() -> BTreeSet<&'static str> {
    wasmedge_hostcalls_impl::registered_hostcall_names()
        .iter()
        .copied()
        .collect()
}

#[cfg(feature = "wasmi")]
fn current_backend_hostcalls() -> BTreeSet<&'static str> {
    wasmi::registered_hostcall_names().iter().copied().collect()
}

#[cfg(feature = "wasmedge")]
fn current_backend() -> hostcall_registry::RuntimeWasmBackend {
    hostcall_registry::RuntimeWasmBackend::WasmEdge
}

#[cfg(feature = "wasmi")]
fn current_backend() -> hostcall_registry::RuntimeWasmBackend {
    hostcall_registry::RuntimeWasmBackend::Wasmi
}

fn hostcall_policy_label(name: &str) -> Option<&'static str> {
    hostcall_registry::spear_hostcall_specs()
        .iter()
        .find(|spec| spec.name == name)
        .map(|spec| spec.support_policy.label())
}

fn format_hostcall_names_with_policy(names: &[&'static str]) -> Vec<String> {
    names
        .iter()
        .map(|name| match hostcall_policy_label(name) {
            Some(policy) => format!("{} ({})", name, policy),
            None => format!("{} (unregistered)", name),
        })
        .collect()
}

#[test]
fn test_registered_backend_hostcalls_match_registry() {
    let backend = current_backend();
    let expected = expected_backend_hostcalls(backend);
    let actual = current_backend_hostcalls();

    let missing = expected.difference(&actual).copied().collect::<Vec<_>>();
    let extra = actual.difference(&expected).copied().collect::<Vec<_>>();

    assert!(
        missing.is_empty() && extra.is_empty(),
        "hostcall registry mismatch for {} backend; expected policies: missing {:?}; unexpected {:?}",
        backend.label(),
        format_hostcall_names_with_policy(&missing),
        format_hostcall_names_with_policy(&extra)
    );
}
