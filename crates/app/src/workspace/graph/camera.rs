//! How the graph is looked at: how big it is drawn and how far it was dragged. Points are measured
//! from the middle of the area on screen, and from the middle of the graph at full size.

use gpui::{Bounds, Pixels, Point, Size, point, px};

/// The manual zoom limits; fitting can go smaller.
const ZOOM_RANGE: (f32, f32) = (0.25, 2.0);
/// How much a press on a zoom button, or its key, changes the size.
pub(super) const ZOOM_STEP: f32 = 1.2;
/// The room kept around a graph fitted to its area.
const FIT_MARGIN: f32 = 24.0;

/// Where the graph is seen from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Camera {
  /// 1 is full size.
  pub(super) zoom: f32,
  /// Where the graph's middle is on screen, from the area's middle.
  pub(super) pan: Point<Pixels>,
}

impl Default for Camera {
  fn default() -> Self {
    Self {
      zoom: 1.0,
      pan: Point::default(),
    }
  }
}

impl Camera {
  /// Shows all of `content` in an area of `area`, centered and never above full size.
  pub(super) fn fitted(content: Bounds<Pixels>, area: Size<Pixels>) -> Self {
    let ratio = |room: Pixels, needed: Pixels| {
      let room = room.max(px(1.0));
      let margin = px(FIT_MARGIN).min(room / 4.0);
      (room - 2.0 * margin) / needed.max(px(1.0))
    };
    let zoom = ratio(area.width, content.size.width)
      .min(ratio(area.height, content.size.height))
      .min(1.0);
    let middle = content.center();
    Self {
      zoom,
      pan: point(-middle.x * zoom, -middle.y * zoom),
    }
  }

  /// Makes the graph `factor` times as big, keeping what is at `anchor` on screen in its place.
  pub(super) fn zoomed(self, factor: f32, anchor: Point<Pixels>) -> Self {
    // A fitted zoom below the manual limit can increase, but zooming out must not snap it up.
    let zoom = (self.zoom * factor).clamp(ZOOM_RANGE.0.min(self.zoom), ZOOM_RANGE.1);
    if zoom == self.zoom {
      return self;
    }
    let change = zoom / self.zoom;
    let kept = |anchor: Pixels, pan: Pixels| anchor - (anchor - pan) * change;
    Self {
      zoom,
      pan: point(kept(anchor.x, self.pan.x), kept(anchor.y, self.pan.y)),
    }
  }

  /// Drags the graph just enough to bring `card` into an area of `area`.
  pub(super) fn revealing(self, card: Bounds<Pixels>, area: Size<Pixels>) -> Self {
    let shift = |start: Pixels, length: Pixels, pan: Pixels, room: Pixels| {
      let edge = room / 2.0 - px(FIT_MARGIN);
      let start = start * self.zoom + pan;
      let end = start + length * self.zoom;
      if start < -edge {
        -edge - start
      } else if end > edge {
        edge - end
      } else {
        px(0.0)
      }
    };
    let (at, size) = (card.origin, card.size);
    Self {
      zoom: self.zoom,
      pan: point(
        self.pan.x + shift(at.x, size.width, self.pan.x, area.width),
        self.pan.y + shift(at.y, size.height, self.pan.y, area.height),
      ),
    }
  }
}

#[cfg(test)]
mod tests {
  use gpui::size;

  use super::*;

  fn bounds(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
  }

  /// Where a point of the graph is on screen.
  fn on_screen(camera: Camera, x: f32, y: f32) -> (f32, f32) {
    (
      x * camera.zoom + f32::from(camera.pan.x),
      y * camera.zoom + f32::from(camera.pan.y),
    )
  }

  #[test]
  fn a_small_graph_fits_at_full_size_in_the_middle() {
    let camera = Camera::fitted(
      bounds(-50.0, -20.0, 100.0, 40.0),
      size(px(800.0), px(600.0)),
    );
    assert_eq!(camera, Camera::default());
  }

  #[test]
  fn a_wide_graph_shrinks_until_both_ends_show() {
    let content = bounds(-200.0, 0.0, 1504.0, 100.0);
    let camera = Camera::fitted(content, size(px(800.0), px(600.0)));
    assert_eq!(camera.zoom, 0.5);
    assert_eq!(on_screen(camera, -200.0, 50.0), (-376.0, 0.0));
    assert_eq!(on_screen(camera, 1304.0, 50.0), (376.0, 0.0));
  }

  #[test]
  fn fit_can_go_below_the_manual_zoom_limit() {
    let content = bounds(0.0, 0.0, 3224.0, 56.0);
    let camera = Camera::fitted(content, size(px(800.0), px(600.0)));
    assert_eq!(camera.zoom, 752.0 / 3224.0);
    assert!(camera.zoom < ZOOM_RANGE.0);
  }

  #[test]
  fn zooming_out_below_the_manual_limit_does_not_zoom_in() {
    let camera = Camera::fitted(bounds(0.0, 0.0, 7520.0, 56.0), size(px(800.0), px(600.0)));
    let anchor = point(px(50.0), px(20.0));
    assert_eq!(camera.zoomed(1.0 / ZOOM_STEP, anchor), camera);
    assert_eq!(
      camera.zoomed(ZOOM_STEP, anchor).zoom,
      camera.zoom * ZOOM_STEP
    );
  }

  #[test]
  fn zooming_keeps_what_is_under_the_pointer() {
    let camera = Camera {
      zoom: 1.0,
      pan: point(px(30.0), px(-10.0)),
    };
    let anchor = point(px(130.0), px(90.0));
    let closer = camera.zoomed(2.0, anchor);
    assert_eq!(closer.zoom, 2.0);
    // The graph's point (100, 100) was under the pointer, and still is.
    assert_eq!(on_screen(closer, 100.0, 100.0), (130.0, 90.0));
  }

  #[test]
  fn zoom_stops_at_its_limits_without_moving() {
    let far = Camera::default().zoomed(100.0, point(px(50.0), px(0.0)));
    assert_eq!(far.zoom, ZOOM_RANGE.1);
    assert_eq!(far.zoomed(2.0, point(px(-80.0), px(9.0))), far);
  }

  #[test]
  fn a_card_out_of_sight_is_brought_to_the_edge_and_one_in_sight_stays() {
    let area = size(px(400.0), px(400.0));
    let camera = Camera::default();
    assert_eq!(camera.revealing(bounds(0.0, 0.0, 50.0, 50.0), area), camera);
    let moved = camera.revealing(bounds(300.0, 0.0, 50.0, 50.0), area);
    assert_eq!(moved.pan, point(px(-174.0), px(0.0)));
  }
}
