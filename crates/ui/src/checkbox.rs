//! The checkbox: a box and a label that toggle together.

use std::rc::Rc;

use gpui::{
  App, ElementId, FocusHandle, IntoElement, PathBuilder, RenderOnce, SharedString, Window, canvas,
  div, point, prelude::*, px,
};

use crate::colors::Colors;
use crate::tokens::{MIN_HIT_HEIGHT, ROW_TEXT_SIZE};

/// The box's side.
const BOX_SIZE: f32 = 16.0;
/// The box's corner radius.
const BOX_RADIUS: f32 = 4.0;
/// The gap between the box and its label.
const GAP: f32 = 8.0;
/// Opacity of the row while it is pressed.
const PRESSED_OPACITY: f32 = 0.7;

/// What the component calls with its new value.
type ToggleHandler = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// A labelled box that is ticked or not. Clicking anywhere on the row, or pressing Enter or Space
/// while it has focus, calls `on_toggle` with the opposite of `checked`. It holds no state: the
/// caller passes the new value back in.
///
/// Give it the caller-owned [`FocusHandle`] with [`Checkbox::track_focus`] to make it reachable
/// from the keyboard: the box shows a focus ring while focused.
#[derive(IntoElement)]
pub struct Checkbox {
  id: ElementId,
  label: SharedString,
  checked: bool,
  on_toggle: ToggleHandler,
  focus_handle: Option<FocusHandle>,
}

impl Checkbox {
  pub fn new(
    id: impl Into<ElementId>,
    label: SharedString,
    checked: bool,
    on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static,
  ) -> Self {
    Self {
      id: id.into(),
      label,
      checked,
      on_toggle: Rc::new(on_toggle),
      focus_handle: None,
    }
  }

  pub fn track_focus(mut self, focus_handle: &FocusHandle) -> Self {
    self.focus_handle = Some(focus_handle.clone());
    self
  }
}

impl RenderOnce for Checkbox {
  fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let colors = Colors::active(cx);
    let focused = self
      .focus_handle
      .as_ref()
      .is_some_and(|handle| handle.is_focused(window));
    let checked = self.checked;
    let on_toggle = self.on_toggle;
    let (fill, edge) = match (checked, focused) {
      (_, true) => (
        checked.then_some(colors.button_primary),
        colors.border_focused,
      ),
      (true, false) => (Some(colors.button_primary), colors.button_primary),
      (false, false) => (None, colors.text_muted),
    };
    let mark = checked.then(|| tick(colors.text));
    div()
      .id(self.id)
      .when_some(self.focus_handle, |row, handle| row.track_focus(&handle))
      .flex()
      .items_center()
      .gap(px(GAP))
      .min_h(px(MIN_HIT_HEIGHT))
      .cursor_pointer()
      .text_size(px(ROW_TEXT_SIZE))
      .text_color(colors.text)
      .hover(|row| row.bg(colors.surface_hover))
      .active(|row| row.opacity(PRESSED_OPACITY))
      .on_click(move |_, window, cx| on_toggle(!checked, window, cx))
      .child(
        div()
          .flex()
          .flex_none()
          .items_center()
          .justify_center()
          .size(px(BOX_SIZE))
          .rounded(px(BOX_RADIUS))
          .border(px(1.0))
          .border_color(edge)
          .when_some(fill, |square, fill| square.bg(fill))
          .children(mark),
      )
      .child(self.label)
  }
}

/// A check mark drawn as two strokes, so it centers like the other icons.
fn tick(color: gpui::Hsla) -> impl IntoElement {
  let size = 10.0;
  canvas(
    |_, _, _| {},
    move |bounds, _, window, _| {
      let origin = bounds.origin;
      let at = |x: f32, y: f32| point(origin.x + px(x * size), origin.y + px(y * size));
      let mut path = PathBuilder::stroke(px(1.5));
      path.move_to(at(0.1, 0.55));
      path.line_to(at(0.4, 0.85));
      path.line_to(at(0.9, 0.15));
      if let Ok(path) = path.build() {
        window.paint_path(path, color);
      }
    },
  )
  .size(px(size))
  .flex_none()
}
