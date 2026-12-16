//! Drawing the appearance panel: an overlay on the window's right with the styles, the colors and
//! the wallpaper, over everything else.

use gpui::{Div, ElementId, Stateful};
use ui::checkbox::Checkbox;
use ui::color_picker::ColorPicker;
use ui::slider::Slider;
use ui::tokens::MIN_HIT_HEIGHT;

use super::appearance::{DIM_RANGE, DIM_STEP, Role, dim_label, style_label};
use super::*;

/// How wide the panel is.
const APPEARANCE_WIDTH: f32 = 340.0;
/// The size of a color's swatch and of the dot that marks the chosen style.
const MARK_SIZE: f32 = 12.0;

/// A row that can be clicked and reached with the keyboard: a ring shows where the keyboard is.
fn option_row(
  id: impl Into<ElementId>,
  handle: &FocusHandle,
  selected: bool,
  colors: Colors,
  window: &Window,
) -> Stateful<Div> {
  focus_row(id, handle, selected, colors, window).hover(|row| row.bg(colors.surface_hover))
}

/// The row's shape and focus ring without a hover style, which GPUI allows only once per element.
fn focus_row(
  id: impl Into<ElementId>,
  handle: &FocusHandle,
  selected: bool,
  colors: Colors,
  window: &Window,
) -> Stateful<Div> {
  let ring = if handle.is_focused(window) {
    colors.border_focused
  } else {
    gpui::transparent_black()
  };
  div()
    .id(id)
    .track_focus(handle)
    .flex()
    .items_center()
    .gap_2()
    .min_h(px(MIN_HIT_HEIGHT))
    .px_2()
    .rounded_md()
    .border_1()
    .border_color(ring)
    .cursor_pointer()
    .text_size(px(ROW_TEXT_SIZE))
    .when(selected, |row| row.bg(colors.surface_active))
}

/// A button with a text label, in the same keyboard-reachable form as a row.
fn text_button(
  id: &'static str,
  label: &'static str,
  handle: &FocusHandle,
  colors: Colors,
  window: &Window,
) -> Stateful<Div> {
  focus_row(id, handle, false, colors, window)
    .justify_center()
    .px_3()
    .bg(colors.surface_hover)
    .hover(|button| button.bg(colors.surface_hover_strong))
    .child(label)
}

fn section_title(title: &'static str, colors: Colors) -> Div {
  div()
    .px_2()
    .pt_3()
    .pb_1()
    .text_size(px(12.0))
    .text_color(colors.text_muted)
    .child(title)
}

fn note(text: &'static str, colors: Colors) -> Div {
  div()
    .px_2()
    .py_1()
    .text_size(px(12.0))
    .text_color(colors.text_muted)
    .child(text)
}

/// One direct child of the scrolling body, and whether the keyboard is in it. GPUI scrolls a
/// focused element into view only as a child of the scroll container, so the sections hand over
/// their rows flat instead of nested in a div each.
struct Row {
  element: AnyElement,
  focused: bool,
}

impl Row {
  fn new(element: impl IntoElement, focused: bool) -> Self {
    Self {
      element: element.into_any_element(),
      focused,
    }
  }

  fn plain(element: impl IntoElement) -> Self {
    Self::new(element, false)
  }
}

