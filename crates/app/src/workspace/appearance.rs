//! The appearance panel: styles, colors and wallpaper, saved to config.toml and a user theme.
//!
//! A change shows at once, in memory, and is written to disk a moment later off the UI thread.
//! Drawing the panel is in `appearance_view`.

use std::cell::Cell;
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::time::UNIX_EPOCH;

use config::Wallpaper;
use gpui::PathPromptOptions;
use theme::{Rgba, Theme};
use ui::color_picker::parse_hex_input;

use super::appearance_write::{copied_wallpaper_name, copy_image, write};
use super::*;

/// How long the panel waits for a slider or a color to stop moving before it writes the file.
const DEBOUNCE: Duration = Duration::from_millis(250);

/// The values the dim slider covers: from lighter to darker.
pub(super) const DIM_RANGE: RangeInclusive<f32> = -1.0..=1.0;
/// How far one step of the dim slider moves.
pub(super) const DIM_STEP: f32 = 0.05;

/// The theme colors the panel lets a person change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
  Background,
  Text,
  MutedText,
  FocusedEdge,
  Accent,
  TerminalText,
  TerminalBackground,
  Cursor,
  Selection,
}

impl Role {
  /// Every role, in the order the panel lists them.
  pub(super) const ALL: [Role; 9] = [
    Role::Background,
    Role::Text,
    Role::MutedText,
    Role::FocusedEdge,
    Role::Accent,
    Role::TerminalText,
    Role::TerminalBackground,
    Role::Cursor,
    Role::Selection,
  ];

  pub(super) fn index(self) -> usize {
    self as usize
  }

  pub(super) fn label(self) -> &'static str {
    match self {
      Role::Background => "Background and sidebar",
      Role::Text => "Text",
      Role::MutedText => "Muted text",
      Role::FocusedEdge => "Focused pane edge",
      Role::Accent => "Accent",
      Role::TerminalText => "Terminal text",
      Role::TerminalBackground => "Terminal background",
      Role::Cursor => "Cursor",
      Role::Selection => "Selection",
    }
  }

  pub(super) fn color(self, theme: &Theme) -> Rgba {
    match self {
      Role::Background => theme.ui.surface,
      Role::Text => theme.ui.text,
      Role::MutedText => theme.ui.text_muted,
      Role::FocusedEdge => theme.ui.border_focused,
      Role::Accent => theme.ui.button_primary,
      Role::TerminalText => theme.terminal.foreground,
      Role::TerminalBackground => theme.terminal.background,
      Role::Cursor => theme.terminal.cursor,
      Role::Selection => theme.terminal.selection,
    }
  }

  pub(super) fn set(self, theme: &mut Theme, color: Rgba) {
    match self {
      Role::Background => theme.ui.surface = color,
      Role::Text => theme.ui.text = color,
      Role::MutedText => theme.ui.text_muted = color,
      Role::FocusedEdge => theme.ui.border_focused = color,
      Role::Accent => theme.ui.button_primary = color,
      Role::TerminalText => theme.terminal.foreground = color,
      Role::TerminalBackground => theme.terminal.background = color,
      Role::Cursor => theme.terminal.cursor = color,
      Role::Selection => theme.terminal.selection = color,
    }
  }
}

/// A color field being edited under its row.
pub(super) struct ColorEdit {
  pub(super) role: Role,
  pub(super) field: Entity<TextField>,
  _events: Subscription,
}

/// The theme names the panel lists, once they have been looked up, with a focus handle each.
pub(super) struct Styles {
  pub(super) names: Vec<String>,
  /// "Match system" first, then one per name.
  pub(super) handles: Vec<FocusHandle>,
}

/// Where the keyboard can land in the panel, kept between frames.
pub(super) struct Handles {
  pub(super) close: FocusHandle,
  pub(super) colors: [FocusHandle; Role::ALL.len()],
  pub(super) choose: FocusHandle,
  pub(super) remove: FocusHandle,
  pub(super) dim: FocusHandle,
  pub(super) blur: FocusHandle,
  pub(super) sidebar: FocusHandle,
}

