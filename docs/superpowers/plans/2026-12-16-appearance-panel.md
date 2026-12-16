# Appearance panel Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Let a person pick a style, edit the main colors and set a blurred, dimmed wallpaper behind the whole window from an in-app panel, saved to `config.toml` and user theme files.

**Architecture:** `config` gains a `[wallpaper]` table and pure "edit this TOML text" functions (via `toml_edit`); `theme` gains serialization and more built-ins; `app` decodes and blurs the image on the background executor, layers it under translucent chrome and terminals, and hosts the panel as an overlay over the main area; `ui` gains checkbox, slider and color picker components.

**Tech Stack:** Rust 2024, GPUI 0.2.2, `image` 0.25.10 (direct, same version GPUI uses), `toml_edit` 0.25.19 (direct, already in `Cargo.lock`).

**Spec:** `docs/superpowers/specs/2026-12-16-appearance-panel-design.md`

## Global Constraints

- Follow `AGENTS.md` in full: no `.unwrap()`, no `#[allow]`, `//!` on new modules, `///` on new types, 2-space indent, 100 columns, no hardcoded colors outside `ui`, no I/O in `render`, every spawned `Task` stored in a field.
- New deps go in `[workspace.dependencies]`: `image = "0.25.10"`, `toml_edit = "0.25.19"`. Only `app` uses `image`; only `config` uses `toml_edit`. No other new dependency.
- Dependency direction unchanged: `config` and `theme` stay GPUI-free.
- `config.toml` is only ever edited through `toml_edit`, keeping comments and unrelated keys byte-for-byte.
- The panel rewrites a theme file only if its first line is exactly `# Written by Visr's appearance panel.`
- Built-in themes are never written to disk by the panel.
- Copy is sentence case with no trailing period on labels ("Choose image", "Show behind sidebar", "Match system").
- Each task adds its `CHANGELOG.md` line under `## [Unreleased]` (when visible) and updates `docs/themes.md` for format changes.
- Checks per task: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --features gpui/runtime_shaders -- -D warnings`, `cargo test --workspace --features gpui/runtime_shaders`. (`gpui/runtime_shaders` only because this machine has no Xcode `metal`; never add it to a Cargo.toml.)

## Review Focus

1. A non-image or truncated file picked as wallpaper: one notice saying the image could not be read, solid theme colors, no panic. (Task 4 test `prepare_rejects_non_image`.)
2. A huge image (e.g. 12000x8000): decode bounded by `image::Limits`, result downscaled, UI never blocks. (Task 4 test `prepare_downscales_large_images`.)
3. Hand-written `config.toml` with comments and a `[keys]` table survives every panel edit. (Task 2 test `set_wallpaper_keeps_comments_and_keys`.)
4. Windows paths with backslashes round-trip through `config.toml`. (Task 2 test `wallpaper_path_with_backslashes_round_trips`.)
5. Dragging the dim slider or color picker does not write the file on every mouse move; the last value is the one saved. (Task 7 debounce: a single stored `Task` replaced on each change.)

---

### Task 1: `[wallpaper]` in the config

**Files:**
- Modify: `crates/config/src/lib.rs` (types, `RawConfig`, `Config::parse`, `Config::load`, tests)
- Modify: `docs/themes.md` (new "Wallpaper" section: keys, ranges, path resolution)
- Modify: `CHANGELOG.md`

**Interfaces:**
- Produces:
  - `pub struct Wallpaper { pub image: PathBuf, pub dim: f32, pub blur: bool, pub behind_sidebar: bool }` (`Debug, Clone, PartialEq`)
  - `Config.wallpaper: Option<Wallpaper>`
  - Defaults when a key is missing: `dim = 0.0`, `blur = false`, `behind_sidebar = true`. `image` is required; a table without it is a `ConfigError` like any other bad value.

- [ ] **Step 1: Write the failing tests** in `crates/config/src/lib.rs` `mod tests`:

```rust
#[test]
fn no_wallpaper_table_means_no_wallpaper() {
  assert_eq!(Config::parse("").expect("valid").wallpaper, None);
}

#[test]
fn wallpaper_table_is_read_with_defaults() {
  let config = Config::parse("[wallpaper]\nimage = \"/a/b.png\"\n").expect("valid");
  assert_eq!(
    config.wallpaper,
    Some(Wallpaper { image: "/a/b.png".into(), dim: 0.0, blur: false, behind_sidebar: true })
  );
}

