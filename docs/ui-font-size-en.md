# Shared Font Size

## Usage

Admin's Settings page and Console's Settings dialog offer the same Font size selector:

| Option | Browser default font size |
| --- | --- |
| Small | 87.5% |
| Standard (default) | 100% |
| Large | 112.5% |
| Extra large | 125% |

Changes apply immediately, without Save or a reload. Standard preserves the previous visual scale. Browser font preferences and native zoom remain available.

The preference belongs to this browser, not an SMS server or account. Both applications and other tabs synchronize only when their origin matches, including protocol, hostname, and port. Different development ports do not share storage. Refresh restores the selection from localStorage key `SP_FONT_SIZE`; missing or invalid values use Standard. If storage is blocked, changing size still works on the current page, but persistence and cross-tab synchronization are unavailable.

Changing font size does not remount Admin forms or Console, discard unsaved settings or chat drafts, or reconnect the chat socket. Language and theme remain separate preferences.

## Architecture

- [Shared runtime](../packages/web-ui/src/font-size.ts) owns validation, persistence, same-page subscriptions, and application of a percentage font size to the document root.
- [Shared selector](../packages/web-ui/src/FontSizePreference.tsx) uses a labelled native select and `useSyncExternalStore`; both applications reuse this component and the common bilingual catalog.
- Each application initializes synchronization before React mounts and removes its storage listener during hot-module disposal. Receiving storage events never writes back, avoiding feedback loops.
- Existing Tailwind typography already uses `rem`. Console font tokens, remaining pixel-based text classes, and the structured code editor now use equivalent `rem` values. No CSS zoom, transform, extra cache, or server API is introduced.
- Shared control heights and line height follow the root font size. Touch targets remain at least 44px, even at Small. Admin header actions can wrap; Console modal bodies scroll in short viewports so the footer stays reachable.

With the browser's usual 16px default, root sizes are 14/16/18/20px. A 14px label at Standard becomes 12.25/14/15.75/17.5px. The ratios, not a hard-coded 16px root, are the contract.

## Validation

- [Runtime tests](../web-admin/src/contracts/font-size.test.ts) cover all sizes, invalid values, restore without write-back, subscriptions, denied/revoked storage, clear/removal events, and listener cleanup.
- [Admin integration tests](../web-admin/src/features/settings/SettingsPage.test.tsx) cover the real selector, synchronization, bilingual labels, and preserved unsaved settings without server writes.
- [Console integration tests](../web-console/src/language.test.tsx) cover continued streaming, unchanged socket identity, and preserved draft/user content while preferences change.
- Production builds and browser checks complement jsdom tests: four computed font sizes, both synchronization directions, refresh, Standard reset, and enlarged controls in narrow/short viewports.

Browser layout checks use an isolated origin with API fixtures. They do not validate live model services or production backend data. Related: [UI language preferences](ui-internationalization-en.md).
