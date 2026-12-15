//! A small tooltip for hover hints. It is a view rather than a `RenderOnce` because GPUI's
//! tooltip API takes an `AnyView`.

use gpui::{AnyView, App, Context, IntoElement, Render, SharedString, Window, div, prelude::*, px};

use crate::colors::Colors;
use crate::tokens::MENU_MAX_WIDTH;

/// The tooltip's text size, smaller than the rows it explains.
const TOOLTIP_TEXT_SIZE: f32 = 12.0;

/// The view a hovered element shows: its text and, after it, the configured shortcut.
struct Tooltip {
  text: SharedString,
  shortcut: Option<String>,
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
      .rounded_md()
      .border_1()
      .border_color(colors.border)
      .bg(colors.surface_raised)
      .shadow_lg()
      .text_size(px(TOOLTIP_TEXT_SIZE))
      .text_color(colors.text)
      .child(self.text.clone())
      .children(self.shortcut.clone().map(|shortcut| {
        div()
          .flex_none()
          .text_color(colors.text_muted)
          .child(shortcut)
      }))
  }
}

/// A builder for `Stateful<Div>::tooltip` that shows `text` and, when there is one, the action's
/// shortcut after it.
pub fn tooltip(
  text: impl Into<SharedString>,
  shortcut: Option<String>,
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