#[test]
fn wallpaper_dim_out_of_range_is_clamped_and_reported() {
  let config = Config::parse("[wallpaper]\nimage = \"/a.png\"\ndim = 3.0\n").expect("valid");
  assert_eq!(config.wallpaper.expect("set").dim, 1.0);
  assert!(config.messages.iter().any(|m| m.contains("wallpaper.dim")));
}

#[test]
fn relative_wallpaper_path_resolves_against_the_config_folder() {
  let dir = std::env::temp_dir().join("visr-wallpaper-rel");
  std::fs::create_dir_all(&dir).expect("temp dir");
  let path = dir.join("config.toml");
  std::fs::write(&path, "[wallpaper]\nimage = \"wallpapers/x.png\"\n").expect("write");
  let config = Config::load(&path).expect("valid");
  assert_eq!(config.wallpaper.expect("set").image, dir.join("wallpapers/x.png"));
}
```

- [ ] **Step 2: Run** `cargo test -p config wallpaper` — expected: FAIL, `Wallpaper` not defined.
- [ ] **Step 3: Implement.** Add `wallpaper: Option<RawWallpaper>` to `RawConfig` (`RawWallpaper` with `#[serde(deny_unknown_fields)]`, optional `dim`/`blur`/`behind_sidebar`). Clamp `dim` to `-1.0..=1.0`, pushing `"wallpaper.dim must be between -1 and 1; using {clamped}"` to `messages`. In `Config::load`, join a relative `image` onto `path.parent()`.
- [ ] **Step 4: Run** `cargo test -p config` — expected: PASS.
- [ ] **Step 5: Commit** `feat(config): read a wallpaper table from config.toml`

---

### Task 2: Editing `config.toml` and listing themes

**Files:**
- Modify: `Cargo.toml` (`toml_edit = "0.25.19"`), `crates/config/Cargo.toml`
- Create: `crates/config/src/edit.rs` (`//! Rewrites single settings in config.toml text, keeping everything else.`)
- Modify: `crates/config/src/lib.rs` (`mod edit; pub use edit::{set_theme, set_wallpaper};`, `theme_names`, `wallpapers_dir`)

**Interfaces:**
- Consumes: `Wallpaper`, `ThemeChoice` (Task 1).
- Produces:
  - `pub fn set_theme(text: &str, choice: &ThemeChoice) -> Result<String, ConfigError>` — `System` removes the `theme` key, `Named(n)` sets it.
  - `pub fn set_wallpaper(text: &str, wallpaper: Option<&Wallpaper>) -> Result<String, ConfigError>` — `None` removes the table; `Some` writes all four keys, `image` as the absolute path string.
  - `pub fn theme_names(themes_dir: &Path) -> Vec<String>` — built-in names plus `*.toml` stems in `themes_dir`, sorted, deduplicated; a missing folder yields only built-ins.
  - `pub fn wallpapers_dir() -> PathBuf` — `config_path().with_file_name("wallpapers")`.

- [ ] **Step 1: Write the failing tests** in `edit.rs`:

