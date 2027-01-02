# Changelog

All notable changes to the corundum-framework crates are documented here.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
This project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).


## [Unreleased]

### Other

- *(deps)* android-activity 0.6.1 → 0.6.2. Its release carries the fix for the null `text_UTF8`
  slice (#19, rust-mobile/android-activity#264), so the workspace's
  `[profile.dev.package.android-activity] debug-assertions = false` escape hatch and the note in
  `window::run_android`'s docs are gone. The focus-gated keyboard-text read stays: it reads
  less, and the reset still reaches GameTextInput a frame late.

## [0.13.3](https://github.com/sapphire-turtle/corundum-framework/compare/v0.13.2...v0.13.3) - 2026-12-10

### Fixed

- *(corundum-framework-update)* resume a download cut off on the way

### Other

- *(deps)* bump resvg from 0.49.0 to 0.50.0
- *(deps)* bump qrcode from 0.14.1 to 0.15.0

## [0.13.2](https://github.com/sapphire-turtle/corundum-framework/compare/v0.13.1...v0.13.2) - 2026-12-05

### Fixed

- *(service)* stop a systemd unit with KillMode=mixed

## [0.13.1](https://github.com/sapphire-turtle/corundum-framework/compare/v0.13.0...v0.13.1) - 2026-11-21

### Fixed

- *(corundum-framework-package)* an AppImage's update replaces the image, not its mount

### Other

- Merge pull request #157 from sapphire-turtle/fix/appimage-update-target

## [0.13.0](https://github.com/sapphire-turtle/corundum-framework/compare/v0.12.0...v0.13.0) - 2026-11-19

### Added

- *(corundum-framework-gui)* pull a screen down to refresh it
- *(corundum-framework-gui)* a refresh button on the status bar
- *(corundum-framework-gui)* let a ShellApp refresh its open screen with F5 or Cmd+R

### Fixed

- gate folder and file dialogs and the file manager on wasm
- *(corundum-framework-gui)* leave drags to the widgets that take them, and keys to focused buttons

### Other

- *(corundum-framework-gui)* [**breaking**] datetime is alumina-datetime 0.3, on jiff
- *(corundum-framework-keys)* [**breaking**] timestamps are jiff's Timestamp, not chrono's
- Merge pull request #151 from sapphire-turtle/fix/wasm-gate-dialogs
- Merge pull request #147 from sapphire-turtle/dependabot/cargo/rfd-0.18.0
- Merge pull request #148 from sapphire-turtle/dependabot/cargo/grain-id-0.17.0
- *(deps)* bump grain-id from 0.15.0 to 0.17.0
- *(deps)* bump rfd from 0.17.2 to 0.18.0
- rustfmt the chrono compatibility test

## [0.12.0](https://github.com/sapphire-turtle/corundum-framework/compare/v0.11.0...v0.12.0) - 2026-11-13

### Added

- *(corundum-framework)* journal-jsonl, and the journal over JsonlStore across a restart
- *(corundum-framework-gui)* HistoryPage, the journal's batches with Undo
- *(corundum-framework-fs)* [**breaking**] fs.apply and the journal.* methods, with the caller's actor
- *(corundum-framework)* the journal feature
- *(corundum-framework-fs)* FsService::dispatch, and the facade's fs features
- *(corundum-framework-gui)* fs-client's transport and typed client, and fs-local
- *(corundum-framework-gui)* Ctrl+Z in the explorer, its notice, and the preview over fs.read
- *(corundum-framework-gui)* ExplorerDriver lists and changes a workspace over fs-client
- *(corundum-framework-gui)* FsReader, a file over fs.read for the previews
- *(corundum-framework-fs-api)* [**breaking**] fs.version, and which history batches the caller may undo
- *(corundum-framework-fs-api)* fs.apply and the journal.* methods
- *(corundum-framework-fs-api)* the fs.* read methods and their types
- *(corundum-framework-fs)* route and follow see the disk's spelling
- *(corundum-framework-fs)* the app's route, follow and may_undo hooks
- *(corundum-framework-fs)* fs.trash, into the app's hidden folder, and its undo
- *(corundum-framework-fs)* fs.move and fs.mkdir, undoable, never replacing
- *(corundum-framework-fs)* [**breaking**] resolve paths by walking directory handles, so a swapped-in symlink is never followed
- *(corundum-framework-fs)* stat an entry and read a file's range
- *(corundum-framework-fs)* list a folder a page at a time
- *(corundum-framework-fs)* resolve paths in a workspace, hiding the app's files
- *(corundum-framework-fs)* workspace-relative paths and errors
- *(corundum-framework-journal)* JsonlStore repairs a torn line and ends interrupted batches on open
- *(corundum-framework-journal)* JsonlStore, the journal in a jsonl file per month
- *(corundum-framework-journal)* non-exhaustive errors, Stopped, interrupted
- *(corundum-framework-journal)* undo and redo per origin, in an undo window
- *(corundum-framework-journal)* run batches on one writer
- *(corundum-framework-journal)* the store trait, and a store in memory
- *(corundum-framework-journal)* operations and their registry
- *(corundum-framework-journal)* ids and records

### Fixed

- *(corundum-framework)* pass gui's fs-client and fs-local through, and lint them alone in CI
- *(corundum-framework-fs)* pin every journal record field to its mirror, and say undo_batch in the READMEs
- *(corundum-framework-platform)* Pending is Sync again
- *(corundum-framework-gui)* the preview's failed-read test fails mid-read, late, and bounds the frames
- *(corundum-framework-gui)* send nothing before the version is confirmed, and no undo past a change in flight
- *(corundum-framework-fs)* check only a folder's kind against an expect
- *(corundum-framework-fs)* rename through NtSetInformationFile on Windows, and build on Apple
- *(corundum-framework-journal)* pass over a batch that did nothing on undo and redo
- *(corundum-framework-fs)* keep a change whose follow-up hook panics, and document routing's limits
- *(corundum-framework-fs)* judge a restore's folder for hiding as the disk spells it
- *(corundum-framework-fs)* rename by handle on Windows, so a move never replaces an entry
- *(corundum-framework-fs)* judge hiding on the names on disk, whatever the case asked
- *(corundum-framework-fs)* open a file without following a symlink swapped in after resolving it
- *(corundum-framework-journal)* JsonlStore cuts a failed write back on Windows, and retries a failed cut
- *(corundum-framework-journal)* the journal's checks read a batch's summary, not its operations
- *(corundum-framework-journal)* limit child depth, trim the undo stacks, and refuse a history cursor that was dropped
- *(corundum-framework-journal)* an undo whose target was evicted is an error
- *(corundum-framework-journal)* count only forward batches in the undo window
- *(corundum-framework-journal)* a store failure neither runs a refused batch nor hangs wait
- *(corundum-framework-journal)* catch a panic in inverse, and report its errors

### Other

- route and follow see the request's spelling, Linux case limits, no-replace window
- put the fs and journal feature rows in the facade's table
- Merge pull request #144 from sapphire-turtle/flaky-first-frame
- *(corundum-framework-gui)* the first frame's request is checked by its call, not by a busy page
- *(corundum-framework-gui)* where fs.read decodes, when a mismatch latches, and LocalTransport's runtime
- *(deps)* bump base64, rtrb, minisign, minisign-verify, moxcms and gradle/actions
- *(corundum-framework-fs)* skip the non-UTF-8 name test where the file system refuses the name
- *(corundum-framework-fs)* stat only a page's entries when listing a folder
- *(corundum-framework-journal)* the contracts operations and stores rely on

## [0.11.0](https://github.com/sapphire-turtle/corundum-framework/compare/v0.10.0...v0.11.0) - 2026-11-06

### Added

- *(corundum-framework-platform)* raise the open-file limit
- *(corundum-framework-platform)* [**breaking**] a macOS icon for the launcher's app bundle

### Fixed

- *(corundum-framework-gui)* keep the bundle's Dock icon on macOS

### Other

- Merge pull request #130 from sapphire-turtle/feat/brand-tile-colour

## [0.10.0](https://github.com/sapphire-turtle/corundum-framework/compare/v0.9.1...v0.10.0) - 2026-11-05

### Added

- FilePreview shows PDFs; pdf-preview in the umbrella crate, CI and the demo
- *(corundum-framework-pdf)* count a PDF's pages and render one, in pure Rust (hayro) ([#98](https://github.com/sapphire-turtle/corundum-framework/pull/98))
- *(corundum-framework-gui)* AboutRows, an About page's install rows together
- *(corundum-framework-gui)* alumina-datetime as gui::datetime, in corundum's icons and words (datetime)
- FilePreview shows Markdown; markdown-preview in the umbrella crate, CI, and the demo's Editors screen
- *(corundum-framework-gui)* [**breaking**] MarkdownPreview; a link clicked in a preview is reported in PreviewResponse::link ([#100](https://github.com/sapphire-turtle/corundum-framework/pull/100))
- *(corundum-framework-gui)* alumina-markdown as gui::markdown, with a toolbar in corundum's icons and words (markdown-editor)
- *(corundum-framework-gui)* FilePreview shows text files; text-preview in the umbrella crate, CI and the demo
- *(corundum-framework-gui)* alumina-code's editor as gui::code (code-editor)
- *(platform)* fs::rename_no_replace, an atomic rename that never replaces
- *(corundum-framework-gui)* PdfPreview, a PDF's pages in the detail pane ([#98](https://github.com/sapphire-turtle/corundum-framework/pull/98))
- *(corundum-framework-gui)* TextPreview, a text file read-only in the detail pane ([#99](https://github.com/sapphire-turtle/corundum-framework/pull/99))
- *(corundum-framework-gui)* decode a text file's first 256 KiB, guessing its encoding
- *(update)* [**breaking**] check a download against GitHub's SHA-256
- *(corundum-framework-gui)* FilePreview, the detail pane's default by a file's kind ([#97](https://github.com/sapphire-turtle/corundum-framework/pull/97))
- *(corundum-framework-gui)* the preview's info card, and opening a file with the system's app
- *(corundum-framework-gui)* [**breaking**] AudioPreview plays content the app hands in, through ContentOpener
- *(corundum-framework-gui)* [**breaking**] ImagePreview draws content the app hands in
- *(corundum-framework-gui)* preview content the app hands in, and its loading and failed states
- *(update)* [**breaking**] verify a release file's minisign signature
- *(build)* the app icon rendered for the iOS and Android projects

### Fixed

- *(corundum-framework-pdf, corundum-framework-gui)* lazy shared CJK fallback, page bar after a page failure, honest memory docs ([#98](https://github.com/sapphire-turtle/corundum-framework/pull/98))
- *(corundum-framework-gui)* the date pickers' Japanese words, and how often to build their config
- *(platform)* macOS renames to a name differing only in case, as Windows does
- *(corundum-framework-gui)* PdfPreview test the Previous button and the over-500 label, reopen after a broken page ([#98](https://github.com/sapphire-turtle/corundum-framework/pull/98))
- *(demo)* build for Android API 26 and link the iOS audio frameworks, for audio-preview
- *(corundum-framework-gui)* .ts is a video, not a text file
- *(corundum-framework-gui)* the text preview wraps at the pane's width
- *(corundum-framework-gui)* an image that failed to read offers Retry, and one the decoder cannot read is not fetched
- *(corundum-framework-gui)* the info card's grid id comes from the ui's next auto id
- *(corundum-framework-gui)* the info card's footer rows and name
- *(corundum-framework-gui)* Enter starts a new line, and the keyboard stays up on Android

### Other

- Merge pull request #124 from sapphire-turtle/feat/datetime
- *(corundum-framework-gui)* text previews read UTF-8 and UTF-16 only
- the detail pane's previews over content the app hands in
- Merge pull request #121 from sapphire-turtle/feat/markdown-preview
- Merge pull request #120 from sapphire-turtle/feat/text-preview
- Merge pull request #118 from sapphire-turtle/feat/detail-pane-previews
- *(corundum-framework-gui)* what a preview's link holds, and that the app checks it before opening
- *(corundum-framework-gui)* the text preview's worker, shared
- Merge branch 'feat/text-preview' into feat/markdown-preview
- Merge branch 'feat/detail-pane-previews' into feat/text-preview

### Breaking

- *(corundum-framework-update)* `Asset` has a new field, `digest`: the `sha256:<hex>` GitHub reports for the file, which `download_asset` checks the download against (sapphire-turtle/sapphire-framework#402)
- *(corundum-framework-update)* `Error` has a new variant, `Signature`: a release file whose minisign signature is missing, does not match, or was made for another file (sapphire-turtle/sapphire-framework#402)

### Added

- *(corundum-framework-gui)* `settings::AboutRows`: an About page's rows about the app's install — the update panel (made at once or on the first frame), a row per background service, the command line on `PATH` and the app-menu row — drawn together. `AboutRows::for_window(ctx)` takes the app-menu row's spec from the window's `WindowOptions::launcher`, so it is given once; an AppImage, whose window writes no app-menu entry of its own, gets its icon only once the person adds it from this row
- *(corundum-framework-update)* `ReleaseSource::pubkey`: with a minisign public key (the base64 of the `.pub` file, as `PackageSpec::update_pubkey` takes it), `download_asset` — and so the `update` command and the GUI's update panel — downloads `<file>.sig` beside the release file and returns the file only when it is that key's signature of it, made for that file name. `verify_signature` checks one file. Signatures are cargo-packager's (`cargo packager signer sign`), so one key signs both the packages and the bare binaries (sapphire-turtle/sapphire-framework#402)
- *(corundum-framework-platform)* `fs::rename_no_replace`: an atomic rename that fails with `AlreadyExists` rather than replace what is at the destination (a dangling symlink included), and with `CrossesDevices` rather than copy. `renameat2(RENAME_NOREPLACE)` on Linux and Android, `renameatx_np(RENAME_EXCL)` on macOS and iOS, `MoveFileExW` on Windows; `Unsupported` where the OS or filesystem has none, so the caller can fall back. Its docs say how a rename that changes only the case goes on each OS ([#116](https://github.com/sapphire-turtle/corundum-framework/issues/116))

## [0.9.1](https://github.com/sapphire-turtle/corundum-framework/compare/v0.9.0...v0.9.1) - 2026-11-04

### Fixed

- *(corundum-framework-package)* A Windows update installs and starts the app again; the app only closed, and the update never installed. The PowerShell that runs the installer once the app has exited was started without a console (`DETACHED_PROCESS`), and such a PowerShell exits without running its script. An app built on an earlier version still closes without updating when it applies an update: install the next release by hand once ([#109](https://github.com/sapphire-turtle/corundum-framework/pull/109))

## [0.9.0](https://github.com/sapphire-turtle/corundum-framework/compare/v0.8.0...v0.9.0) - 2026-11-03

### Breaking

- *(corundum-framework-service)* `Environment` has a new field `user`, the invoking account (`DOMAIN\user`), which `Environment::detect` fills on Windows from `USERDOMAIN` and `USERNAME` and leaves `None` elsewhere; `render_task` takes it as a third argument. A Windows install without a user is an `Error::Config` ([#105](https://github.com/sapphire-turtle/corundum-framework/issues/105))

### Fixed

- *(corundum-framework-service)* The Windows logon task is for the installing user's own logon, so an app installed for the current user registers it without an administrator; it was refused with "access is denied", and no elevation prompt came up ([#105](https://github.com/sapphire-turtle/corundum-framework/issues/105))

## [0.8.0](https://github.com/sapphire-turtle/corundum-framework/compare/v0.7.0...v0.8.0) - 2026-11-03

### Breaking

- *(corundum-framework-package)* Packages are cargo-packager's, not Velopack's: an AppImage, a `.app` (and a `.tar.gz` of it for updates) and an NSIS installer for the current user, each signed with minisign. The API stays; `PackageSpec` has two new fields, `version` (the app's `CARGO_PKG_VERSION`) and `update_pubkey` (the minisign public key the updates are signed for: a package whose signature does not match is not installed). The feed is the release's `<app_name>-latest.json`, as cargo-packager-updater reads it, one per app. `Error::Velopack` is `Error::Update`. The Windows install hooks come from this crate's NSIS template (`nsis/installer.nsi`), which runs `<app> --corundum-package installed|uninstalling`; `start` runs them and exits. An app installed by a Velopack package does not find the new updates: install it again ([#103](https://github.com/sapphire-turtle/corundum-framework/issues/103))
- *(corundum-framework-platform)* `package::current` tells cargo-packager's layouts (the NSIS install directory with its `uninstall.exe`, a bundle with its `Info.plist`, a running AppImage's `usr/bin`), no longer Velopack's ([#103](https://github.com/sapphire-turtle/corundum-framework/issues/103))
- *(corundum-framework-update)* `InstallMethod::Velopack` is `InstallMethod::Package` ([#103](https://github.com/sapphire-turtle/corundum-framework/issues/103))

### Added

- *(corundum-framework-audio)* New crate: the cpal output device and audio decoding, in the facade as `audio`
- *(corundum-framework-gui)* `AudioPreview` (feature `audio-preview`): a picked audio file played in the detail pane
- *(corundum-framework-image)* New crate: image decoding for the previews, in the facade as `image`
- *(corundum-framework-gui)* `ImagePreview` (feature `image-preview`): a picture in the detail pane, bounded at 64 MP
- *(corundum-framework-package)* Updates are downloaded, verified and kept in the app's cache directory until applied, so `apply_pending_at_start` applies one an earlier run downloaded; on Windows the installer runs once the app has exited, and the app starts again with its arguments ([#103](https://github.com/sapphire-turtle/corundum-framework/issues/103))

### Fixed

- *(corundum-framework-audio)* ID3 and APE tags are read; arrow keys seek by 5 s; a disabled seek bar shows empty; `FailedFeed` is public
- *(corundum-framework-gui)* The audio preview's time follows the player, its length falls back to the tags, and keys on the seek bar seek
- *(corundum-framework-gui)* The image preview never reads the file's metadata on the UI thread, and survives a panic in the decoder
- *(corundum-framework-package)* velopack's `zip` 8 and `derivative` are gone with it, and so are their advisories ([#64](https://github.com/sapphire-turtle/corundum-framework/issues/64))

## [0.7.0](https://github.com/sapphire-turtle/corundum-framework/compare/v0.6.0...v0.7.0) - 2026-11-01

### Breaking

- *(corundum-framework-gui)* `first_run::PageAction` has a new variant `Finish`; a `match` on it needs an arm for it ([#86](https://github.com/sapphire-turtle/corundum-framework/issues/86))
- *(corundum-framework-keys)* Every key names a profile: `Key::subject` / `KeyInfo::subject` are replaced by a required `profile: ProfileId`, and `KeyStore::add` takes a `ProfileId` instead of `Option<String>`. A key file without `profile` (or with an empty one) is skipped when read, so its token is refused ([#85](https://github.com/sapphire-turtle/corundum-framework/issues/85))
- *(corundum-framework-keys)* `require_key(verifier, resolve, router)` takes the app's resolver from a key to its profile; a key whose profile it does not resolve is answered 403. `Authenticated` is `Authenticated<P> { key, profile }` ([#85](https://github.com/sapphire-turtle/corundum-framework/issues/85))
- *(corundum-framework-keys)* `KeyCommand::run` / `run_to` take the app's `&[Profile]`, and `add` needs `--profile` naming one of them ([#85](https://github.com/sapphire-turtle/corundum-framework/issues/85))
- *(corundum-framework-gui)* `LocalKeys::new` takes the app's profiles, `KeysRequest::Add` has a `profile`, and `KeysRequest` / `KeysAnswer` have a new `Profiles` variant ([#85](https://github.com/sapphire-turtle/corundum-framework/issues/85))

### Added

- *(corundum-framework-gui)* `PageAction::Finish`, which ends the first-run flow at once from a page, and `FirstRunPage::skip`, which leaves a page out of the flow: it is not drawn, not counted among the steps, and **Next** and **Back** pass over it. It is asked each frame, so an earlier page's answer can skip the later ones without them showing for a frame ([#86](https://github.com/sapphire-turtle/corundum-framework/issues/86))
- *(corundum-framework-keys)* `ProfileId`, `Profile` and `check_profile`: a key acts as one of the profiles the app offers (a role, a room profile, a user), and the app decides what each may do ([#85](https://github.com/sapphire-turtle/corundum-framework/issues/85))
- *(corundum-framework-gui)* The API keys page has a required profile choice when adding a key, and shows each key's profile, or `<id> (unknown)` for one the app no longer offers ([#85](https://github.com/sapphire-turtle/corundum-framework/issues/85))
- *(corundum-framework-platform)* `console::attach_parent` (feature `console`): a Windows GUI-subsystem binary that is also a command line prints in the terminal it was started from, without the package's console shim. Called on the command-line starts only, not the one that opens the window. The docs of `service_exe` and `install` now say that a console-subsystem executable registered as a service opens a console window at every logon ([#89](https://github.com/sapphire-turtle/corundum-framework/issues/89))

## [0.6.0](https://github.com/sapphire-turtle/corundum-framework/compare/v0.5.0...v0.6.0) - 2026-11-01

### Breaking

- *(corundum-framework-service)* A macOS LaunchAgent is registered as `org.sapphire-turtle.<app>`, the domain having moved to `sapphire-turtle.org`. An agent an earlier version registered as `net.sapphire-turtle.<app>` is retired and adopted under the new label by `install`, `uninstall`, `state` and `status`, as an app's `legacy_labels` are, without the app passing it ([#81](https://github.com/sapphire-turtle/corundum-framework/issues/81))
- *(corundum-framework-platform)* The MPRIS track ids are `/org/sapphire_turtle/corundum/track/<n>` ([#81](https://github.com/sapphire-turtle/corundum-framework/issues/81))
- *(demo)* The demo's identifiers use `org.sapphire-turtle` (`org.sapphire_turtle` where a hyphen is not allowed): its launcher entry, its macOS and iOS bundle id, its Windows app id and its Android application id, so an installed demo is another app to the system ([#81](https://github.com/sapphire-turtle/corundum-framework/issues/81))

### Added

- *(corundum-framework-platform)* `instance::AlreadyRunning::activate_with`, `Instance::on_activate_with` and `instance::acquire_or_activate_with`: a second start tells the running one a short message with the activation, such as which page to show. A running start of an older version is asked again plainly and comes to the front without it ([sapphire-framework#363](https://github.com/sapphire-turtle/sapphire-framework/issues/363))
- *(corundum-framework-gui)* `WindowOptions::on_activate`, which hands that message to the app (feature `single-instance`) ([sapphire-framework#363](https://github.com/sapphire-turtle/sapphire-framework/issues/363))
- *(corundum-framework-service)* `registered_program`: the program a registered service starts, for an app to find another program by its service ([sapphire-framework#363](https://github.com/sapphire-turtle/sapphire-framework/issues/363))

## [0.5.0](https://github.com/sapphire-turtle/corundum-framework/compare/v0.4.0...v0.5.0) - 2026-10-31

### Breaking

- *(corundum-framework-package)* `PackageSpec` has a new required field `services: Services`: write `services: Services::NONE`, or with the new `service` feature `Services::new(&[my_service])`. With `service`, `Updater::apply` and `apply_pending_at_start` stop the app's running services after `before_apply`, and `start()` starts the services an update stopped (`services-to-restart` in the app's data directory) on every start, packaged or not; on Windows the uninstall hook uninstalls each service ([#51](https://github.com/sapphire-turtle/corundum-framework/pull/51)).
- *(corundum-framework-gui)* `store::Stored` has new public fields `first_run` and `services_asked`; a struct literal names them or ends with `..Default::default()` ([#51](https://github.com/sapphire-turtle/corundum-framework/pull/51)).
- *(packaging)* On macOS and Linux the package's main executable may be named after the command (`vpk pack --mainExe <app>`); on Windows the GUI executable keeps its cargo name beside the `<app>.exe` shim. Renaming the main executable between versions may leave an existing macOS/Linux command link pointing at the old name until it is installed again from About ([#75](https://github.com/sapphire-turtle/corundum-framework/issues/75)).

### Added

- *(corundum-framework-service)* new crate, moved from sapphire-framework-service: `legacy_labels`, a structured `state`, `stop`, `start`, systemd `ConditionPathExists=`, `ServiceCommand` behind `cli` ([#51](https://github.com/sapphire-turtle/corundum-framework/pull/51))
- *(corundum-framework)* facade features `service` and `gui-service` ([#51](https://github.com/sapphire-turtle/corundum-framework/pull/51))
- *(corundum-framework-gui)* `first_run::{FirstRun, FirstRunPage, PageAction}` (needs `serde`); `first_run::ServicePage` and `settings::ServiceRow` (feature `service`) ([#51](https://github.com/sapphire-turtle/corundum-framework/pull/51))
- *(corundum-framework-package)* `Services` ([#51](https://github.com/sapphire-turtle/corundum-framework/pull/51))
- *(corundum-framework-platform)* `package::is_cargo_build` ([#51](https://github.com/sapphire-turtle/corundum-framework/pull/51))
- *(corundum-framework-keys)* new crate: API keys for an app's server. `KeyStore`, a directory of named keys, one TOML file each, in a directory the app chooses (a synced one works: a sync's conflict copy never accepts a token, and a retire in any copy holds); `KeyVerifier`, the per-request check with a 30 s success cache; `require_key` (feature `axum`) and `KeyCommand` (feature `clap`) ([#78](https://github.com/sapphire-turtle/corundum-framework/pull/78))
- *(corundum-framework-gui)* `keys::KeysPage` over a `KeysBackend`, and `LocalKeys`, the backend over a `KeyStore` on this machine (feature `keys`) ([#78](https://github.com/sapphire-turtle/corundum-framework/pull/78))
- *(corundum-framework)* facade features `keys`, `keys-axum`, `keys-clap` and `gui-keys` ([#78](https://github.com/sapphire-turtle/corundum-framework/pull/78))

## [0.4.0](https://github.com/sapphire-turtle/corundum-framework/compare/v0.3.0...v0.4.0) - 2026-10-30

### Breaking

- *(corundum-framework-gui)* `UpdatesPanel::new` takes `Vec<Target>`: an `UpdateTarget` goes in as `.into()`. `Target::Package` and `Target::this_app` (feature `package`) add this app's Velopack package; `Target::Delegated` adds another package that updates itself ([#63](https://github.com/sapphire-turtle/corundum-framework/pull/63)).
- *(corundum-framework-platform)* On Windows, `dirs::config_dir()` and `data_dir()` return `%LOCALAPPDATA%` instead of `%APPDATA%` (Roaming), and `AppDirs::cache()` is `<app>\cache`. An app calls `AppDirs::migrate_from_roaming(app_name)` once at start, before it reads its settings, and must not touch its config or data when that returns an error ([#67](https://github.com/sapphire-turtle/corundum-framework/pull/67)).
- *(corundum-framework-platform)* `icon` and `launcher` are features, both on by default; a crate that depends on the platform crate with `default-features = false` and uses them names them ([#66](https://github.com/sapphire-turtle/corundum-framework/pull/66)).
- *(corundum-framework-platform)* Identifiers use the publisher namespace `net.sapphire-turtle` (`net.sapphire_turtle` where a hyphen is not allowed: Android, D-Bus). The demo's macOS bundle id, its Windows app id and its MPRIS names change with it ([#65](https://github.com/sapphire-turtle/corundum-framework/pull/65)).

### Added

- *(corundum-framework-platform)* run a desktop app once, a second start bringing the first to the front ([#61](https://github.com/sapphire-turtle/corundum-framework/pull/61))
- *(corundum-framework-gui)* update rows for packages ([#51](https://github.com/sapphire-turtle/corundum-framework/pull/51))
- *(corundum-framework-package)* the app's start in a Velopack package ([#51](https://github.com/sapphire-turtle/corundum-framework/pull/51))
- *(corundum-framework-gui)* QR codes, drawn (`qr-code`) and scanned (`qr-scan`)
- *(corundum-framework-gui)* add a file explorer widget
- *(corundum-framework)* the media-session feature
- *(corundum-framework-gui)* MediaPicker, photos and videos from the album
- *(corundum-framework-platform)* an AppImage writes no menu entry of its own at start
- *(corundum-framework-platform)* the launcher steps aside in a Velopack package ([#51](https://github.com/sapphire-turtle/corundum-framework/pull/51))
- *(corundum-framework-platform)* tell a Velopack package from its files ([#51](https://github.com/sapphire-turtle/corundum-framework/pull/51))
- *(corundum-framework-platform)* the phone's QR code scanner behind `qr-scan`
- *(corundum-framework-platform)* the media session on macOS and iOS
- *(corundum-framework-platform)* the media session on Windows
- *(corundum-framework-platform)* the media session, as an MPRIS player on Linux
- *(corundum-framework-platform)* the phone's photo picker behind `media-picker`
- *(corundum-framework-gui)* the update badge and the command line row ([#51](https://github.com/sapphire-turtle/corundum-framework/pull/51))
- *(corundum-framework-update)* package state types and InstallMethod::Velopack ([#51](https://github.com/sapphire-turtle/corundum-framework/pull/51))
- *(corundum-framework-gui)* media_session::start for an eframe window
- *(corundum-framework-package)* the console shim for a Windows GUI binary ([#51](https://github.com/sapphire-turtle/corundum-framework/pull/51))
- *(corundum-framework-package)* the command line on PATH ([#51](https://github.com/sapphire-turtle/corundum-framework/pull/51))
- *(corundum-framework-package)* updates found and downloaded, applied on demand ([#51](https://github.com/sapphire-turtle/corundum-framework/pull/51))

### Fixed

- *(corundum-framework-platform)* a relaunch while closing still opens, per-user socket files, macOS socket in the data dir ([#61](https://github.com/sapphire-turtle/corundum-framework/pull/61))
- *(corundum-framework-platform)* keep the cache apart and merge an earlier Local directory ([#57](https://github.com/sapphire-turtle/corundum-framework/pull/57))
- *(corundum-framework-platform)* keep settings and data in Local on Windows ([#57](https://github.com/sapphire-turtle/corundum-framework/pull/57))
- *(docs)* the package crate's four parts, Taken, the apply contract and restart guard ([#51](https://github.com/sapphire-turtle/corundum-framework/pull/51))
- *(corundum-framework-platform)* keep the windows crate's file calls for every Windows build ([#57](https://github.com/sapphire-turtle/corundum-framework/pull/57))
- *(corundum-framework-platform)* no wait without a bound on Windows named pipes ([#61](https://github.com/sapphire-turtle/corundum-framework/pull/61))
- *(corundum-framework-gui)* a second start through the window options exits; activation waits for the first's reply ([#61](https://github.com/sapphire-turtle/corundum-framework/pull/61))
- *(corundum-framework-platform)* leave only the links a copy cannot make, keep the lock file ([#57](https://github.com/sapphire-turtle/corundum-framework/pull/57))
- *(corundum-framework-platform)* one migration at a time, reserved temporary names, links left in place ([#57](https://github.com/sapphire-turtle/corundum-framework/pull/57))
- *(corundum-framework-platform)* keep a failed or cross-volume move from stranding data ([#57](https://github.com/sapphire-turtle/corundum-framework/pull/57))
- *(corundum-framework-package)* find the package through a link to its binary ([#51](https://github.com/sapphire-turtle/corundum-framework/pull/51))
- *(corundum-framework-platform)* keep the package's own Start menu shortcut ([#51](https://github.com/sapphire-turtle/corundum-framework/pull/51))
- warn about ~/.local/bin only once the login shell has said it is missing
- judge ~/.local/bin by the login shell's PATH; keep velopack's log to errors in the demo
- *(corundum-framework-gui)* name no About page in the by-the-app text ([#51](https://github.com/sapphire-turtle/corundum-framework/pull/51))
- *(corundum-framework-gui)* make the package dev-dependency path-only ([#51](https://github.com/sapphire-turtle/corundum-framework/pull/51))
- *(corundum-framework-package)* close the window after an apply, one apply at a time, none after a restart ([#51](https://github.com/sapphire-turtle/corundum-framework/pull/51))
- *(corundum-framework-gui)* keep the update badge to show a failed restart ([#51](https://github.com/sapphire-turtle/corundum-framework/pull/51))
- *(corundum-framework-gui)* name the QR code's texture apart from the message ids
- *(corundum-framework-package)* leave another program's command link alone ([#51](https://github.com/sapphire-turtle/corundum-framework/pull/51))
- *(corundum-framework-package)* let Update.exe leave the console shim's job ([#51](https://github.com/sapphire-turtle/corundum-framework/pull/51))
- *(corundum-framework-package)* keep a downloaded update ready across later checks ([#51](https://github.com/sapphire-turtle/corundum-framework/pull/51))

### Other

- Merge remote-tracking branch 'origin/main' into feat/61-single-instance
- Merge remote-tracking branch 'origin/main' into fix/57-local-data
- *(corundum-framework-platform)* put icon and launcher behind features ([#62](https://github.com/sapphire-turtle/corundum-framework/pull/62))
- Merge remote-tracking branch 'origin/main' into spike/velopack-demo
- Merge remote-tracking branch 'origin/main' into feat/qr-code
- Merge remote-tracking branch 'origin/main' into feat/media-session
- QR codes in the READMEs
- the media session in the crates' READMEs
- the media picker in the READMEs
- Merge pull request #66 from sapphire-turtle/refactor/62-light-update
- move the publisher namespace to net.sapphire-turtle ([#59](https://github.com/sapphire-turtle/corundum-framework/pull/59))
- *(corundum-framework-gui)* name the media picker plainly in docs built without it

## [0.3.0](https://github.com/sapphire-turtle/corundum-framework/compare/v0.2.1...v0.3.0) - 2026-10-27

### Added

- *(demo)* put the demo in the app menu
- *(corundum-framework-build)* embed the app icon in a Windows executable
- *(demo)* the updates panel on About
- *(corundum-framework-gui)* the update panel's row states
- *(corundum-framework-update)* move the release lookup and self-update from sapphire-framework
- *(corundum-framework-gui)* pick files and folders, and show them in the file manager
- *(corundum-framework-gui)* [**breaking**] every shell has the side pane; draw it with `show`
- *(corundum-framework-platform)* the macOS app bundle
- *(corundum-framework-platform)* the Windows Start-menu shortcut
- *(corundum-framework-platform)* render an app icon to PNG, icns and ico
- *(corundum-framework-platform)* the Linux desktop entry
- *(corundum-framework-platform)* the launcher module's spec, results and skip rules
- *(corundum-framework-gui)* register the launcher entry and match the window to it
- *(corundum-framework-gui)* the updates panel
- *(corundum-framework-update)* the advice's command on its own
- *(corundum-framework-update)* recognise an app installed from a store
- *(corundum-framework-update)* replace another program's executable
- *(corundum-framework-gui)* the side pane in the shell, and ShellApp
- *(corundum-framework-gui)* one side pane for the app, beside every screen
- *(corundum-framework-gui)* mix actions with screens, More in the footer's place, order in Settings
- *(corundum-framework-gui)* put what the rail cannot hold in a menu, and keep its order
- *(corundum-framework-gui)* keep the look in effect on the device
- *(corundum-framework-gui)* a detail pane, and a status bar to toggle it from
- *(corundum-framework-gui)* the Settings screen, moved from sapphire-framework-gui
- add the demo app corundum-framework-demo
- add the corundum-framework facade crate
- *(corundum-framework-platform)* a platform crate without egui

### Fixed

- *(corundum-framework-platform)* launcher final-review fixes
- *(corundum-framework-platform)* leave the macOS launcher out of iOS and Android test builds
- *(corundum-framework-platform)* follow the bundle's link to the real executable on macOS
- *(corundum-framework-platform)* report no app menu where there is none
- *(corundum-framework-platform)* store the shortcut's app id as a wide string
- *(corundum-framework-gui)* track running versions per row and resolve symlinked executables
- *(demo)* the updates panel on desktop only
- *(corundum-framework-gui)* keep an installing row from a late check or a stopped worker
- *(corundum-framework-update)* tighten replace_file tests
- *(corundum-framework-gui)* put the iOS window in a scene and take composing keyboards
- *(corundum-framework-platform)* use the sandbox's roots as a phone app's own dirs

### Other

- Merge pull request #48 from sapphire-turtle/docs/logo
- add corundum's logo and show it in the README
- correct the update feature notes and the worker-stopped wording
- *(corundum-framework-platform)* say when status is Unsupported
- *(corundum-framework-gui)* pin the row states' edge cases
- *(corundum-framework-update)* keep install-method tests off the host's store markers
- *(corundum-framework-update)* check the replaced file's mode exactly
- *(corundum-framework-gui)* name the file corundum.toml, and the store Store
- stand alone as sapphire-turtle/corundum-framework

## [0.2.1](https://github.com/sapphire-turtle/corundum-framework/compare/v0.2.0...v0.2.1) - 2026-10-25

### Fixed

- *(corundum-framework-gui)* put the iOS window in a scene and take composing keyboards

## [0.2.0](https://github.com/sapphire-turtle/corundum-framework/compare/v0.1.0...v0.2.0) - 2026-10-25

### Breaking

- *(corundum-framework-gui)* `DetailPane::ui`'s main view draws as the root — its own
  panels, then a `CentralPanel` — like the shell's content; a `main` closure that drew
  straight into the pane's `ui` now draws its own `CentralPanel`.
- *(corundum-framework-gui)* the shell's bottom bar keeps full-size buttons instead of
  narrowing them, and with the rail puts what does not fit into a More menu that takes the
  footer's place (Settings goes into the menu first).
- *(corundum-framework-gui)* the `serde` feature brings `toml` instead of `serde_json`.

### Added

- *(corundum-framework-gui)* the side pane in the shell, and `ShellApp`: `Shell::show`,
  `with_side_pane`, `with_status_bar`, `Side`
- *(corundum-framework-gui)* mix actions with screens on the rail (`Shell::from_items`,
  `RailItem`), the More menu, and the rail's order on a settings page
  (`settings::RailPage`, `RailOrder`)
- *(corundum-framework-gui)* keep the look in effect, the rail's order and the side column on
  the device in `corundum.toml` (`store`, `look`, with the `serde` feature)

## [0.1.0](https://github.com/sapphire-turtle/corundum-framework/releases/tag/v0.1.0) - 2026-10-25

The first release. `corundum-framework-gui` moved out of sapphire-framework, where it was
`corundum-gui`
([`crates/corundum-gui`](https://github.com/sapphire-turtle/sapphire-framework/tree/e716455a49daeaf9ab25e666f6cb99cf5e858f02/crates/corundum-gui)),
into this repository, with its history kept. Issue and pull request numbers in that
history refer to sapphire-framework; those below are this repository's.

### Added

`corundum-framework-gui`, as it came from sapphire-framework:

- `Shell`: the app's screens on a rail, a bottom bar when narrower than `COMPACT_WIDTH`,
  with a Settings footer and a slot of the app's own. Labels are message ids, translated
  when drawn.
- `theme`: OKLCH colours and WCAG contrast; light and dark, three contrast levels and an
  accent `Tint` (a palette colour, random or hashed from a name), turned into egui visuals
  and installed in the egui context. A theme settings widget and `TintPicker` (palette,
  hue/chroma disk, preview).
- `fonts`: the system CJK fallback font, found through CoreText on iOS and in the system
  font directories elsewhere, Android included.
- `icons`: Lucide icons and the SVG loader for them.
- `i18n`: Fluent translations looked up by id in the egui context (`tr!`), English and
  Japanese bundled, the system's languages read (through `LocaleList` on Android), a
  language picker, and `i18n::check` for tests: the translation files parse, every
  language has the same keys, and every id the code uses exists.
- `window::run` (feature `eframe`, default): the desktop window on wgpu, set up by `gpu`.
- `window::run_android` (feature `android`): the window on Android (GameActivity), with
  logcat, the clipboard and the window insets.
- Feature `serde`: `Serialize` / `Deserialize` on the theme and language settings.

`corundum-framework-gui`, new here:

- `icons`: Lucide icons for media apps such as asteria (#6): `picture` (Lucide's `image`),
  `images`, `music`, `list_music`, `smartphone`, `monitor_smartphone`, `play`, `pause`,
  `skip_back`, `skip_forward`, `volume_2`, `volume_x`, `star`, `tag`, `search`,
  `clipboard_copy`, `upload`, `download`, `cloud_off` and `panel_right`.
- `icons`: icons in theme colours (#12). `image_as` draws in a `Tone` of a `Swatch`,
  `image_in` and `paint` in a given colour, and `button` makes an icon button whose icon
  takes the colour of its state: stronger when hovered, the accent when selected, faded
  when disabled. `Shell`'s rail and bottom bar use it, so the open screen's icon is in the
  accent.
- `settings` (#27): the Settings screen, moved from sapphire-framework-gui without its
  storage. `Settings` holds the pages (`SettingsSection`) an app and the frameworks under
  it put in, by `SettingsGroup`, in a list beside the open page (narrow, one at a time
  under a way back); `SettingsLayout` is that layout alone, for a host that gives the list
  every frame. `scope_tabs` draws a tab per scope a setting can be kept in (`ScopeTab`,
  over the host's own scope type), and `AppearancePage` the theme and the language over
  them, giving back what changed (`AppearanceChange`) for the host to store.
- `detail::DetailPane` (#28): a main view and the detail of its item. Wide, the detail is
  in a right column (dragged wider or narrower) that `detail::toggle_ui` turns off and on;
  with it off, or no room for it, an opened detail is a card over the middle of the
  screen, closed by `×`, `Esc` or a click outside; on a phone it takes the main view's
  place under a way back.
- `Shell::ui_with_status` (#28): wide, a status bar along the window's bottom. The app
  fills it from the left (a log line, the services' state, the track playing); its right
  end holds the foot slot, moved there from the rail's foot, and the detail pane's toggle
  when the open screen has one. Narrow, there is no status bar and the foot stays on the
  bottom bar.

The other crates:

- `corundum-framework-platform` (#9), a crate without egui for what an app asks of the OS:
  `dirs` (config, data and cache roots, the `dirs` crate's on the desktops and the
  sandbox's on iOS and Android, and an app's own `AppDirs` under them: `<root>/<app
  name>` on the desktops, the sandbox's roots themselves on a phone (#26)), `locale`
  (`system_languages`, moved from the gui crate), `clipboard` and `insets` (Android, moved
  from the gui crate's `platform`), and `android` (`with_env`, the application context and
  the window's activity, for an app's own JNI calls).
- `corundum-framework` (#10), the facade over the crates: `platform` (default) and `gui`
  re-export them as modules; `eframe`, `android` and `serde` pass through to the gui crate.
  `eframe`, and `android` (which brings `eframe`), re-export eframe as
  `corundum_framework::eframe` (#22). The default leaves egui out, as sapphire-framework's
  facade leaves out its gui.
- `corundum-framework-demo` (#7, not published), in `demo/`: an app showing the shell, the
  theme, the fonts, the icons, the translations, the platform calls, the Settings screen
  and the detail pane, for the desktops (`cargo run -p corundum-framework-demo`), the iOS
  simulator (an XcodeGen project) and the Android emulator (a Gradle project,
  GameActivity). Mobile CI builds it, starts it on the simulator and the emulator, and
  uploads a screenshot.

### Changed

From `corundum-gui` in sapphire-framework:

- `corundum-framework-gui`: renamed from `corundum-gui` (lib `corundum_framework_gui`);
  its translations' bundle name is `corundum-framework-gui`. Message ids keep their
  `corundum-` prefix.
- `corundum-framework-gui`: the system's languages (`i18n::system_languages`, re-exported)
  and the Android clipboard and insets (`platform`) are read through
  `corundum-framework-platform`; the gui crate no longer depends on jni, ndk-context or
  sys-locale itself. `platform::clipboard_text` now reads the clipboard on Android without
  the `android` feature too.
- `corundum-framework-gui`: egui, eframe and egui_extras 0.37 (were 0.36). Apps must use
  egui 0.37 as well. On iOS, eframe is built without its `wayland` feature.

### Fixed

- `Shell`: a crowded bottom bar keeps the footer and the foot on the screen (#21). They
  keep the width they need at the bar's end; the screens and the actions share the rest,
  their buttons narrowing (a smaller icon, then less padding) when the cells do.
- `Shell`: keeps clear of egui's safe area (the status bar, the notch and the home
  indicator on iOS) (#5). The rail, the bar's buttons and the screens stay inside it; the
  bottom bar's fill runs on under the home indicator. A margin the app already keeps is not
  added again, so apps can drop their own.
- `window::run` on iOS: the picture is no longer stretched taller with its bottom (the
  Shell's bar) cut off (#20). eframe 0.37 made the wgpu surface the size of the safe area
  but laid egui out over the whole screen; the window now makes the surface the whole
  screen, and gives egui the safe area itself.
- `gpu::wgpu_options` asks for wgpu's default limits only as far as the adapter has them.
  The iOS simulator's GPU falls short of the defaults, and the window failed to open
  there.
- On Android, `gpu::wgpu_options` leaves out wgpu's debug labels in a debug build. The
  emulator's Vulkan driver crashed the app when wgpu named its objects.
- `window::run_android` reads the keyboard's text only while a field has focus.
  android-activity 0.6 slices that text from a null pointer until it is set (#19), and a
  debug build aborted on its first frame. Its docs also say to build android-activity
  without debug assertions in a debug build, as this workspace does, until #19 is fixed
  upstream.
