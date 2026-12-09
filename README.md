# PSX-Updater

Shared update-checking library for JamieJets PSX applications.

## Status

Version 0.2.0: non-blocking release discovery library. Host applications own their UI and persistent preferences. Windows integration confirmed working by the maintainer in PSX Simlink Bridge beta.9. macOS beta.1 built successfully; beta.11 unifies platform versions and enables headless update alerts. Regression and headless update tests remain pending.

## Application registry

Keep this table up to date whenever the updater is integrated, upgraded or removed.

| Application | Repository | Integration | Release API |
| --- | --- | --- | --- |
| PSX Simlink Bridge v2 | [PSX-Simlink-Bridge-v2](https://github.com/JamieJanssen/PSX-Simlink-Bridge-v2) | Windows x64 and macOS ARM64 beta.11: 0.2.0; headless alerts added, testing pending | [Releases API](https://api.github.com/repos/JamieJanssen/PSX-Simlink-Bridge-v2/releases) |
| PSX Launcher | Pending integration | Planned | Not configured |
| PSX WINCTRL PFPx | Pending integration | Planned | Not configured |
| PSX Volanta Bridge | Pending integration | Planned | Not configured |

For each integration, record the application version, updater version or pinned commit, supported platforms, exact asset names, invocation location and settings.

### PSX Simlink Bridge v2

- Release page: https://github.com/JamieJanssen/PSX-Simlink-Bridge-v2/releases
- Release API: https://api.github.com/repos/JamieJanssen/PSX-Simlink-Bridge-v2/releases
- Verified example: https://github.com/JamieJanssen/PSX-Simlink-Bridge-v2/releases/tag/v2.0.0-beta.5
- Published Windows asset: `PSX-Simlink-Bridge-Windows-x64.exe`
- macOS ARM64 asset name: `PSX-Simlink-Bridge-macOS-arm64.zip`. Intel support is not included.
- Current Windows integration: 2.0.0-beta.11, Windows x64; updater 0.2.0 pinned to `93a421c6631fe8bb9ddeae0577375bc94139f042` (native WinHTTP).
- Previous integration: beta.6–beta.7, updater 0.1.0 pinned to `b9cfd616e00f572fde60df6ea58ca1e31e8d539b`.
- Bridge beta.9 commit: `4a83120b9df9f7b997bae964ce6f08117e94c950`.
- Bridge beta.8 commit: `bbbb9c4b2b93c9a9829ea9dacd63090cb0e79a53`; initial beta.6 integration: `2d40b5c3da0c39ebe9596afb5a0629e2033cf249`.
- Invocation: Windows GUI startup and Settings Save; result polled by existing 500 ms UI timer. Nonmodal host-native popup. INI stores CheckForUpdates and SkipVersion. macOS beta.1 uses native AppKit with the same 500 ms polling, nonmodal update panel and UserDefaults (`com.jamiejanssen.psxsimlinkbridge.v2`).
- Configuration file: `PSX-Simlink-Bridge.ini`.
- Windows validation: maintainer reports beta.9 working. The native WinHTTP backend and optimized release profile reduced the executable from approximately 5.2 MB in beta.7 to under 2 MB in beta.8. Dedicated offline, cancellation and automated regression tests are not independently verified.
- macOS integration: 2.0.0-beta.11, ARM64; same updater 0.2.0 pin (`93a421c6631fe8bb9ddeae0577375bc94139f042`), reqwest/rustls backend, initial bridge commit `a884c72d8169d8d58d62c7da8748fb252b4bccae`. Beta.1 compilation confirmed; beta.11 headless alert tests pending.
- From beta.11 both platforms use the Cargo package version. Assets may still be published separately. Release tags are shared semantic versions; exact asset-name filtering ignores Windows-only releases on macOS and vice versa. The final stable release may contain both platform assets.
- Startup check: enabled by preference in all startup modes, including `--headless`. Headless creates no main window or status icon; only a compatible update alert may appear. On macOS AppKit is initialized only if an alert is required. After dismissal the bridge stays headless.
- Beta.11 integration commit: `40a1bdac91d81e124bc6aa4cddf46a0f5be828ec`.

## Architecture

A reusable Rust library compiled into each application, not a separate executable. Each application supplies its own repository, current version and platform-specific asset mapping. No GitHub token is required at runtime for public release repositories.

The current version notifies users of an available update and offers a download link through the host application. Automatic installation and downgrade support are future extensions.

### Release discovery

Use the GitHub REST API:

```text
GET https://api.github.com/repos/{owner}/{repo}/releases?per_page=100&page=1
```

Follow pagination when needed. Do not use only `/releases/latest`, since that omits prereleases. Ignore drafts, invalid version tags and automatically generated source archives. Compare semantic versions (optional leading v), not strings or publication dates. Stable installations should default to stable releases; prerelease installations may receive newer prereleases and stable releases. Select the newest eligible release containing a matching platform asset.

Use HTTPS, a descriptive User-Agent, bounded network timeouts and graceful handling of offline operation and API rate limits. Perform checks off the UI thread, then hand the result to the application's UI. Never automatically execute a downloaded file.

### Failure isolation and network timeouts

The updater must be fail-open: application startup, UI, PSX connections and telemetry must never wait for an update check.

- Run network checks on a separate worker thread; never join or wait for that worker on the application/UI thread, including at shutdown.
- Connection timeout: 3 seconds. Overall check deadline: 5 seconds, including DNS, redirects, response parsing and pagination. Discard late results; ensure a stuck DNS resolver cannot block the host application.
- No automatic startup retries. Prevent overlapping checks.
- Offline operation, DNS/TLS failures, unreachable GitHub, HTTP errors, rate limits, malformed responses and worker failures must produce no popup and no interruption.
- Diagnostics may be logged in Debug only. Notify only when a valid compatible newer release has been identified.
- Do not require a successful check to launch or operate the application.

### Asset naming convention

| OS | Rust architecture | Suffix |
| --- | --- | --- |
| windows | x86_64 | Windows-x64.exe |
| macos | aarch64 | macOS-arm64.zip |
| macos | x86_64 | macOS-x64.zip |

Prefix with the application name, using consistent hyphenation. The version belongs in the release tag (e.g. `v2.0.0-beta.5`). Windows and macOS binaries can be published independently under the same release. If no compatible asset exists, do not show an update notification for that release.

### UI and preference integration requirements

- Update available: installed version, available version, Download, Later and Skip version.
- Each application must expose a **Check for updates** checkbox in Settings, enabled by default.
- Persist the preference independently per application (Windows INI convention: `[Updater]`, `CheckForUpdates=true/false`; macOS: UserDefaults).
- Apply changes immediately on Save, without restarting. Default restores the enabled preference; Cancel leaves the saved preference unchanged.
- Disabled means the updater is entirely inactive: do not initialize its network client, start a new updater worker, make GitHub/API requests, schedule checks or show update notifications.
- If disabled during an active check, request cancellation, invalidate its result and suppress any pending notification. An already-issued network request cannot be retroactively undone. The checker invalidates its result immediately and relies on request timeouts; a stalled resolver may outlive the logical deadline but cannot block the host or start overlapping checks. Active transport cancellation is not implemented.
- Re-enabling permits a fresh check; never overlap workers. Headless mode does not override the saved update preference.
- Verify disabled operation with a network-request counter or mock endpoint (zero requests on disabled startup), persistence across restarts, and a disable-during-check test.
- Persist skipped versions per application.
- In headless mode, display only the update popup when an eligible update exists and checks are enabled. Dismissal must not expose the main window, tray or status item, or stop telemetry.
- Native Windows and macOS integration; avoid blocking the telemetry or application main loop.

## Dependency and maintenance

Pin consuming applications to a tested updater release tag or commit. The updater repository is public; consumers can fetch the Git dependency without repository credentials. Do not embed credentials in applications.

When changing the updater, update this README with the actual dependencies, public API, integration versions, release endpoints, asset names and test status. Do not mark planned features as implemented until verified.

## Changelog

- 0.2.0: Windows uses native WinHTTP and Windows TLS/certificate validation via windows-sys 0.52; non-Windows retains reqwest/rustls. Shared JSON parsing via serde_json. No public API change. Native request operations have bounded timeouts and late results are discarded by the existing nonblocking checker. Windows build and integration confirmed by maintainer; dedicated regression tests remain pending.

- 0.1.0: Rust library, reqwest 0.12 (blocking worker with rustls), serde 1 and semver 1. Public API: Config, Checker::set_enabled, Checker::poll and Update. Includes selection and disabled-state unit tests (not yet run).
- Initial documentation: architecture, release discovery rules and application registry.
