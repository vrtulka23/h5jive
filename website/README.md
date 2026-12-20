# H5Jive project page

This is a static Astro site introducing the H5Jive desktop application.
It is intentionally independent of the Rust app and needs no database or
runtime service.

From the repository root, start the local site with `./h5jive.sh --website`.
Astro prints the preview URL (normally `http://127.0.0.1:4321/`); press Ctrl+C
to stop the server. Install the locked dependencies first if needed:

```sh
cd website
npm ci
```

```sh
npm run dev
npm run build
npm run preview
```

Astro writes the static site to `dist/`. The project guide lives in `../docs/`.
The local Astro server serves only the website, so `/guide/` links are available
after the Pages workflow builds and copies the mdBook guide, not during a plain
local website preview.
The [Pages workflow](../.github/workflows/pages.yml) builds both and publishes
the guide at `/guide/`. It runs when the root README, documentation, or website
changes on `main`.

Page copy for views, features, and plugins lives in `src/data/`; the page
templates render those list-based catalogs. The website is the product tour:
keep catalog entries concise and user-facing, and link task steps, settings,
format details, and scientific methods to the corresponding guide page. Put
implementation details, DIPL paths, and source workflows in the guide rather
than repeating them on the site.

Guide links use the mdBook output under `../guide/` (for example
`../guide/views.html#3d-projection` and `../guide/dataset-browser.html`).
When a guide heading changes, update the matching `guide` field in `src/data/`
and the page templates.

## Keeping screenshots in sync

Application screenshots live in the repository-root `assets/` directory, while
the website serves its copies from `website/public/`. After regenerating or
replacing a screenshot, copy the fresh files into the public directory with:

```sh
./scripts/sync-website-images.sh
```

The script only writes PNG files that are missing or different in
`website/public/`, leaving website-only files such as the logo and favicon
untouched.

## Capturing screenshots

The reproducible catalog is the capture-only DIPL project in
`settings/scenes/`; see [`settings/scenes/README.md`](../settings/scenes/README.md)
for scene fields, semantic regions, and override layering. Capture all catalog
scenes from the repository root with:

```sh
./scripts/capture-screenshots.sh
```

Set `H5JIVE_BIN=target/debug/h5jive` to reuse an existing build, or pass scene
names after the script to capture only those scenes. Captures run the normal GUI
renderer offscreen and replace the current user's home directory with the
neutral `/home/user` (or `C:\Users\user` on Windows), so no personal names or
directory layouts enter the repository.

When a semantic-region capture changes size, update the matching `imageWidth`
and `imageHeight` values in `src/data/` as well.
