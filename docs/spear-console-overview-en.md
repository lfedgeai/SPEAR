# SPEAR Console Overview

SPEAR Console is a lightweight, user-facing web UI served by SMS.

## Access

- URL: `http://<sms-host>:<sms-port>/console`
- Language: use the top-bar selector or Settings for Browser Default, 简体中文, or English. Switching preserves chat drafts and connections; see [UI language preferences](ui-internationalization-en.md).
- Font size: Settings offers Small, Standard, Large, and Extra large, shared with same-origin Admin tabs; see [Shared font size](ui-font-size-en.md).

## Enable/Disable

SPEAR Console is enabled by default (served by SMS HTTP gateway under `/console`). You can disable it via:

- Config file: `enable_console = false`
- Environment: `SMS_ENABLE_CONSOLE=false`
- CLI: `--disable-console` (or `--enable-console`)

## UI Principles (Recommended)

- Keep chat as the primary surface: connection and debugging controls must not compete with the chat window.
- Progressive disclosure: default to a single “Connect” entry; show advanced details only when needed.
- Same-origin by default: avoid asking users to paste base URLs or opaque IDs.
- Clear state: show Connected/Connecting/Disconnected with an actionable disconnect notice; keep the full raw failure reason in session details.
- Converged disconnect UX: when the conversation is `disconnected` or `connecting`, the message textarea and send entry should stay disabled so the UI does not suggest the user can still send input.
- Safe by default: limit concurrent requests, show rate-limit/backpressure errors explicitly.

## Assistant Message Formatting

The backend sends text, not HTML. Console renders accumulated assistant text as CommonMark during streaming and when replaying history. Use backticks for inline code, fenced blocks with an optional language for copyable code, and `>` for quotations. Headings, lists, emphasis and links are supported. Raw HTML is disabled, unsafe link schemes are filtered, and images display only their alternative text without loading resources. User input retains its existing text/code-block presentation; system logs remain plain text.

## Layout

- Top bar: conversation title, endpoint, language selector, connection-state menu (`Connect` / `Disconnect`), and session-details toggle.
- Main area: messages and composer share a centered column up to 760px wide. User messages use subtle bubbles; assistant responses have lighter framing.
- Navigation starts at 240px and supports desktop resizing/collapse. Narrow screens use an icon rail while retaining conversation actions, new chat, and settings.
- Session details are closed by default and mounted only when opened, so closed details make no runtime requests. Reopening refreshes current data. On narrow screens details overlay the right edge; Escape or close restores focus to the toggle.
- Message entry groups voice and send controls. Enter sends, Shift+Enter adds a newline, and IME confirmation does not submit. The slash hint does not add a command palette.
- When the connection drawer or any modal is open, overlay layers should fully capture pointer interaction above the page chrome, including the sidebar/inspector resize handles, so hidden split lines do not still react to hover or drag.

Earlier conceptual wireframe (not the current visual layout): [spear-console-wireframe.svg](diagrams/spear-console-wireframe.svg).

## Controls And Action Popovers

- At Standard size with a 16px browser default, regular buttons are 36px high; secondary copy/more/collapse controls use 32px. Both use 14px labels, 16px SVG icons and 6px corners. Text and control heights scale with the font preference. Voice, send, new chat, settings and top-bar controls share the regular scale.
- Coarse-pointer devices use at least 44px control targets. The top-bar native language selector shares the regular height without changing its keyboard or language-preference behavior.
- [`ConsoleButton`](../web-console/src/components/ConsoleButton.tsx) wraps the shared primitive, with density tokens in [`console-controls.css`](../web-console/src/console-controls.css). Admin button sizes and shared variants remain unchanged; do not add one-off height overrides.
- Conversation and connection actions share [`ActionPopover`](../web-console/src/components/ActionPopover.tsx). Outside pointer/click, focus leaving, Escape, selection, viewport resize and ancestor scroll close the popup. Internal clicks and disabled actions do not. Escape restores trigger focus; selection restores it before invoking the action so a new dialog can own focus.
- Popovers are disclosures with native Tab order and ordinary buttons, not ARIA menus. Fixed positioning avoids sidebar clipping and places the popup above the trigger when space below is insufficient. Delete uses red text with a subtle hover state instead of a solid red block; deletion behavior is unchanged.

## Connection Model

SPEAR Console now exposes endpoint/session as the only user-facing connect model:

