use serde::{Deserialize, Serialize};

/// Default distance (in logical/screen pixels) from the HUD bottom edge to the work-area bottom.
pub const DEFAULT_HUD_BOTTOM_MARGIN: f64 = 64.0;

/// Default distance from the HUD right edge to the work-area right edge.
pub const DEFAULT_HUD_RIGHT_MARGIN: f64 = 24.0;

/// Screen rectangle in standard Windows / egui top-down coordinates (`+x` right, `+y` down).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl ScreenRect {
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(self) -> f64 {
        self.x + self.width
    }

    pub fn bottom(self) -> f64 {
        self.y + self.height
    }

    pub fn contains(self, px: f64, py: f64) -> bool {
        px >= self.x && px < self.right() && py >= self.y && py < self.bottom()
    }
}

/// Fractions of the space the HUD panel can travel inside a display's work area.
/// A wider panel stays against the same edge, and temporary size changes never
/// rewrite the user's preferred placement.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HUDPosition {
    pub display_id: Option<u32>,
    /// Horizontal travel fraction in `[0.0, 1.0]` (`0.0` = left edge, `1.0` = right edge).
    pub x_frac: f64,
    /// Vertical travel fraction in `[0.0, 1.0]` (`0.0` = top edge, `1.0` = bottom edge).
    pub y_frac: f64,
}

impl HUDPosition {
    pub fn from_frame(frame: ScreenRect, visible: ScreenRect, display_id: Option<u32>) -> Self {
        fn fraction(offset: f64, travel: f64) -> f64 {
            if travel > 0.0 {
                (offset / travel).clamp(0.0, 1.0)
            } else {
                0.5
            }
        }
        Self {
            display_id,
            x_frac: fraction(frame.x - visible.x, visible.width - frame.width),
            y_frac: fraction(frame.y - visible.y, visible.height - frame.height),
        }
    }

    /// Computes a clamped panel rectangle inside `visible`.
    /// When `position` is `None`, sits in the bottom-right corner:
    /// `DEFAULT_HUD_RIGHT_MARGIN` from the right edge and `DEFAULT_HUD_BOTTOM_MARGIN`
    /// above `visible.bottom()` (clamped into `visible`) so the HUD stays clear of
    /// the input field it was opened over.
    pub fn frame_for(
        width: f64,
        height: f64,
        visible: ScreenRect,
        position: Option<&Self>,
    ) -> ScreenRect {
        let dx = (visible.width - width).max(0.0);
        let dy = (visible.height - height).max(0.0);
        let (x, y) = match position {
            Some(p) => (p.x_frac * dx, p.y_frac * dy),
            None => (
                dx - DEFAULT_HUD_RIGHT_MARGIN,
                dy - DEFAULT_HUD_BOTTOM_MARGIN,
            ),
        };
        ScreenRect {
            x: visible.x + x.round().clamp(0.0, dx),
            y: visible.y + y.round().clamp(0.0, dy),
            width,
            height,
        }
    }
}
