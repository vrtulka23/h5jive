# App conventions

This directory owns the native Dear ImGui UI, session and pane state, settings,
exports, and background job coordination. Prepared-data rendering lives in
`../rendering/`, and native operations live in `../platform/`. `../app.rs`
declares the application root and wires the feature groups together. Cohesive
state groups live in `view_state.rs` (`SessionState`, `WorkspaceState`,
`DatasetState`, `HeatmapState`, `ProfileState`, `VolumeState`, `GeoState`); add
fields to the owning group rather than growing `App`. `MetadataState` owns the
metadata editor state and its read/write jobs. Read `docs/src/development.md`
before changing a cross-cutting flow.

1. Keep UI and interaction in the feature groups: `inspector/` owns views,
   details, labels, data toolkit, table reads, and pane jobs; `browser/` owns
   dataset catalog browsing; `shell/` owns layout, menus, shared UI, notices,
   file pickers, and workspace navigation. Put rendering calculations in
   `../rendering/`, native operations in `../platform/`, and GUI-independent
   data calculations and slice models in `../core/`. Reuse `h5jive-data` for
   file access. Plugins belong in `../plugins/`, with their own scoped
   `AGENTS.md`.
2. Keep source and dataset identity explicit as `(file slot, dataset path)`.
   Files A and B come from the same `App.session.files` slots throughout the UI.
   When a file or selection changes, invalidate dependent caches and jobs;
   follow the existing reset and generation patterns in `shell/layout.rs` and
   `inspector/jobs.rs`.
3. Do costly file reads and refinements outside the frame loop. Start work with
   `BackgroundJob` or `ProgressJob`; they own worker threads, cancellation, and
   stale-result rejection. Do not add raw channel receivers or `try_recv` loops
   outside `background_job.rs`. Keep each frame responsive and surface worker
   failures through notices.
4. Use `Settings` for behavior and sizes that users should configure, and
   update the matching DIPL schema and source file in `settings/runtime/`.
   Local overrides, caches, and registered resources live in `settings/user/`
   and compose after the runtime project; do not apply them from the runtime
   `DIPfile`. Build-only constants live in `settings/build/`. Use palette colors
   and the shared UI helpers rather than hardcoded theme colors.
   GUI appearance profiles own interface chrome and non-data status colors.
   Data color profiles (`DataColorProfile`, `Settings::data_colors`, and
   `Settings::data_colormap`) own every data-semantic color: continuous
   colormaps, colorbars, heatmap/volume/geospatial data rendering, data-value
   table and statistics tinting, and NaN, +Inf, -Inf, fill, and their
   visibility controls. Never use GUI palette colors for data semantics, and
   never use data special colors for chrome or plugin status. Give new
   non-data statuses dedicated `Palette` fields. Special-value colors must
   pass the CIELAB contrast validation in `settings.rs` against the sampled
   active colormap and the other special colors.
   All buttons, including modal popup and dialog buttons, use the global button
   colors from `shell/ui_style.rs`, applied by `shell/layout.rs`. Reuse the shared spacing
   roles and text helpers from `shell/ui_style.rs` for panels, compact controls,
   dialog content, empty states, and inline validation. Do not locally override
   `StyleColor::Button`,
   `ButtonHovered`, or `ButtonActive` for popup actions, and do not reintroduce
   accent-orange dialog buttons. Use `draw_dialog_button` for sized dialog
   actions so the shared theme stays authoritative.