1) User selects an endpoint from the searchable endpoint list in the “Start a chat” dialog.
2) Console connects directly to `wss://<sms-host>:<sms-port>/e/{endpoint}/ws`.
3) Console exchanges SSF frames with SMS via WebSocket.
   - On `open`, Console sends SSF v1 CTRL(OPEN) frames (`msgType=1`) for every `stream_id` it plans to use. DATA/COMMIT is not allowed before CTRL(OPEN) (no backward compatibility).
   - Text input (default `stream_id=1`): send one or more DATA frames (`msgType=2`), then a COMMIT frame (`msgType=3`) to mark the end of the input segment.
   - Voice input (optional `stream_id=2`): on press start send CTRL(UTTERANCE_BEGIN), keep sending DATA(audio chunks), and on release send COMMIT. Full spec: [spear-console-voice-input-design-en.md](./spear-console-voice-input-design-en.md).

External Console clients no longer connect by `execution_id`. If an operator needs to inspect a specific execution, they should use admin/observability surfaces instead of directly attaching to that run.

### Multi-Client Concurrency (Same Endpoint Session)

- Supported: multiple WebSocket clients can connect to the same endpoint-facing SMS entrypoint.
- Implementation: SMS keeps a single internal upstream WS to the selected execution and rewrites/routes `stream_id` per client to avoid collisions (most clients use `stream_id=1`).
- Note: connecting multiple clients directly to the internal spearlet execution `/streams/ws` is not recommended; that path is reserved for SMS-internal bridging.

## Information Display

SPEAR Console keeps the main chat surface focused while the right-side Inspector now shows:

- current connection target and status
- recent gateway sessions for the selected task/endpoint
- recent trigger activity for the selected session
- retention hints when the runtime read model is only a bounded hot view
- a deep link to the full Admin runtime inspector for task-scoped debugging

While open, the Inspector refreshes its task-scoped runtime summary again after the connection reaches `connected`, so the first session/trigger created by the endpoint gateway does not get hidden behind an earlier pre-connect empty snapshot.

Task/session/trigger identifiers are visually shortened; tooltips, accessible names and clipboard values retain the full identifier. Clipboard failure exposes selectable full text. Streams, voice and errors use expandable sections; active errors open by default. Only messages explicitly marked `system` collapse. Guest assistant output is never reclassified based on words such as “Connected”; raw text and fenced code, including trailing newlines, are preserved.

The text composer currently enforces one in-flight assistant turn per conversation. While an assistant reply is still streaming, the input box stays editable but `Send` is disabled until the current turn finishes or the user cancels the connection. This matches the current single text stream model and avoids misbinding streamed chunks to the wrong placeholder bubble.

For server-pushed assistant output that does not start from a local `Send` action (for example RTASR transcript lines written by the running guest), Console now reuses the latest streaming assistant bubble until the matching COMMIT arrives. This keeps multi-chunk output such as `[hh:mm:ss] ` + transcript body inside one assistant turn instead of splitting it into multiple bubbles.

## Shared Frontend Styling

- Console and Admin share base tokens from [`theme.css`](../packages/web-ui/src/theme.css). Console overrides paired light/dark surface and accent tokens locally for a charcoal/green chat-focused palette; Admin is unchanged.
- Shared theme tokens now also cover semantic state and surface tokens used by Console, such as success/warning colors, overlay tone, and shadow color, so dark/light switching stays visually coherent beyond the base background/foreground pair.
- Console and Admin also share the same theme-mode application hook: `packages/web-ui/src/theme-mode.ts`, which keeps `class`, `data-theme`, `color-scheme`, and persisted theme state aligned.
- Console consumes `Button`, `Input`, `Textarea`, `Card` and `Select` through the [shared package exports](../packages/web-ui/package.json), not Admin source paths.
- Console and Admin now also share a frontend Vitest jsdom helper at `frontend-test/jsdom-polyfills.ts`, so browser-geometry fallbacks used by editor-style components remain centralized across the two apps.
- Console components should prefer explicit typed props with parameter destructuring, especially when passing callbacks and refs, so newer React hook lint rules can distinguish normal props from ref objects during render.
- Conversation selection should be derived from stored state or the first available conversation during render, instead of using a synchronous `useEffect` fallback that immediately calls `setState`.
- Voice controls in Console should also reuse the shared button language where possible, so microphone actions, split controls, and mode menus stay visually aligned with Admin controls.
- Both applications import the shared theme entry and use the same theme preference; Console's local palette is applied afterward.
- Header status chips should follow the shared radius language as well, avoiding pill-only shapes when surrounding controls use the Admin box radius.
- Auxiliary labels such as sidebar eyebrows, section labels, and panel captions should keep the same restrained weight and tracking rhythm as Admin secondary text.
- Supporting text and diagnostic values use a 12px baseline; chat body uses 14–15px with relaxed line height. Empty-state headings provide a clearer visual entry point.
- Styles are split by responsibility: [`console-layout.css`](../web-console/src/console-layout.css) owns palette/navigation/header/responsiveness, [`console-chat.css`](../web-console/src/console-chat.css) owns messages/composer, and [`console-inspector.css`](../web-console/src/console-inspector.css) owns details. [`main.css`](../web-console/src/main.css) retains common controls and overlays.
- As shared primitives expand, legacy control-specific utility classes in `web-console/src/main.css` should be removed instead of re-skinned in place.

