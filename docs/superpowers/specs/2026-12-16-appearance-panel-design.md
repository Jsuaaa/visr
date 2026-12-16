# Appearance panel: themes, colors and wallpaper from inside Visr

## Intent

Today the look of Visr changes only by editing TOML files by hand. The person wants to customize it
from inside the app, the first day, without touching code or files: pick a ready-made style, change
colors in a didactic panel, and put an image from their computer behind the whole window with a
glass-like feel (in the spirit of Apple's Liquid Glass).

## Goals

- An appearance panel in the app with:
  - **Styles**: pick one of the built-in themes (more than today's two) with a live preview.
  - **Colors**: change the colors that matter most (text, background, sidebar, accents) with a
    color picker and a hex field, seeing the result live. Edits are saved as the person's own
    theme, started from the style they picked.
  - **Wallpaper**: choose an image from the computer with the native file dialog. It sits behind
    everything: terminals, toolbar and sidebar.
  - **Wallpaper controls**: a dim slider (darker or lighter, so text reads), a "Blur" checkbox that
    blurs the image automatically, and a "Show behind sidebar" checkbox; when off, the sidebar uses
    a solid color the person can pick.
- Every change applies live and persists across restarts.
- Everything in the panel works from the keyboard and has a keybinding to open it.

## Non-goals

- A per-role editor for every one of the ~35 roles in the panel. The panel shows the important
  ones; the TOML file stays the place for the rest.
- Real Liquid Glass (refraction, specular highlights). GPUI does not offer it.
- Video or animated wallpapers, wallpaper slideshows.

## Anti-goals

- A second source of truth beside the theme files: the panel must not keep its own settings store.
- Breaking hand-written themes or `config.toml` comments.
- Blocking the UI while an image loads or blurs.
- Guarding readability: if the person picks an image that makes text unreadable, that is their
  choice. We give them dim and blur, and do not block anything.

## Approaches

1. **The panel writes the existing files** (chosen). Colors go into a user theme at
   `<config dir>/themes/<name>.toml`, and the theme choice and the wallpaper go into `config.toml`.
   Themes stay shareable and hand-editable.
2. A separate app-owned settings file. Rejected: two sources of truth that can disagree.
3. An in-app text editor for the TOML. Rejected: not didactic, which is the point.

## Decided (by the person)

- Storage is approach 1.
- **The wallpaper belongs to the person, not to the style.** It lives in `config.toml` and stays
  when the style changes.
- **Following the system stays the default.** With no style chosen, Visr switches between
  `default` and `default_light` as today. The panel offers "Match system"; picking a style, or
  editing colors, pins that theme (`theme = "<name>"`).
- **The sidebar keeps sharing `surface`** with the window background. No new color role. The
  "Sidebar / background" color in the panel edits `surface`, which also changes the other places
  that use it; that is accepted.
- The wallpaper covers the whole window, sidebar included, with an option to keep the sidebar solid.
- Dim and blur are the readability tools; nothing else limits the person.
- The blur uses the `image` crate as a direct dependency, pinned to the version GPUI already pulls
  in. `toml_edit` (already in the tree) is used to edit `config.toml` without losing comments.

## Decided (by Claude, open to change)

- The chosen image is copied to `<config dir>/wallpapers/` and `config.toml` points at the copy, so
  it keeps working if the original moves. Removing the wallpaper does not delete the copy.
- The panel rewrites whole files only for user themes it created itself (marked by a header line).
  It never rewrites a hand-written theme: editing colors on one first saves a copy under a new
  name.

## Design

### Config format (config crate)

A new optional `[wallpaper]` table in `config.toml`:

```toml
[wallpaper]
image = "/Users/me/.config/visr/wallpapers/sea.jpg"  # absolute, or relative to the config dir
dim = 0.4               # -1.0 (lighter) .. 1.0 (darker); 0 = untouched
blur = true
behind_sidebar = true
```

- Absent table means no wallpaper, exactly like today.
- Out-of-range or wrongly typed values are reported like any invalid config value, and the rest
  applies.
- The config watcher already reloads `config.toml` on save, so wallpaper changes, whether made by
  the panel or by hand, apply live.
- `docs/themes.md` (or a new section in the config docs) and `CHANGELOG.md` are updated.

### Wallpaper rendering (app + ui)

- `app` reads and decodes the file (with `image::Limits` against decompression bombs), downscales
  it, blurs it with `fast_blur` if asked, and turns it into a GPUI image, all on the background
  executor. The task is stored on the workspace entity; the result is cached and redone only when
  path or blur changes. `render` never touches the file.
- Window layering, bottom to top: wallpaper image (cover-fit) -> dim overlay (black or white at
  `|dim|` alpha) -> chrome and terminals.
- While a wallpaper is active, the window root does not fill with `surface`, and the chrome and the
  terminal background draw translucent so the image shows. The alpha comes from the theme color
  when it has one; for opaque theme colors a fixed glass alpha token in `ui` is applied, so any
  theme works over a wallpaper without editing it.
- With `behind_sidebar = false`, the sidebar draws `surface` fully opaque.
- The terminal palette today drops alpha when converting colors (terminal_view.rs); that path keeps
  alpha for the default background. Cell backgrounds the program set explicitly draw as usual.
- A missing or unreadable image shows one message (what failed, what to do) and the window falls
  back to the theme's solid colors.

### Appearance panel (app, components in ui)

- Opens from a menu item and a new keybinding (`open_appearance`), as an overlay over the workspace.
  Closing it returns focus where it was.
- Sections: Styles ("Match system" plus every built-in and user theme), Colors (a short list of
  roles with swatches), Wallpaper (Choose image, Remove, dim slider, Blur checkbox, Show behind
  sidebar checkbox).
- New `ui` components: color picker (saturation/value square, hue slider, hex field), slider and
  checkbox, if missing. Each draws all its states from tokens.
- Editing colors on a built-in or hand-written style first copies it to a panel-owned user theme
  (e.g. `custom.toml`), so built-ins are never changed. Writes are debounced while a slider or
  picker is dragged, and happen off the UI thread.
- The theme-file watcher does not watch `themes/`, so after writing a theme the panel triggers the
  existing theme reload itself.
- `config.toml` edits (theme line, `[wallpaper]`) go through `toml_edit`, keeping the rest of the
  file and its comments.

### Built-in styles

- Add a few curated built-in themes (dark and light) beside `default` and `default_light`, each
  setting every role.

## Phases

1. Config format: `[wallpaper]` table, parsing, validation, docs.
2. Wallpaper rendering: decode, blur, dim, translucent chrome and terminals, sidebar option.
3. Panel: styles list and wallpaper controls, writing theme and config.
4. Color editor and the color picker component.
5. More built-in styles.

Each phase ships on its own and is usable.

## Left to the builder

- Exact list of roles in the Colors section, panel layout and sizes (within `ui` tokens).
- Blur radius (a fixed, good-looking value) and the downscale before blurring.
- The glass alpha token value.
- Debounce interval for writes.