impl Handles {
  fn new(cx: &App) -> Self {
    Self {
      close: tab_stop(cx),
      colors: std::array::from_fn(|_| tab_stop(cx)),
      choose: tab_stop(cx),
      remove: tab_stop(cx),
      dim: tab_stop(cx),
      blur: tab_stop(cx),
      sidebar: tab_stop(cx),
    }
  }
}

fn tab_stop(cx: &App) -> FocusHandle {
  cx.focus_handle().tab_stop(true)
}

/// The open panel: sliding in, open or sliding out.
pub(super) struct AppearancePanel {
  /// The panel as a whole, so a click on empty space still puts the keyboard in it.
  pub(super) focus: FocusHandle,
  /// Where the keyboard was before the panel opened, to give it back on close.
  restore: Option<FocusHandle>,
  /// 0 away, 1 in place.
  pub(super) shown: Tween,
  /// Sliding out: dropped once it is gone.
  pub(super) closing: bool,
  /// `None` while the folder of themes is read.
  pub(super) styles: Option<Styles>,
  /// The active theme with the person's edits, which colors start from. `None` while it loads.
  pub(super) theme: Option<Theme>,
  pub(super) editing: Option<ColorEdit>,
  pub(super) handles: Handles,
  /// The scrolling part of the panel.
  pub(super) scroll: ScrollHandle,
  /// The row the scroll was last moved to, so it moves once per row the keyboard lands on.
  pub(super) scrolled_to: Cell<Option<usize>>,
  /// The look at the themes folder and the active theme.
  _load: Option<Task<()>>,
}

/// The app menu's Appearance item and its key act on the window in front.
pub(crate) fn toggle_appearance_in_active_window(cx: &mut App) {
  let Some(window) = cx
    .active_window()
    .and_then(|window| window.downcast::<Workspace>())
  else {
    return;
  };
  // Fails only when the window closed meanwhile, which leaves nothing to open the panel on.
  let _ = window.update(cx, |workspace, window, cx| {
    workspace.toggle_appearance(window, cx)
  });
}