```rust
const HAND_WRITTEN: &str = "# my settings\ntheme = \"default\" # pinned\n\n[keys]\nnew_tab = \"cmd-t\"\n";

#[test]
fn set_theme_system_removes_only_the_theme_line() {
  let out = set_theme(HAND_WRITTEN, &ThemeChoice::System).expect("valid");
  assert!(!out.contains("theme ="));
  assert!(out.contains("# my settings") && out.contains("new_tab = \"cmd-t\""));
}

#[test]
fn set_theme_named_replaces_the_value() {
  let out = set_theme(HAND_WRITTEN, &ThemeChoice::Named("custom".into())).expect("valid");
  assert!(out.contains("theme = \"custom\""));
  assert!(out.contains("# my settings"));
}

#[test]
fn set_wallpaper_keeps_comments_and_keys() {
  let w = Wallpaper { image: "/p/sea.jpg".into(), dim: 0.4, blur: true, behind_sidebar: false };
  let out = set_wallpaper(HAND_WRITTEN, Some(&w)).expect("valid");
  assert!(out.starts_with("# my settings\ntheme = \"default\" # pinned\n"));
  assert!(out.contains("new_tab = \"cmd-t\""));
  assert_eq!(Config::parse(&out).expect("valid").wallpaper, Some(w));
}

#[test]
fn set_wallpaper_none_removes_the_table() {
  let w = Wallpaper { image: "/p.jpg".into(), dim: 0.0, blur: false, behind_sidebar: true };
  let with = set_wallpaper("", Some(&w)).expect("valid");
  assert_eq!(set_wallpaper(&with, None).expect("valid").trim(), "");
}

#[test]
fn wallpaper_path_with_backslashes_round_trips() {
  let w = Wallpaper { image: r"C:\Users\me\sea.jpg".into(), dim: 0.0, blur: false, behind_sidebar: true };
  let out = set_wallpaper("", Some(&w)).expect("valid");
  assert_eq!(Config::parse(&out).expect("valid").wallpaper.expect("set").image, w.image);
}

#[test]
fn unparsable_text_is_an_error_not_a_rewrite() {
  assert!(set_theme("theme = = \"x\"", &ThemeChoice::System).is_err());
}
```

And in `lib.rs` tests: `theme_names_lists_builtins_and_user_files` (temp dir with `mine.toml` and `default.toml` → contains `"mine"`, `"default"` once, all built-ins).

- [ ] **Step 2: Run** `cargo test -p config edit` — expected: FAIL, functions not defined.
- [ ] **Step 3: Implement** with `toml_edit::DocumentMut`; `dim` written rounded to two decimals. `theme_names` uses `theme::builtin_names()` from Task 3, so **run Task 3 before this task** (order: 1, 3, 2, 4, 5, 6, 7).
- [ ] **Step 4: Run** `cargo test -p config` — expected: PASS.
- [ ] **Step 5: Commit** `feat(config): edit the theme and wallpaper settings in place`

---

### Task 3: Theme serialization and more built-in styles

**Files:**
- Modify: `crates/theme/src/lib.rs`
- Create: `crates/theme/themes/midnight.toml`, `ember.toml` (dark), `paper.toml`, `mist.toml` (light) — original palettes, every role set
- Modify: `docs/themes.md` (built-in list), `CHANGELOG.md`

**Interfaces:**
- Produces:
  - `pub const PANEL_HEADER: &str = "# Written by Visr's appearance panel.";`
  - `pub fn builtin_names() -> &'static [&'static str]` — `["default", "default_light", "midnight", "ember", "paper", "mist"]`.
  - `pub fn to_toml(theme: &Theme, name: &str) -> String` — starts with `PANEL_HEADER`, then `[meta]`, `[ui]`, `[terminal]` with every role as `#rrggbb` (or `#rrggbbaa` when `a != 255`).
  - `pub fn is_panel_owned(text: &str) -> bool` — first line equals `PANEL_HEADER`.

- [ ] **Step 1: Write the failing tests:**

```rust
#[test]
fn every_builtin_round_trips_through_to_toml() {
  for name in builtin_names() {
    let parsed = builtin(name).expect("built-in exists");
    assert!(parsed.issues.is_empty(), "{name} has issues: {:?}", parsed.issues);
    let again = parse(&to_toml(&parsed.theme, name)).expect("valid");
    assert_eq!(again.theme, parsed.theme, "{name}");
  }
}

#[test]
fn to_toml_is_marked_as_panel_owned() {
  let text = to_toml(&default_theme(Appearance::Dark).theme, "x");
  assert!(is_panel_owned(&text));
  assert!(!is_panel_owned(DEFAULT_SOURCE));
}

#[test]
fn alpha_is_kept_when_not_opaque() {
  let mut theme = default_theme(Appearance::Dark).theme;
  theme.ui.surface.a = 0x80;
  assert_eq!(parse(&to_toml(&theme, "x")).expect("valid").theme.ui.surface.a, 0x80);
}
```

