# Shell conventions

This group owns global layout and menus, shared UI helpers, notices, file
pickers and drops, resource-monitor presentation, tutorial tips, and startup
reporting. It coordinates features without owning their scientific
calculations.

- Use `platform` for native dialogs, directory discovery, process counters,
  capture, launch, and updater mechanics; keep policy and notices here.
- Keep the dataset catalog browser in `app/browser/` distinct from the shell
  filesystem picker.
- Preserve shared button theming, stable widget IDs, help-popup helpers, and
  top-center notice routing. Follow `../AGENTS.md` for notice semantics.
