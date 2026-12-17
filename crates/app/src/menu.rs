//! Quit and Appearance as GPUI actions, so their keys work in every window, and the macOS app
//! menu that shows them.

use config::{Action, Keymap};
use gpui::{App, KeyBinding, Menu, MenuItem, actions};

use crate::workspace::toggle_appearance_in_active_window;
use crate::{about, input};

actions!(visr, [About, OpenAppearance, Quit]);

/// Registers the actions once and binds their keys. The setup screen is not under the workspace,
/// so on every platform this is what makes the Quit key work there.
pub(crate) fn install(keys: &Keymap, cx: &mut App) {
  cx.on_action(|_: &Quit, cx| cx.quit());
  if cfg!(target_os = "macos") {
    cx.on_action(|_: &About, cx| about::open(cx));
    // Deferred: while the action is dispatched the window is borrowed, so it can't be updated yet.
    cx.on_action(|_: &OpenAppearance, cx| cx.defer(toggle_appearance_in_active_window));
  }
  bind(keys, cx);
}

/// Binds the actions' keys and sets the macOS menu that shows them, replacing what was bound
/// before, so a config reload that changes the Appearance key leaves no old key behind. Quit's key
/// is always the platform default.
pub(crate) fn bind(keys: &Keymap, cx: &mut App) {
  cx.clear_key_bindings();
  let press = keys
    .binding(Action::Quit)
    .expect("quit always has its platform key");
  cx.bind_keys([KeyBinding::new(&input::gpui_keystroke(press), Quit, None)]);
  // The menu is set after the bindings because it reads the shortcuts from them.
  if cfg!(target_os = "macos") {
    if let Some(press) = keys.binding(Action::OpenAppearance) {
      cx.bind_keys([KeyBinding::new(
        &input::gpui_keystroke(press),
        OpenAppearance,
        None,
      )]);
    }
    cx.set_menus(vec![Menu {
      name: "Visr".into(),
      items: vec![
        MenuItem::action("About Visr", About),
        MenuItem::separator(),
        MenuItem::action("Appearance", OpenAppearance),
        MenuItem::separator(),
        MenuItem::action("Quit Visr", Quit),
      ],
    }]);
  }
}