## Why Selection Dialog

SPEAR Console intentionally hides “SMS base URL” and assumes same-origin to simplify operation and reduce user error.

The selection dialog ensures users pick the correct endpoint without manually copying opaque strings.

## APIs Used (SMS HTTP)

- `GET /api/v1/tasks`
- `GET /api/v1/tasks/{task_id}`
- `GET /api/v1/tasks/{task_id}/gateway-sessions`
- `GET /api/v1/tasks/{task_id}/gateway-sessions/{session_id}`
- `GET /api/v1/tasks/{task_id}/gateway-triggers`
- `GET /e/{endpoint}/ws`

## Troubleshooting

### Console waits forever and SMS logs show 404 Not Found

Typical log:

- `register execution stream client failed ... connect upstream failed ... HTTP 404`

Meaning: SMS accepted the endpoint WebSocket from Console, but failed to establish the upstream WebSocket to spearlet (the internal execution `/streams/ws`). A 404 usually means SMS connected to the wrong host/port.

Check first:

- Node registration fields: `node.ip_address` must not be `0.0.0.0/::`, and `node.http_port` must point to spearlet HTTP gateway.
- Spearlet advertised IP:
  - Local: set `SPEARLET_ADVERTISE_IP=127.0.0.1`
  - Kubernetes: inject `POD_IP` or set `SPEARLET_ADVERTISE_IP=<reachable pod/service IP>`

### Console disconnects but no failure reason is visible

Console persists unexpected WebSocket close details into `conn_error`. The header offers a reconnect notice and an Errors entry; the Inspector displays the complete raw reason. Reconnect reuses the retained endpoint through the existing transport, without adding an automatic retry loop.

The [connection hook](../web-console/src/hooks/useSpearConnection.ts) owns a client and the current local reply ID per conversation. Changing the selected chat does not transfer its connection. Replacing or closing a socket retires its callbacks; unmount releases all clients. A frame captures its target before React applies the [message transition](../web-console/src/models/assistantTurn.ts). This protects against callbacks from retired connections; it does not add a wire-level turn ID to untagged SSF frames on the same socket.

The connection drawer focuses endpoint search on open. Tab stays within the drawer; Escape dismisses it and restores focus to the opener if it still exists.

Expected behavior:

- Manual disconnect keeps the UI quiet and clears the previous connection error.
- Manual disconnect also clears the current `endpoint` target, so the next `Connect` flow must select an endpoint again.
- Abnormal close with a close-frame reason shows `websocket disconnected (code <code>): <reason>`.
- Abnormal close without a reason shows a fallback such as `connection closed unexpectedly`.
- Auto reconnect only applies when the conversation is disconnected without an error payload and still retains a connection target.

Server-side observability:

- SMS logs client close frames from `stream_ws_proxy` with `close_code` and `close_reason`.
- spearlet/runtime failures may still appear earlier in spearlet logs; SMS close logs help correlate the frontend disconnect with the downstream close sequence.

## Regression Tests

- [Control tests](../web-console/src/components/ConsoleControls.test.tsx): density/props/ref forwarding, outside and keyboard dismissal, focus ownership, disabled actions, connection actions and listener cleanup. Pixel geometry and touch targets require real-browser verification.
- [Presentation tests](../web-console/src/components/ConsolePresentation.test.tsx): role-based disclosure, original text/code, ID copying and failures, independent navigation actions, connection controls.
- [Composer tests](../web-console/src/components/Composer.test.tsx): connection/streaming gates and IME/multiline Enter.
- [App integration](../web-console/src/language.test.tsx): language, socket/draft preservation, on-demand details, focus return and retained-endpoint reconnect.
- [Inspector tests](../web-console/src/components/Inspector.test.tsx): runtime data, retention and refresh.