impl Workspace {
  /// Opens the panel, or closes it when it is open. A closing panel opens again.
  pub(super) fn toggle_appearance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    match &self.appearance {
      Some(panel) if !panel.closing => self.close_appearance(window, cx),
      _ => self.open_appearance(window, cx),
    }
  }

  pub(super) fn open_appearance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    self.menu = None;
    self.toolbar_menu = None;
    let now = Instant::now();
    if let Some(panel) = &mut self.appearance {
      if panel.closing {
        // The keyboard is back out in the window; this is where it returns to.
        panel.restore = window.focused(cx);
      }
      panel.closing = false;
      panel.shown = panel.shown.retarget(1.0, now, motion::duration());
      window.focus(&panel.focus);
      cx.notify();
      return;
    }
    let choice = self.config.theme.clone();
    let system = system_appearance(window.appearance());
    let load = cx.spawn(async move |this, cx| {
      let (names, theme) = cx
        .background_executor()
        .spawn(async move {
          let dir = config::themes_dir();
          (
            config::theme_names(&dir),
            LoadedTheme::load(&choice, system, &dir).theme,
          )
        })
        .await;
      let _ = this.update(cx, |workspace, cx| {
        workspace.appearance_loaded(names, theme, cx)
      });
    });
    let focus = cx.focus_handle();
    let restore = window.focused(cx);
    window.focus(&focus);
    self.appearance = Some(AppearancePanel {
      focus,
      restore,
      shown: Tween::new(0.0, 1.0, now, motion::duration()),
      closing: false,
      styles: None,
      theme: None,
      editing: None,
      handles: Handles::new(cx),
      scroll: ScrollHandle::new(),
      scrolled_to: Cell::new(None),
      _load: Some(load),
    });
    cx.notify();
  }

  fn appearance_loaded(&mut self, names: Vec<String>, theme: Theme, cx: &mut Context<Self>) {
    let Some(panel) = self.appearance.as_mut() else {
      return;
    };
    let handles = (0..=names.len()).map(|_| tab_stop(cx)).collect();
    panel.styles = Some(Styles { names, handles });
    // A theme applied while this was loading is newer.
    panel.theme.get_or_insert(theme);
    panel._load = None;
    cx.notify();
  }

  /// Slides the panel out and gives the keyboard back to where it was, if it is still in the panel.
  pub(super) fn close_appearance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let Some(panel) = self.appearance.as_mut() else {
      return;
    };
    panel.closing = true;
    panel.shown = panel
      .shown
      .retarget(0.0, Instant::now(), motion::duration());
    let restore = panel.restore.take();
    if panel.focus.contains_focused(window, cx) {
      match restore {
        Some(handle) => window.focus(&handle),
        None => window.focus(&self.focus_handle),
      }
    }
    cx.notify();
  }

  /// The theme files change under the panel: the theme it edits is the one now applied.
  pub(super) fn note_theme_applied(&mut self, theme: &Theme) {
    if let Some(panel) = &mut self.appearance {
      panel.theme = Some(theme.clone());
    }
  }

  /// Picks a style from the list: "Match system" or a theme by name. It shows at once and is
  /// written to `config.toml` right away.
  pub(super) fn pick_style(
    &mut self,
    choice: ThemeChoice,
    window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    if self.config.theme == choice {
      return;
    }
    self.config.theme = choice.clone();
    self.appearance_pending.choice = Some(choice);
    // Edits to the old theme don't belong to the new one.
    self.appearance_pending.theme = None;
    if let Some(panel) = &mut self.appearance {
      panel.editing = None;
    }
    self.reload_theme(window, cx);
    self.schedule_appearance_write(Duration::ZERO, cx);
  }

  /// Opens the color editor under a row, or closes it when it is the one open.
  pub(super) fn toggle_color(&mut self, role: Role, window: &mut Window, cx: &mut Context<Self>) {
    let Some(panel) = self.appearance.as_mut() else {
      return;
    };
    if panel.editing.as_ref().is_some_and(|edit| edit.role == role) {
      panel.editing = None;
      window.focus(&panel.handles.colors[role.index()]);
      cx.notify();
      return;
    }
    let Some(theme) = &panel.theme else {
      return;
    };
    let text = theme::hex(role.color(theme));
    let colors = Colors::active(cx);
    let field_colors = TextFieldColors {
      text: colors.text,
      selection: colors.selection,
      cursor: colors.text,
    };
    let family = window.text_style().font_family;
    let field = cx.new(|cx| TextField::new(&text, family, field_colors, window, cx));
    let events = cx.subscribe_in(
      &field,
      window,
      move |workspace, field, event, window, cx| {
        workspace.on_hex_event(role, field, event, window, cx);
      },
    );
    panel.editing = Some(ColorEdit {
      role,
      field,
      _events: events,
    });
    cx.notify();
  }

  fn on_hex_event(
    &mut self,
    role: Role,
    field: &Entity<TextField>,
    event: &FieldEvent,
    window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    match event {
      FieldEvent::Submit(text) => {
        match parse_hex_input(text) {
          Some(color) => self.set_role_color(role, color, cx),
          // Not a color: the field goes back to the one in use.
          None => self.show_hex(role, cx),
        }
      }
      FieldEvent::Cancel => {
        // Escape first undoes what was typed, then closes the editor.
        let unchanged = self.appearance.as_ref().is_some_and(|panel| {
          panel
            .theme
            .as_ref()
            .is_some_and(|theme| theme::hex(role.color(theme)) == field.read(cx).text())
        });
        if unchanged {
          self.toggle_color(role, window, cx);
        } else {
          self.show_hex(role, cx);
        }
      }
    }
  }

  /// Puts the color in use into the open editor's field.
  fn show_hex(&mut self, role: Role, cx: &mut Context<Self>) {
    let Some(panel) = &self.appearance else {
      return;
    };
    let (Some(edit), Some(theme)) = (&panel.editing, &panel.theme) else {
      return;
    };
    if edit.role != role {
      return;
    }
    let text = theme::hex(role.color(theme));
    edit.field.update(cx, |field, cx| field.set_text(&text, cx));
  }

  /// Applies a color to the theme being edited right away and writes it a moment later.
  pub(super) fn set_role_color(&mut self, role: Role, color: Rgba, cx: &mut Context<Self>) {
    let Some(mut theme) = self
      .appearance
      .as_ref()
      .and_then(|panel| panel.theme.clone())
    else {
      return;
    };
    role.set(&mut theme, color);
    self.apply_theme(&theme, cx);
    self.show_hex(role, cx);
    self.appearance_pending.choice = None;
    self.appearance_pending.theme = Some(theme);
    self.schedule_appearance_write(DEBOUNCE, cx);
  }

  /// Changes the configured wallpaper in memory and saves it after `delay`. Does nothing without
  /// one.
  fn edit_wallpaper(
    &mut self,
    delay: Duration,
    change: impl FnOnce(&mut Wallpaper),
    cx: &mut Context<Self>,
  ) {
    let Some(wallpaper) = self.config.wallpaper.as_mut() else {
      return;
    };
    change(wallpaper);
    self.wallpaper_changed(delay, cx);
  }

  fn wallpaper_changed(&mut self, delay: Duration, cx: &mut Context<Self>) {
    self.load_wallpaper(cx);
    self.appearance_pending.wallpaper = Some(self.config.wallpaper.clone());
    self.schedule_appearance_write(delay, cx);
    cx.notify();
  }

  pub(super) fn set_dim(&mut self, dim: f32, cx: &mut Context<Self>) {
    self.edit_wallpaper(DEBOUNCE, |wallpaper| wallpaper.dim = dim, cx);
  }

  pub(super) fn set_blur(&mut self, blur: bool, cx: &mut Context<Self>) {
    self.edit_wallpaper(DEBOUNCE, |wallpaper| wallpaper.blur = blur, cx);
  }

  pub(super) fn set_behind_sidebar(&mut self, behind_sidebar: bool, cx: &mut Context<Self>) {
    self.edit_wallpaper(
      DEBOUNCE,
      |wallpaper| wallpaper.behind_sidebar = behind_sidebar,
      cx,
    );
  }

  pub(super) fn remove_wallpaper(&mut self, cx: &mut Context<Self>) {
    self.config.wallpaper = None;
    self.wallpaper_changed(Duration::ZERO, cx);
  }

  /// Asks for an image, copies it next to `config.toml` (so the wallpaper survives the original
  /// moving) and makes it the wallpaper, keeping the dim, blur and sidebar settings in use.
  pub(super) fn choose_wallpaper(&mut self, cx: &mut Context<Self>) {
    let picked = cx.prompt_for_paths(PathPromptOptions {
      files: true,
      directories: false,
      multiple: false,
      prompt: Some("Choose image".into()),
    });
    self._appearance_choose = Some(cx.spawn(async move |this, cx| {
      let Ok(Ok(Some(paths))) = picked.await else {
        return;
      };
      let Some(source) = paths.into_iter().next() else {
        return;
      };
      let seconds = std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
      let copy = config::wallpapers_dir().join(copied_wallpaper_name(&source, seconds));
      let copied = cx
        .background_executor()
        .spawn(async move {
          wallpaper::check(&source).map_err(|error| error.to_string())?;
          copy_image(&source, &copy).map(|()| copy)
        })
        .await;
      let _ = this.update(cx, |workspace, cx| match copied {
        Ok(image) => workspace.use_wallpaper(image, cx),
        Err(message) => {
          workspace.appearance_notice = Some(message.into());
          cx.notify();
        }
      });
    }));
  }

  fn use_wallpaper(&mut self, image: PathBuf, cx: &mut Context<Self>) {
    let kept = self.config.wallpaper.take();
    self.config.wallpaper = Some(Wallpaper {
      image,
      dim: kept.as_ref().map_or(0.0, |wallpaper| wallpaper.dim),
      blur: kept.as_ref().is_some_and(|wallpaper| wallpaper.blur),
      behind_sidebar: kept
        .as_ref()
        .is_none_or(|wallpaper| wallpaper.behind_sidebar),
    });
    self.wallpaper_changed(Duration::ZERO, cx);
  }

  /// Writes what is pending after `delay`; a newer change moves the write back, so a drag writes
  /// once, when it stops.
  fn schedule_appearance_write(&mut self, delay: Duration, cx: &mut Context<Self>) {
    self._appearance_debounce = Some(cx.spawn(async move |this, cx| {
      if !delay.is_zero() {
        cx.background_executor().timer(delay).await;
      }
      let _ = this.update(cx, |workspace, cx| workspace.write_appearance(cx));
    }));
  }

  /// Starts writing what is pending, unless a write is under way: that one writes the rest when
  /// it ends, so two writes never overlap and no change is lost.
  fn write_appearance(&mut self, cx: &mut Context<Self>) {
    if self._appearance_write.is_some() || self.appearance_pending.is_empty() {
      return;
    }
    let pending = std::mem::take(&mut self.appearance_pending);
    let failed = pending.clone();
    let active = self.config.theme.clone();
    self._appearance_write = Some(cx.spawn(async move |this, cx| {
      let written = cx
        .background_executor()
        .spawn(async move {
          write(
            &pending,
            &active,
            &config::config_path(),
            &config::themes_dir(),
          )
        })
        .await;
      let _ = this.update(cx, |workspace, cx| {
        workspace._appearance_write = None;
        match written {
          Ok(chosen) => {
            workspace.appearance_notice = None;
            // The theme file just written is now the one `config.toml` names, unless the person
            // has picked another style since.
            if let Some(choice) = chosen
              && workspace.appearance_pending.choice.is_none()
            {
              workspace.config.theme = choice;
            }
          }
          // The next edit writes it again; retrying here would loop on a file that keeps failing.
          Err(message) => {
            workspace.appearance_pending.restore(failed);
            workspace.appearance_notice = Some(message.into());
            cx.notify();
            return;
          }
        }
        workspace.write_appearance(cx);
        cx.notify();
      });
    }));
  }
}

