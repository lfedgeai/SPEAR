# Priority Code Findings

- Repository: spear
- General Review
- Repository inventory; 370 substantive file reads include full files and selected sections, not exhaustive line-by-line coverage.
- Five priority findings: P0 = 0, P1 = 5, P2 = 0.
- Static review; no Cargo, Docker, Kubernetes, browser or full-suite execution. No aggregate changed-line count applies to this full-file scope; inventoried lines are not inspected lines.

[Full organization, naming, documentation and testing advice](code-review-2027-01-02-en.md)

[Supplement: Production/Test Boundaries](code-review-2027-01-02-en.md#test-code-boundaries) | [Supplement: Code Coverage](code-review-2027-01-02-en.md#coverage-plan)

## 1. [P1] Kubernetes status failure is reported as success

[src/spearlet/execution/runtime/kubernetes.rs:588-602](../src/spearlet/execution/runtime/kubernetes.rs#L588-L602)

Confidence: 10/10

### Description

Pre-existing conditional functional defect. After apply succeeds, a status-query error makes timeout return Ok(Err(error)); Ok(_) still calls new_sync, returning Completed without an error. Direct consumers in manager/dispatch.rs and outcome.rs preserve that success and may mark the default entry bootstrapped. The outer-timeout failure branch does not handle inner errors. Current changes only add test initialization fields. Code: match completion_result { Ok(_) => ... new_sync(...) }.

### Code Excerpt

```rust
        match completion_result {
            Ok(_) => {
                // Job completed successfully, get logs
                // 作业成功完成，获取日志
                let logs = self.get_job_logs(&job_name).await.unwrap_or_default();

                // Clean up job
                // 清理作业
                let _ = self.delete_job(&job_name).await;

                Ok(RuntimeExecutionResponse::new_sync(
                    context.execution_id,
                    logs.into_bytes(),
                    duration_ms,
                ))
```

### Recommendation

Handle Ok(Ok(())), Ok(Err(error)) and Err(elapsed) separately. Only the first succeeds; retain failure causes and clean the Job. Cover apply-success/get-failure at the command boundary.

## 2. [P1] Failed AbortWrite loses the identity needed for retry

[src/spearlet/task_files.rs:203-217](../src/spearlet/task_files.rs#L203-L217)

Confidence: 10/10

### Description

Introduced conditional functional defect. runtime.remove deletes/stops the local write before awaiting AbortWrite. If the request fails before server handling, the remote session stays OPEN/PREPARED while Wasm retains the FD and MCP can retry it. A second get misses and routes to ordinary Abort, whose SMS implementation only cleans read handles and succeeds on absence. Owner cleanup/expiry are fallbacks, not proof that this call succeeded. Code: runtime.remove(handle_id); ...abort_write(...).await?.

### Code Excerpt

```rust
    pub(crate) async fn abort(&self, handle_id: &str) -> Result<FsOperationResult, Status> {
        if let Ok(write) = self.runtime.get(&self.identity, &self.endpoint, handle_id) {
            self.runtime.remove(handle_id);
            self.client
                .clone()
                .abort_write(timed(write.handle.clone()))
                .await?;
            return Ok(FsOperationResult { success: true });
        }
        Ok(self
            .client
            .clone()
            .abort(timed(self.handle_request(handle_id)))
            .await?
            .into_inner())
```

### Recommendation

Stop local writes and release releasable buffers while retaining a bounded trusted-owner cancellation identity until remote terminal confirmation. Retaining only a cancelled Write is insufficient because get removes expired entries. Test first-call failure before server handling followed by success, asserting both calls use write control, final ABORTED state and no publication.

## 3. [P1] test-ui kills processes it does not own

[Makefile:333-343](../Makefile#L333-L343)

Confidence: 10/10

### Description

Pre-existing conditional functional defect. With lsof installed and a same-user foreign service on 8080/8081, test-ui finds the PID and sends TERM before starting any service of its own, without run-ownership checks. The pgrep branch also lacks ownership. This terminates real external processes and is not test simplification or style. Current E2E entrypoint edits did not introduce it. Code: PID=$$(lsof -ti tcp:8081 ...); kill $$PID.

### Code Excerpt

```makefile
		if command -v lsof >/dev/null 2>&1; then \
			PID=$$(lsof -ti tcp:8081 2>/dev/null || true); \
			if [ -n "$$PID" ]; then \
				echo -e "$(YELLOW)⚠️ stopping process on :8081 (pid=$$PID) / 停止占用8081端口进程$(NC)"; \
				kill $$PID >/dev/null 2>&1 || true; \
				sleep 1; \
			fi; \
			PID=$$(lsof -ti tcp:8080 2>/dev/null || true); \
			if [ -n "$$PID" ]; then \
				echo -e "$(YELLOW)⚠️ stopping process on :8080 (pid=$$PID) / 停止占用8080端口进程$(NC)"; \
				kill $$PID >/dev/null 2>&1 || true; \
```

### Recommendation

Clean only PID/Child objects started and retained by this run. Use dynamic ports or fail explicitly on occupation. Test that foreign port occupants receive no signal.

## 4. [P1] Nonempty Kubernetes environment generates invalid YAML

[src/spearlet/execution/runtime/kubernetes.rs:324-343](../src/spearlet/execution/runtime/kubernetes.rs#L324-L343)

Confidence: 10/10

### Description

Pre-existing conditional functional defect. Nonempty global_environment or headers emit env at six spaces, while containers[0] fields use eight. env lands at PodSpec level and subsequent resources also breaks its list; execute sends this to kubectl apply. Ordinary TEST=value is sufficient. Ruby/Psych rejected a same-indentation minimal fragment with did not find expected '-' indicator; Kubernetes/full Job execution was not performed. Existing manifest tests use empty maps and substring assertions. Current changes only add test config fields.

### Code Excerpt

```rust
        let mut env_vars = Vec::new();
        for (key, value) in &self.runtime_config.global_environment {
            env_vars.push(format!(
                "        - name: {}\n          value: \"{}\"",
                key, value
            ));
        }
        for (key, value) in &execution_context.headers {
            env_vars.push(format!(
                "        - name: HEADER_{}\n          value: \"{}\"",
                key.to_uppercase(),
                value
            ));
        }

        let env_section = if env_vars.is_empty() {
            String::new()
        } else {
            format!("      env:\n{}", env_vars.join("\n"))
        };
```

### Recommendation

Build and serialize a structured Job as JSON/YAML, place env at spec.template.spec.containers[0].env and handle escaping. Assert parsed structure with nonempty global_environment, headers and quoted/multiline values.

## 5. [P1] Forgotten write sessions leave pending locked

[web-admin/src/features/projects/ProjectFsBrowser.tsx:94-100](../web-admin/src/features/projects/ProjectFsBrowser.tsx#L94-L100)

Confidence: 10/10

### Description

Introduced conditional functional defect. A lost commit response retains pending; real SMS maintenance forgets terminal sessions after retention. Both status and abort then return NotFound mapped to HTTP 404. Retry wraps this in PendingWriteError and Cancel only sets error; pending clears only after successful await. busy resets but disabled=busy||!!pending still blocks refresh, navigation and actions, requiring leave/reload as a workaround. Default terminal retention is 300 seconds; active sessions expire before entering retention.

### Code Excerpt

```tsx
      if (abort) await fsAbortWrite(pending.project, pending.writeId)
      else await pending.retry(controller.signal)
      if (!mounted.current) return
      pendingRef.current = null; setPending(null)
      if (abort) setError(i18n.t('projects:message_write_cancelled'))
      await refresh()
    } catch (e) { if (mounted.current) setError(message(e)) }
```

### Recommendation

Distinguish transient failures, known terminal states and forgotten results. Offer explicit acknowledgement to exit unknown state and refresh, retain the possible-publication warning, never replay append or treat 404 as save success. Test pending after retention with both Retry and Cancel returning 404.