impl Workspace {
  /// The panel while it is open or sliding. It slides in from the right edge and fades with it.
  pub(super) fn render_appearance(
    &self,
    now: Instant,
    window: &Window,
    cx: &mut Context<Self>,
  ) -> Option<impl IntoElement> {
    let panel = self.appearance.as_ref()?;
    let colors = Colors::active(cx);
    let shown = panel.shown.value(now);
    let away = (1.0 - shown) * (APPEARANCE_WIDTH + WINDOW_GAP);
    let close = chrome_button("appearance-close", colors)
      .track_focus(&panel.handles.close)
      .when(panel.handles.close.is_focused(window), |button| {
        button.bg(colors.surface_active)
      })
      .child(close_icon(colors.text_muted))
      .on_click(cx.listener(|workspace, _, window, cx| workspace.close_appearance(window, cx)));
    let header = div()
      .flex()
      .items_center()
      .justify_between()
      .flex_none()
      .px_3()
      .h(px(PANE_HEADER_HEIGHT + 8.0))
      .child(div().text_size(px(14.0)).child("Appearance"))
      .child(close);
    let mut rows = self.render_styles(panel, colors, window, cx);
    rows.extend(self.render_colors(panel, colors, window, cx));
    rows.extend(self.render_wallpaper(panel, colors, window, cx));
    // Tab moves the keyboard to a row that may be past the fold. This runs when it lands on a new
    // row, not every frame, so the wheel still scrolls freely while a row keeps the keyboard.
    match rows.iter().position(|row| row.focused) {
      Some(index) if panel.scrolled_to.replace(Some(index)) != Some(index) => {
        panel.scroll.scroll_to_item(index);
      }
      Some(_) => {}
      None => panel.scrolled_to.set(None),
    }
    let body = div()
      .id("appearance-scroll")
      .flex_1()
      .min_h_0()
      .overflow_y_scroll()
      .track_scroll(&panel.scroll)
      .px_2()
      .pb_3()
      .children(rows.into_iter().map(|row| row.element));
    Some(
      div()
        .id("appearance-panel")
        .track_focus(&panel.focus)
        .occlude()
        .absolute()
        .top(px(WINDOW_GAP))
        .bottom(px(WINDOW_GAP))
        .right(px(WINDOW_GAP - away))
        .w(px(APPEARANCE_WIDTH))
        .opacity(shown)
        .flex()
        .flex_col()
        .overflow_hidden()
        .rounded(px(PANE_RADIUS))
        .border_1()
        .border_color(colors.border)
        .bg(colors.surface_raised)
        .shadow_lg()
        .text_color(colors.text)
        .on_key_down(cx.listener(|workspace, event: &KeyDownEvent, window, cx| {
          let key = event.keystroke.key.as_str();
          match key {
            "escape" => workspace.close_appearance(window, cx),
            "tab" if event.keystroke.modifiers.shift => window.focus_prev(),
            "tab" => window.focus_next(),
            _ => return,
          }
          cx.stop_propagation();
        }))
        .child(header)
        .child(body),
    )
  }

  fn render_styles(
    &self,
    panel: &AppearancePanel,
    colors: Colors,
    window: &Window,
    cx: &mut Context<Self>,
  ) -> Vec<Row> {
    let title = Row::plain(section_title("Style", colors));
    let Some(styles) = &panel.styles else {
      return vec![title, Row::plain(note("Loading styles…", colors))];
    };
    let choices = std::iter::once(("Match system".to_string(), ThemeChoice::System)).chain(
      styles
        .names
        .iter()
        .map(|name| (style_label(name), ThemeChoice::Named(name.clone()))),
    );
    let choices =
      choices
        .zip(&styles.handles)
        .enumerate()
        .map(|(index, ((label, choice), handle))| {
          let selected = self.config.theme == choice;
          let row = option_row(
            ("appearance-style", index),
            handle,
            selected,
            colors,
            window,
          )
          .child(
            div()
              .size(px(MARK_SIZE / 2.0))
              .flex_none()
              .rounded_full()
              .when(selected, |dot| dot.bg(colors.button_primary)),
          )
          .child(label)
          .on_click(cx.listener(move |workspace, _, window, cx| {
            workspace.pick_style(choice.clone(), window, cx);
          }));
          Row::new(row, handle.is_focused(window))
        });
    std::iter::once(title).chain(choices).collect()
  }

  fn render_colors(
    &self,
    panel: &AppearancePanel,
    colors: Colors,
    window: &Window,
    cx: &mut Context<Self>,
  ) -> Vec<Row> {
    let Some(theme) = &panel.theme else {
      return Vec::new();
    };
    let this = cx.entity();
    let rows = Role::ALL.into_iter().map(|role| {
      let color = role.color(theme);
      let editing = panel.editing.as_ref().filter(|edit| edit.role == role);
      let row = option_row(
        ("appearance-color", role.index()),
        &panel.handles.colors[role.index()],
        editing.is_some(),
        colors,
        window,
      )
      .child(
        div()
          .size(px(MARK_SIZE))
          .flex_none()
          .rounded_sm()
          .border_1()
          .border_color(colors.border)
          .bg(ui::colors::hsla(color)),
      )
      .child(div().flex_1().child(role.label()))
      .child(
        div()
          .text_size(px(12.0))
          .text_color(colors.text_muted)
          .child(theme::hex(color)),
      )
      .on_click(cx.listener(move |workspace, _, window, cx| {
        workspace.toggle_color(role, window, cx);
      }));
      let this = this.clone();
      let focused = panel.handles.colors[role.index()].is_focused(window)
        || editing.is_some_and(|edit| edit.field.read(cx).is_focused(window));
      let element = div().child(row).children(editing.map(|edit| {
        div().px_2().py_2().child(ColorPicker::new(
          ("appearance-picker", role.index()),
          color,
          edit.field.clone(),
          move |color, _, cx| {
            this.update(cx, |workspace, cx| {
              workspace.set_role_color(role, color, cx)
            })
          },
        ))
      }));
      Row::new(element, focused)
    });
    std::iter::once(Row::plain(section_title("Colors", colors)))
      .chain(rows)
      .collect()
  }