5. Preserve Dear ImGui scope pairing and stable widget IDs. Use a bounded
   `ListClipper` or table scrolling for large lists. Keep view and plugin
   selections usable when files are absent or loading.
   Put general explanations for the active section in the top Help menu's
   "Help for current section" popup, not among controls or inside the viewer.
   Help-menu popups use "Help" as their window title; put the specific topic
   title as the first heading inside the dialog rather than duplicating it in
   the window chrome.
   Help content uses the reusable `shell/ui.rs` helpers: `help_title` for the topic
   title, `help_heading` for accent-colored section headings,
   `help_paragraph` for muted wrapped explanation, and `help_code_block` for
   framed copy-ready examples. Label which file each example belongs to and
   keep source definitions separate from DIPfile imports. Use these helpers for
   every help popup rather than ad hoc colored text or unframed examples. Draw
   every help dialog through `App::draw_help_popup`; keep only the title and
   content body in its caller instead of duplicating modal sizing, padding,
   scrolling, or close-button setup.
   Help popup creation contract:
   - Add a `show_<topic>_help` flag to `WorkspaceState`, open it from the Help
     menu, and dispatch it from `draw_help_dialogs` through
     `App::draw_help_popup`. Do not call `begin_modal_popup_config` directly
     for a Help dialog.
   - Pass a `Help###<stable_id>` popup ID, a unique stable content child ID,
     the show flag consumed with `std::mem::take`, the topic title, and a body
     closure. The shell owns the standard size, accent title, separator, inner
     padding, scrolling, and title-bar `X` close control.
   - Begin the body with `help_heading(ui, palette, "Overview")`. Use
     `help_heading` for each other section, `help_paragraph` for prose, and
     `help_code_block` for copy-ready commands or file contents. Use
     `help_link` for external project or reference URLs.
   - Keep help copy ASCII-safe. Use `->` instead of typographic arrows and `-`
     instead of em dashes because those glyphs may be unavailable in the
     default UI font and render as `?`.
   - Never add a footer Close/Cancel button or duplicate the title, window
     size, padding, scroll child, or modal-open handling in a help caller.
   Add a topic in `shell/layout.rs` when adding an inspector view or workspace section.
   Give new interactive controls a short Tutorial tip through `item_tip` in
   `shell/tutorial_tips.rs`. Preserve the normal tooltip when Tutorial tips are off; use an
   empty normal text if the control has no existing tooltip. Keep tips focused
   on the action the user can take. Use `item_plain_tip` or `show_plain_tip`
   for other tooltips so their text has the same padding.
   For non-interactive labels or sections that need a brief introduction, use
   the shared `tutorial_hint` helper in `shell/ui.rs`: a small circled `?` with a
   hover-only tooltip, not a clickable Help button. The helper applies the
   Tutorial tips visibility rule.
   Add transient application state notices with `App::show_notice` or the
   shared `NoticeCenter` and route all of them through the top-center status
   stack in `shell/layout.rs` and `draw_notice_bubble` in `shell/ui.rs`. This covers file
   opens, dataset scans and metadata, exports, searches, edits, view jobs, and
   plugin jobs. Derive loading text from active work; do not render separate
   loading, progress, or job-completion text inline. Loading bubbles are
   per-task and cancellable for read-only work; cancellation must leave the
   pre-loading caches and selection intact. Emit an Error notice when
   background work fails or a worker disconnects, even when a persistent panel
   error remains as an actionable fallback. Loading bubbles appear only while
   work is active. Info bubbles (neutral status) last 5 seconds, Success bubbles
   (completed operations) last 4 seconds, and Warning bubbles (recoverable
   problems) last 10 seconds. Error bubbles stay until their `[x]` control is
   clicked or the app programmatically dismisses them when their condition is
   resolved. Use the palette notice colors, not hardcoded colors, for blue
   loading/info, green success, amber warnings, and red errors. Do not add
   another notice field, toast, or overlay. Keep dialog/form validation,
   file-picker validation, and
   persistent actionable empty/error states inline. Figure-local render-quality
   badges such as Preview, Settled, Updating, Overview, Refining, or resolution
   details belong to the visualization itself; keep them only when they
   describe the displayed data rather than duplicating app-wide work. Loading
   and notices stack through this same mechanism, oldest first so new bubbles
   append at the bottom; bubbles must remain visible and dismissible above
   modal overlays.
6. Run `cargo fmt --all`, `cargo check -p h5jive`, and relevant tests. Run the
   full suite with `cargo test -p h5jive -- --test-threads=1` because DIPL and
   Dear ImGui tests share process state.
