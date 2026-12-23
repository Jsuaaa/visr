//! A small tooltip for hover hints. It is a view rather than a `RenderOnce` because GPUI's
//! tooltip API takes an `AnyView`.

use gpui::{AnyView, App, Context, IntoElement, Render, SharedString, Window, div, prelude::*, px};

use crate::colors::Colors;
use crate::kbd::Kbd;
use crate::tokens::{MENU_MAX_WIDTH, RADIUS_MD, TEXT_XS};

/// The view a hovered element shows: its text and, after it, the configured shortcut.
struct Tooltip {
  text: SharedString,
  shortcut: Option<Vec<String>>,
}

impl Render for Tooltip {
  fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    let colors = Colors::active(cx);
    // As wide as a menu at most, so a long text wraps instead of running across the window.
    div()
      .max_w(px(MENU_MAX_WIDTH))
      .flex()
      .items_center()
      .gap_2()
      .px_2()
      .py_1()
      .rounded(px(RADIUS_MD))
      .border_1()
      .border_color(colors.border)
      .bg(colors.surface_raised)
      .shadow_lg()
      .text_size(px(TEXT_XS))
      .text_color(colors.text)
      .child(self.text.clone())
      .children(self.shortcut.clone().map(Kbd::new))
  }
}

/// A builder for `Stateful<Div>::tooltip` that shows `text` and, when there is one, the action's
/// shortcut after it.
pub fn tooltip(
  text: impl Into<SharedString>,
  shortcut: Option<Vec<String>>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
  let text = text.into();
  move |_window, cx| {
    cx.new(|_| Tooltip {
      text: text.clone(),
      shortcut: shortcut.clone(),
    })
    .into()
  }
}
