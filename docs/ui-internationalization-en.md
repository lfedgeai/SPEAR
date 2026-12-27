# UI Language Preferences

## User Experience

Admin and Web Console offer the same language selector in the top bar and Settings. Options are Browser Default, 简体中文, and English. Native language names and a language icon are used instead of country flags. Switching takes effect without a reload.

Settings also offers a [shared font-size preference](ui-font-size-en.md), independent of language and theme.

This is a personal browser preference, not a global SMS setting. `SP_LANGUAGE` stores `auto`, `zh`, or `en` in localStorage. Tabs and both applications share the preference only when served from the same origin (scheme, host, and port). Different origins remain independent.

Explicit selection wins. Browser Default scans `navigator.languages` in order for an English or Chinese language tag, then falls back to English. Chinese variants currently use Simplified Chinese. Invalid or unavailable storage falls back to Browser Default; blocked writes still allow in-memory switching.

## Architecture

- [Shared runtime](../packages/web-ui/src/i18n/runtime.ts) owns one i18next instance, persistence, notifications, browser events, and document language/title.
- [React bindings](../packages/web-ui/src/i18n/react.ts) explicitly use that instance. Language changes do not remount the application.
- [LanguageSelect](../packages/web-ui/src/i18n/LanguageSelect.tsx) and [LanguagePreferences](../packages/web-ui/src/i18n/LanguagePreferences.tsx) are reused by both applications.
- [Admin catalogs](../web-admin/src/i18n/index.ts) are split by feature; [Console catalogs](../web-console/src/i18n/index.ts) are registered separately. English and Chinese JSON resources ship with each build.
- Browser listeners are installed once at each entrypoint and disposed during HMR. Same-page selectors share a subscription; other tabs use `storage`, and automatic selection follows `languagechange`.

Both apps import the public i18n exports of `@spear/web-ui`. React and the i18n libraries are peer dependencies. Vitest transforms the shared package using the application's Vite configuration.

## Content Boundaries

Translate UI labels, help, placeholders, accessibility labels, local validation, known status labels, and template descriptions. Keep resource identifiers, API values, user-entered content, chat messages, logs, code, and raw backend errors unchanged. Unknown statuses remain verbatim. UI language does not change model prompts or response language.

Numbers, dates, and percentages use the selected locale through Intl. Language selection does not change the time zone. Toasts and stored operation errors retain the language used when created; newly generated messages use the current language.

## Maintenance

Use semantic keys and complete interpolated sentences. Keep navigation keys, test IDs, query keys, and payload values independent of translations. Use i18next plural forms rather than English suffix concatenation. Template labels are keyed by stable template IDs; do not translate preset values or add locale to form initialization or connection effects.

Add equivalent entries to both catalogs. Preserve interpolation parameters. Use the shared hook in rendered components and the shared instance for event-time helpers; do not cache translated labels without a language dependency.

## Validation

- [Preference tests](../web-admin/src/contracts/language.test.ts): priority, blocked storage, event synchronization, cleanup, metadata, and unknown statuses.
- [Catalog tests](../web-admin/src/i18n/catalogs.test.ts): key/parameter parity, template IDs, and literal special characters.
- [Settings tests](../web-admin/src/features/settings/SettingsPage.test.tsx): both selectors, stable navigation, draft preservation, and unchanged server save behavior.
- [Console tests](../web-console/src/language.test.tsx): selection without a chat, socket identity, continued streaming, draft and user-content preservation.

Run the existing npm test, lint, and build commands in each frontend directory. Browser acceptance should include both themes, narrow screens, refresh persistence, and two same-origin tabs. Deployment and live model/voice-service acceptance are separate from these isolated tests.
