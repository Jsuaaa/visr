//! The status of a session as an icon: its shape says it without the color, and it turns while
//! there is work under way.

use gpui::{Hsla, SharedString, Svg, prelude::*, px, svg};

use crate::colors::Colors;
use crate::icons::{ICON_BLOCKED, ICON_DONE, ICON_ENDED, ICON_IDLE, ICON_WORKING};
use crate::motion;

/// What a session is up to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusMark {
  Idle,
  Working,
  NeedsYou,
  Done,
  Ended,
}

impl StatusMark {
  /// The status in words, for the hint of what shows the icon.
  pub fn label(self) -> &'static str {
    match self {
      Self::Idle => "Idle",
      Self::Working => "Working",
      Self::NeedsYou => "Needs you",
      Self::Done => "Done",
      Self::Ended => "Ended",
    }
  }

  pub fn color(self, colors: Colors) -> Hsla {
    match self {
      Self::Idle => colors.status_quiet,
      Self::Working => colors.status_working,
      Self::NeedsYou => colors.status_blocked,
      Self::Done => colors.status_done,
      Self::Ended => colors.status_exited,
    }
  }

  fn icon(self) -> &'static str {
    match self {
      Self::Idle => ICON_IDLE,
      Self::Working => ICON_WORKING,
      Self::NeedsYou => ICON_BLOCKED,
      Self::Done => ICON_DONE,
      Self::Ended => ICON_ENDED,
    }
  }
}

/// The icon of a status, `size` pixels wide. What it is in is to say its [`StatusMark::label`] on
/// hover.
pub fn status_icon(mark: StatusMark, size: f32, colors: Colors) -> Svg {
  let icon = svg()
    .path(SharedString::new_static(mark.icon()))
    .size(px(size))
    .flex_none()
    .text_color(mark.color(colors));
  if mark == StatusMark::Working {
    motion::spinning(icon)
  } else {
    icon
  }
}
