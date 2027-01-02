# 重点代码缺陷报告

- 仓库: spear
- 通用检测
- 全仓盘点；370 个实质阅读文件包含完整文件与局部章节，不代表逐行全覆盖。
- 五项重点缺陷：P0 = 0，P1 = 5，P2 = 0。
- 静态审查，未运行 Cargo、Docker、Kubernetes、浏览器或全量测试。无统一变更行数：范围为完整文件，不能将盘点行数当作已审行数。

[完整组织、命名、注释及测试建议](code-review-2027-01-02-zh.md)

[补充：生产与测试代码边界](code-review-2027-01-02-zh.md#test-code-boundaries) | [补充：Code Coverage 治理](code-review-2027-01-02-zh.md#coverage-plan)

## 1. [P1] Kubernetes 状态查询失败被当作执行成功 / Kubernetes status failure is reported as success

[src/spearlet/execution/runtime/kubernetes.rs:588-602](../src/spearlet/execution/runtime/kubernetes.rs#L588-L602)

置信度: 10/10

### 问题描述

存量、条件性功能缺陷。apply 成功后 get_job_status 返回 Err 时，timeout 的结果是 Ok(Err(error))，但 Ok(_) 分支仍调用 new_sync，返回无 error 的 Completed。manager/dispatch.rs 与 outcome.rs 的直接消费者保留此成功结果，默认入口还可能标为 bootstrapped。外层 timeout 的失败分支不能处理内层错误。当前 diff 只增加测试初始化字段，未引入该问题。代码：match completion_result { Ok(_) => ... new_sync(...) }。 / Pre-existing conditional functional defect. After apply succeeds, a status-query error makes timeout return Ok(Err(error)); Ok(_) still calls new_sync, returning Completed without an error. Direct consumers in manager/dispatch.rs and outcome.rs preserve that success and may mark the default entry bootstrapped. The outer-timeout failure branch does not handle inner errors. Current changes only add test initialization fields. Code: match completion_result { Ok(_) => ... new_sync(...) }.

### 问题代码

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

### 修复建议

分别处理 Ok(Ok(()))、Ok(Err(error))、Err(elapsed)，只在第一种情况返回成功；失败保留原因并清理 Job。补 apply 成功而 get 失败的命令边界测试。 / Handle Ok(Ok(())), Ok(Err(error)) and Err(elapsed) separately. Only the first succeeds; retain failure causes and clean the Job. Cover apply-success/get-failure at the command boundary.

## 2. [P1] AbortWrite 失败后丢失写身份，重试误报清理成功 / Failed AbortWrite loses the identity needed for retry

[src/spearlet/task_files.rs:203-217](../src/spearlet/task_files.rs#L203-L217)

置信度: 10/10

### 问题描述

本轮新增、条件性功能缺陷。runtime.remove 在 AbortWrite await 前删除并停止本地写。若请求在服务端处理前失败，远端仍 OPEN/PREPARED；Wasm fs_abort 保留 FD，MCP 也允许同句柄重试。第二次 get 找不到写身份，转发普通 Abort；SMS rpc.rs:62-76,210-218 仅清理读句柄且不存在也返回 success，持久写会话未被取消。owner cleanup/过期仅是兜底，不能证明此调用成功。代码：runtime.remove(handle_id); ...abort_write(...).await?。 / Introduced conditional functional defect. runtime.remove deletes/stops the local write before awaiting AbortWrite. If the request fails before server handling, the remote session stays OPEN/PREPARED while Wasm retains the FD and MCP can retry it. A second get misses and routes to ordinary Abort, whose SMS implementation only cleans read handles and succeeds on absence. Owner cleanup/expiry are fallbacks, not proof that this call succeeded. Code: runtime.remove(handle_id); ...abort_write(...).await?.

### 问题代码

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

### 修复建议

停止本地写入并释放可释放缓冲，但保留有界、绑定可信归属的待取消身份，直到远端终态确认。不能仅保留已 cancel 的 Write，因为 get 会将其按 expired 删除。补首个 AbortWrite 未到服务端、第二次成功的测试，断言两次都是写控制调用、最终 ABORTED、无发布。 / Stop local writes and release releasable buffers while retaining a bounded trusted-owner cancellation identity until remote terminal confirmation. Retaining only a cancelled Write is insufficient because get removes expired entries. Test first-call failure before server handling followed by success, asserting both calls use write control, final ABORTED state and no publication.

## 3. [P1] test-ui 按端口终止非本次运行拥有的进程 / test-ui kills processes it does not own

[Makefile:333-343](../Makefile#L333-L343)

置信度: 10/10

### 问题描述

存量、条件性功能缺陷。存在 lsof 且同用户外部服务占用 8080/8081 时，test-ui 在启动任何本次测试服务前通过 lsof -ti tcp:PORT 取得 PID 并直接 kill，未验证本次运行所有权；325-330 的 pgrep 同样没有所有权验证。真实外部进程被终止，不是测试简化或风格问题。当前 Makefile diff 的 E2E 入口改动未引入该问题。代码：PID=$$(lsof -ti tcp:8081 ...); kill $$PID。 / Pre-existing conditional functional defect. With lsof installed and a same-user foreign service on 8080/8081, test-ui finds the PID and sends TERM before starting any service of its own, without run-ownership checks. The pgrep branch also lacks ownership. This terminates real external processes and is not test simplification or style. Current E2E entrypoint edits did not introduce it. Code: PID=$$(lsof -ti tcp:8081 ...); kill $$PID.

### 问题代码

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

### 修复建议

只清理本次启动并保存的 PID/Child；使用动态端口或在端口占用时明确失败。补外部进程占用 8080/8081 时不向其发信号的包装层测试。 / Clean only PID/Child objects started and retained by this run. Use dynamic ports or fail explicitly on occupation. Test that foreign port occupants receive no signal.

## 4. [P1] Kubernetes 非空环境变量生成非法 env 层级 / Nonempty Kubernetes environment generates invalid YAML

[src/spearlet/execution/runtime/kubernetes.rs:324-343](../src/spearlet/execution/runtime/kubernetes.rs#L324-L343)

置信度: 10/10

### 问题描述

存量、条件性功能缺陷。非空 global_environment 或 headers 会生成六空格 env，而 containers[0] 的属性在模板中为八空格。env 落到 PodSpec 层，后续 resources 又破坏 env 列表；execute 直接送 kubectl apply。普通 TEST=value 即足够触发。Ruby/Psych 对同缩进最小片段报告 did not find expected '-' indicator；未运行 Kubernetes 或完整 Job。现有清单测试两张 map 为空且只检查子串。当前 diff 只增加测试配置字段。代码：format!("      env:\n{}", env_vars.join("\n"))。 / Pre-existing conditional functional defect. Nonempty global_environment or headers emit env at six spaces, while containers[0] fields use eight. env lands at PodSpec level and subsequent resources also breaks its list; execute sends this to kubectl apply. Ordinary TEST=value is sufficient. Ruby/Psych rejected a same-indentation minimal fragment with did not find expected '-' indicator; Kubernetes/full Job execution was not performed. Existing manifest tests use empty maps and substring assertions. Current changes only add test config fields.

### 问题代码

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

### 修复建议

结构化构造 Job 并序列化为 JSON/YAML，将 env 放到 spec.template.spec.containers[0].env，同时处理转义。测试非空 global_environment、非空 headers、引号/换行值的解析后结构。 / Build and serialize a structured Job as JSON/YAML, place env at spec.template.spec.containers[0].env and handle escaping. Assert parsed structure with nonempty global_environment, headers and quoted/multiline values.

## 5. [P1] 写会话回收后 pending 永远无法在页面内解除 / Forgotten write sessions leave pending locked

[web-admin/src/features/projects/ProjectFsBrowser.tsx:94-100](../web-admin/src/features/projects/ProjectFsBrowser.tsx#L94-L100)

置信度: 10/10

### 问题描述

本轮新增、条件性功能缺陷。commit 响应丢失后 pending 保留；SMS 实际维护链会在结果保留期后 forget_session。缺失会话的 status 与 abort 均 NotFound，经 HTTP 映射成 404。Retry 将其包装 PendingWriteError，Cancel 同样进入只设置 error 的 catch；pending 只在 await 成功后清除。busy 虽复位，disabled=busy||!!pending 仍禁用刷新、导航和操作，只能离开或整页刷新规避。终态默认保留 300 秒，活动会话先过期再进入保留期。代码：if (abort) await fsAbortWrite(...); else await pending.retry(...); pendingRef.current = null。 / Introduced conditional functional defect. A lost commit response retains pending; real SMS maintenance forgets terminal sessions after retention. Both status and abort then return NotFound mapped to HTTP 404. Retry wraps this in PendingWriteError and Cancel only sets error; pending clears only after successful await. busy resets but disabled=busy||!!pending still blocks refresh, navigation and actions, requiring leave/reload as a workaround. Default terminal retention is 300 seconds; active sessions expire before entering retention.

### 问题代码

```tsx
      if (abort) await fsAbortWrite(pending.project, pending.writeId)
      else await pending.retry(controller.signal)
      if (!mounted.current) return
      pendingRef.current = null; setPending(null)
      if (abort) setError(i18n.t('projects:message_write_cancelled'))
      await refresh()
    } catch (e) { if (mounted.current) setError(message(e)) }
```

### 修复建议

区分临时失败、已知终态、已遗忘结果，提供显式确认退出未知状态并刷新目录的入口；保留可能已发布提示，不重放 append，不将 404 当保存成功。补 pending 等到回收后 Retry/Cancel 均 404 的组件测试。 / Distinguish transient failures, known terminal states and forgotten results. Offer explicit acknowledgement to exit unknown state and refresh, retain the possible-publication warning, never replay append or treat 404 as save success. Test pending after retention with both Retry and Cancel returning 404.
