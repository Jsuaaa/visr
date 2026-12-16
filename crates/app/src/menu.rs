//! Quit and Appearance as GPUI actions, so their keys work in every window, and the macOS app
//! menu that shows them.

use config::{Action, Keymap};
use gpui::{App, KeyBinding, Menu, MenuItem, actions};

use crate::workspace::toggle_appearance_in_active_window;
use crate::{about, input};

actions!(visr, [About, OpenAppearance, Quit]);

/// Registers the Quit action once and binds its key, which is always the platform default, so a
/// config reload never rebinds it. The setup screen is not under the workspace, so on every
/// platform this is what makes the key work there.
pub(crate) fn install(keys: &Keymap, cx: &mut App) {
  cx.on_action(|_: &Quit, cx| cx.quit());
  let press = keys
    .binding(Action::Quit)
    .expect("quit always has its platform key");
  cx.bind_keys([KeyBinding::new(&input::gpui_keystroke(press), Quit, None)]);
  // The menu is set after the binding because it reads the shortcut from the bindings.
  if cfg!(target_os = "macos") {
    cx.on_action(|_: &About, cx| about::open(cx));
    // Deferred: while the action is dispatched the window is borrowed, so it can't be updated yet.
    cx.on_action(|_: &OpenAppearance, cx| cx.defer(toggle_appearance_in_active_window));
    // Bound as configured when the app starts, so the menu can show the key.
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