/// A theme name as a label: `tokyo_night` is "Tokyo night".
pub(super) fn style_label(name: &str) -> String {
  let spaced = name.replace('_', " ");
  let mut letters = spaced.chars();
  match letters.next() {
    Some(first) => first.to_uppercase().chain(letters).collect(),
    None => spaced,
  }
}

/// What the dim slider's value does to the image, in words.
pub(super) fn dim_label(dim: f32) -> String {
  let percent = (dim.abs() * 100.0).round();
  if percent == 0.0 {
    "None".to_string()
  } else if dim > 0.0 {
    format!("{percent}% darker")
  } else {
    format!("{percent}% lighter")
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn each_role_edits_only_its_own_color() {
    let base = theme::default_theme(theme::Appearance::Dark).theme;
    let color = Rgba {
      r: 9,
      g: 8,
      b: 7,
      a: 255,
    };
    for role in Role::ALL {
      let mut edited = base.clone();
      role.set(&mut edited, color);
      assert_eq!(role.color(&edited), color, "{}", role.label());
      for other in Role::ALL.into_iter().filter(|other| *other != role) {
        assert_eq!(other.color(&edited), other.color(&base), "{}", role.label());
      }
    }
    assert!(
      Role::ALL
        .iter()
        .enumerate()
        .all(|(i, role)| role.index() == i)
    );
  }

  #[test]
  fn labels_read_as_words() {
    assert_eq!(style_label("default_light"), "Default light");
    assert_eq!(style_label("midnight"), "Midnight");
    assert_eq!(dim_label(0.0), "None");
    assert_eq!(dim_label(0.35), "35% darker");
    assert_eq!(dim_label(-0.2), "20% lighter");
  }
}