(Use the real field name of `ParsedTheme`'s issue list if it differs from `issues`.)

- [ ] **Step 2: Run** `cargo test -p theme` — expected: FAIL.
- [ ] **Step 3: Implement**; register the four files in `builtin()` with `include_str!`.
- [ ] **Step 4: Run** `cargo test -p theme` — expected: PASS.
- [ ] **Step 5: Commit** `feat(theme): add four built-in styles and write themes back to toml`

---

### Task 4: Decoding and blurring the wallpaper

**Files:**
- Modify: `Cargo.toml` (`image = "0.25.10"`), `crates/app/Cargo.toml`
- Create: `crates/app/src/wallpaper.rs` (`//! Turns the configured wallpaper file into pixels ready to draw. No GPUI here except the final conversion.`)

**Interfaces:**
- Produces:
  - `pub(crate) enum WallpaperError { Read(PathBuf, String), Decode(PathBuf, String) }` with `Display` as full sentences: "Couldn't read the wallpaper {path}: {why}. Choose another image in Appearance."
  - `pub(crate) fn prepare(path: &Path, blur: bool) -> Result<image::RgbaImage, WallpaperError>`
  - `pub(crate) fn to_render_image(pixels: image::RgbaImage) -> std::sync::Arc<gpui::RenderImage>` — swaps R and B per pixel (GPUI expects BGRA), one `image::Frame`.
- Values: `image::Limits` with `max_image_width/height = 16_384` and `max_alloc = 512 MiB`. Unblurred: downscale so the long edge ≤ 3840 (`FilterType::Triangle`). Blurred: downscale to long edge 960, then `fast_blur(24.0)`.

- [ ] **Step 1: Write the failing tests** (write test PNGs with `image::RgbaImage::new(w, h).save(path)` into `std::env::temp_dir()`):

```rust
#[test] fn prepare_reads_a_small_png() { /* 64x32 -> Ok, dims 64x32 */ }
#[test] fn prepare_downscales_large_images() { /* 5000x2000 -> long edge 3840 */ }
#[test] fn prepare_blurred_is_small() { /* 2000x1000, blur -> long edge 960 */ }
#[test] fn prepare_rejects_non_image() { /* file with b"not an image" -> Err(Decode(..)) */ }
#[test] fn prepare_reports_a_missing_file() { /* -> Err(Read(..)) */ }
```

- [ ] **Step 2: Run** `cargo test -p visr wallpaper` — expected: FAIL.
- [ ] **Step 3: Implement** `prepare` with `ImageReader::open(path)?.with_guessed_format()`, `.limits(..)`, `.decode()`.
- [ ] **Step 4: Run** `cargo test -p visr wallpaper` — expected: PASS.
- [ ] **Step 5: Commit** `feat(app): decode, downscale and blur the wallpaper image`

---

### Task 5: Drawing the wallpaper behind translucent chrome and terminals

**Files:**
- Modify: `crates/ui/src/tokens.rs` (`pub const GLASS_ALPHA: f32 = 0.72;`)
- Modify: `crates/ui/src/colors.rs` (`pub fn glass(color: Hsla) -> Hsla` — alpha becomes `color.a.min(GLASS_ALPHA)`; `pub fn dim_overlay(dim: f32) -> Hsla` — black at `dim` alpha when `dim > 0`, white at `-dim` when `< 0`, transparent at 0; doc comment says this is a brightness shift, not a theme role, and is the one place those values live)
- Modify: `crates/app/src/workspace/mod.rs` (fields), `reload.rs` (`apply_config` starts the load), `render.rs` (layers), `sidebar.rs` (opaque `surface` when `!behind_sidebar`), `crates/app/src/terminal_view.rs` (`set_config` stores whether a wallpaper is active; default background drawn with `glass`)
- Modify: `CHANGELOG.md`, `docs/themes.md` (how translucency works)

**Interfaces:**
- Consumes: `Config.wallpaper` (Task 1), `prepare`, `to_render_image`, `WallpaperError` (Task 4).
- Produces on `Workspace`: `wallpaper: Option<Arc<RenderImage>>`, `wallpaper_source: Option<(PathBuf, bool)>` (path and blur last loaded), `wallpaper_error: Option<SharedString>`, `_wallpaper_load: Option<Task<()>>`, and `pub(super) fn load_wallpaper(&mut self, cx: &mut Context<Self>)` which reloads only when `(image, blur)` differs from `wallpaper_source`, clears everything when `config.wallpaper` is `None`.

- [ ] **Step 1: Write the failing tests** in `ui/src/colors.rs`:

```rust
#[test] fn glass_caps_alpha() { assert_eq!(glass(hsla(0., 0., 0., 1.)).a, GLASS_ALPHA); }
#[test] fn glass_keeps_lower_alpha() { assert_eq!(glass(hsla(0., 0., 0., 0.3)).a, 0.3); }
#[test] fn dim_overlay_darkens_and_lightens() {
  assert_eq!(dim_overlay(0.4).l, 0.0); assert_eq!(dim_overlay(0.4).a, 0.4);
  assert_eq!(dim_overlay(-0.5).l, 1.0); assert_eq!(dim_overlay(0.0).a, 0.0);
}
```

- [ ] **Step 2: Run** `cargo test -p ui` — expected: FAIL.
- [ ] **Step 3: Implement the helpers**, then the app wiring: root drops `.bg(colors.surface)` when `self.wallpaper.is_some()` and gets two absolute full-size children first: `img(image).object_fit(ObjectFit::Cover)` and a div with `dim_overlay(dim)`. Chrome surfaces drawn over the wallpaper use `glass(..)`. The load runs `prepare` on the background executor and builds the `RenderImage` in the foreground continuation. `wallpaper_error` renders like `theme_notice`.
- [ ] **Step 4: Run** `cargo test --workspace` and clippy — expected: PASS.
- [ ] **Step 5: Manual check list** (for the person): add `[wallpaper]` by hand; check dark and light themes, blur on/off, dim -1/0/1, `behind_sidebar` both ways, a deleted image path shows the notice.
- [ ] **Step 6: Commit** `feat(app): draw the configured wallpaper behind the window`

---

### Task 6: Checkbox, slider and color picker components

**Files:**
- Create: `crates/ui/src/checkbox.rs`, `crates/ui/src/slider.rs`, `crates/ui/src/color_picker.rs`
- Modify: `crates/ui/src/lib.rs`

**Interfaces:**
- Produces (all `RenderOnce`, plain data plus callbacks, every state from tokens, hit target ≥ `MIN_HIT_HEIGHT`, focusable with a visible focus ring):
  - `Checkbox::new(id, label: SharedString, checked: bool, on_toggle: impl Fn(bool, &mut Window, &mut App))` — space/enter toggles.
  - `Slider::new(id, value: f32, range: RangeInclusive<f32>, step: f32, on_change: impl Fn(f32, &mut Window, &mut App))` — drag and click on the track; left/right arrows move by `step`.
  - `ColorPicker::new(id, color: theme::Rgba, on_change: impl Fn(theme::Rgba, &mut Window, &mut App))` — saturation/value square, hue strip, hex field using the existing `text_field`.
  - Pure helpers in `color_picker.rs`: `pub fn rgba_to_hsv(c: theme::Rgba) -> (f32, f32, f32)`, `pub fn hsv_to_rgba(h: f32, s: f32, v: f32, a: u8) -> theme::Rgba`, `pub fn parse_hex_input(text: &str) -> Option<theme::Rgba>` (accepts with or without `#`, 6 or 8 digits).
  - Pure helper in `slider.rs`: `pub fn value_at(x: f32, width: f32, range: RangeInclusive<f32>, step: f32) -> f32` (clamped, snapped to `step`).

- [ ] **Step 1: Write the failing tests:** `hsv_round_trips_primary_and_gray_colors` (red, green, blue, `#808080`, `#141516` round-trip exactly), `parse_hex_input_accepts_with_and_without_hash`, `parse_hex_input_rejects_bad_text` (`"#12"`, `"zzzzzz"`), `value_at_clamps_and_snaps` (`value_at(-5., 100., -1.0..=1.0, 0.05) == -1.0`, `value_at(50., 100., ..) == 0.0`, `value_at(51., 100., ..) == 0.0` snapped).
- [ ] **Step 2: Run** `cargo test -p ui` — expected: FAIL.
- [ ] **Step 3: Implement** the helpers and components.
- [ ] **Step 4: Run** `cargo test -p ui` and clippy — expected: PASS.
- [ ] **Step 5: Commit** `feat(ui): add checkbox, slider and color picker`

---

### Task 7: The appearance panel

**Files:**
- Modify: `crates/config/src/lib.rs` (`Action::OpenAppearance`, `"open_appearance"`), `crates/config/defaults/macos.toml` (`open_appearance = "cmd-,"`), `crates/config/defaults/other.toml` (`open_appearance = "ctrl-,"`)
- Create: `crates/app/src/workspace/appearance.rs` (`//! The appearance panel: styles, colors and wallpaper, saved to config.toml and a user theme.`)
- Modify: `crates/app/src/workspace/mod.rs`, `actions.rs`, `render.rs`, `crates/app/src/menu.rs` (a "Appearance" menu item showing the shortcut)
- Modify: `CHANGELOG.md`, `docs/themes.md` (the panel, and that it writes `custom.toml`)

**Interfaces:**
- Consumes: `set_theme`, `set_wallpaper`, `theme_names`, `wallpapers_dir` (Task 2); `to_toml`, `is_panel_owned` (Task 3); `load_wallpaper` (Task 5); components (Task 6); existing `reload_theme`, `apply_theme`, `check_config`.
- Produces on `Workspace`: `appearance: Option<AppearancePanel>` (open state, focus to restore, the theme being edited), `_appearance_write: Option<Task<()>>` (replaced on each change = debounce).
- Behavior:
  - Open/close with `OpenAppearance` and the close button; absolute overlay over the main area (`render.rs`), animated through `ui::motion`; closing returns focus to where it was.
  - **Styles:** "Match system" then `theme_names(&themes_dir())`. Clicking writes `set_theme` to `config.toml` off the UI thread, then `check_config` applies it.
  - **Colors:** rows for `ui.surface` ("Background and sidebar"), `ui.text` ("Text"), `ui.text_muted` ("Muted text"), `ui.border_focused` ("Focused pane edge"), `ui.button_primary` ("Accent"), `terminal.foreground` ("Terminal text"), `terminal.background` ("Terminal background"), `terminal.cursor` ("Cursor"), `terminal.selection` ("Selection"). A change applies in memory at once with `apply_theme`. The write is debounced 250 ms: if the active theme's file is panel-owned, overwrite it; otherwise write `custom.toml` (or `custom_2.toml`, … if a non-panel-owned `custom.toml` exists) with `to_toml`, and set `theme` to it.
  - **Wallpaper:** "Choose image" uses `cx.prompt_for_paths` (files only, single); the file is copied to `wallpapers_dir()` as `<stem>-<unix seconds>.<ext>` off the UI thread, then `set_wallpaper`. "Remove" writes `None`. Dim slider (`-1.0..=1.0`, step `0.05`), "Blur" checkbox, "Show behind sidebar" checkbox: each applies in memory at once (`config.wallpaper` then `load_wallpaper`) and writes `set_wallpaper` debounced 250 ms.
  - Any write error becomes a full-sentence notice: "Couldn't save {file}: {why}."

- [ ] **Step 1: Write the failing tests** (pure helpers in `appearance.rs`):

```rust
#[test] fn custom_theme_name_skips_hand_written_files() {
  // temp themes dir with hand-written custom.toml -> "custom_2"; empty dir -> "custom";
  // panel-owned custom.toml -> "custom"
}
#[test] fn copied_wallpaper_name_keeps_the_extension() {
  assert_eq!(copied_wallpaper_name(Path::new("/x/Sea View.JPG"), 1700000000), "Sea View-1700000000.JPG");
}
```

with `fn custom_theme_name(themes_dir: &Path) -> String` and `fn copied_wallpaper_name(source: &Path, unix_seconds: u64) -> String`. Plus in config: `open_appearance_has_a_default_key_on_every_platform` mirroring `folder_actions_have_a_default_key_on_every_platform`.

- [ ] **Step 2: Run** `cargo test --workspace appearance` — expected: FAIL.
- [ ] **Step 3: Implement** the helpers, the action, the panel and the writes.
- [ ] **Step 4: Run** `cargo test --workspace`, fmt, clippy — expected: PASS.
- [ ] **Step 5: Manual check list** (for the person): open with the shortcut and the menu; pick every style and "Match system" (toggle the OS appearance); edit each color and restart to see it kept; check `config.toml` comments survive; choose a JPG and a PNG, drag dim, toggle blur and sidebar; Remove; keyboard-only pass through the panel; dark and light themes; macOS and Windows.
- [ ] **Step 6: Commit** `feat(app): add the appearance panel`