  fn render_wallpaper(
    &self,
    panel: &AppearancePanel,
    colors: Colors,
    window: &Window,
    cx: &mut Context<Self>,
  ) -> Vec<Row> {
    let handles = &panel.handles;
    let wallpaper = self.config.wallpaper.as_ref();
    let this = cx.entity();
    let choose = text_button(
      "appearance-choose",
      "Choose image",
      &handles.choose,
      colors,
      window,
    )
    .on_click(cx.listener(|workspace, _, _, cx| workspace.choose_wallpaper(cx)));
    let remove = wallpaper.map(|_| {
      text_button(
        "appearance-remove",
        "Remove",
        &handles.remove,
        colors,
        window,
      )
      .on_click(cx.listener(|workspace, _, _, cx| workspace.remove_wallpaper(cx)))
    });
    let name = wallpaper.and_then(|wallpaper| wallpaper.image.file_name()?.to_str());
    let controls = wallpaper.map(|wallpaper| {
      let dim_this = this.clone();
      let blur_this = this.clone();
      let sidebar_this = this.clone();
      [
        Row::plain(
          div()
            .px_2()
            .pt_2()
            .flex()
            .justify_between()
            .text_size(px(ROW_TEXT_SIZE))
            .child("Dim")
            .child(
              div()
                .text_color(colors.text_muted)
                .child(dim_label(wallpaper.dim)),
            ),
        ),
        Row::new(
          div().px_2().child(
            Slider::new(
              "appearance-dim",
              wallpaper.dim,
              DIM_RANGE,
              DIM_STEP,
              move |dim, _, cx| dim_this.update(cx, |workspace, cx| workspace.set_dim(dim, cx)),
            )
            .track_focus(&handles.dim),
          ),
          handles.dim.is_focused(window),
        ),
        Row::plain(
          div()
            .px_2()
            .flex()
            .justify_between()
            .text_size(px(12.0))
            .text_color(colors.text_muted)
            .child("Lighter")
            .child("Darker"),
        ),
        Row::new(
          div().px_2().pt_2().child(
            Checkbox::new(
              "appearance-blur",
              "Blur".into(),
              wallpaper.blur,
              move |blur, _, cx| blur_this.update(cx, |workspace, cx| workspace.set_blur(blur, cx)),
            )
            .track_focus(&handles.blur),
          ),
          handles.blur.is_focused(window),
        ),
        Row::new(
          div().px_2().child(
            Checkbox::new(
              "appearance-sidebar",
              "Show behind sidebar".into(),
              wallpaper.behind_sidebar,
              move |behind, _, cx| {
                sidebar_this.update(cx, |workspace, cx| workspace.set_behind_sidebar(behind, cx))
              },
            )
            .track_focus(&handles.sidebar),
          ),
          handles.sidebar.is_focused(window),
        ),
      ]
    });
    let buttons = Row::new(
      div().px_2().flex().gap_2().child(choose).children(remove),
      handles.choose.is_focused(window) || handles.remove.is_focused(window),
    );
    let name = name.map(|name| {
      Row::plain(
        div()
          .px_2()
          .pt_2()
          .truncate()
          .text_size(px(12.0))
          .text_color(colors.text_muted)
          .child(name.to_string()),
      )
    });
    let hint = wallpaper.is_none().then(|| {
      Row::plain(note(
        "Pick an image from your computer to draw behind the window.",
        colors,
      ))
    });
    std::iter::once(Row::plain(section_title("Wallpaper", colors)))
      .chain([buttons])
      .chain(name)
      .chain(controls.into_iter().flatten())
      .chain(hint)
      .collect()
  }
}
