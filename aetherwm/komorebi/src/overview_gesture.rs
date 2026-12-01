//! Pointer routing for the overview; independent of Win32 coordinates and DWM.

pub(super) type Point = (i32, i32);

pub(super) fn crossed_threshold(start: Point, point: Point) -> bool {
    start
        .0
        .abs_diff(point.0)
        .saturating_add(start.1.abs_diff(point.1))
        > 6
}

pub(super) fn different_target<T: Copy + Eq>(source: T, hovered: Option<T>) -> Option<T> {
    hovered.filter(|target| *target != source)
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Action<T> {
    Click,
    Pan(Point),
    Preview(T),
    Drop(T),
    None,
}

pub(super) struct Gesture<T> {
    start: Point,
    last: Point,
    source: Option<T>,
    moved: bool,
}

impl<T: Copy> Gesture<T> {
    pub(super) fn new(start: Point, source: Option<T>) -> Self {
        Self {
            start,
            last: start,
            source,
            moved: false,
        }
    }

    pub(super) fn motion(&mut self, point: Point) -> Action<T> {
        let delta = (point.0 - self.last.0, point.1 - self.last.1);
        self.moved |= crossed_threshold(self.start, point);
        self.last = point;
        if !self.moved {
            Action::None
        } else {
            self.source.map_or(Action::Pan(delta), Action::Preview)
        }
    }

    pub(super) fn release(mut self, point: Point) -> Action<T> {
        let _ = self.motion(point);
        if self.moved {
            self.source.map_or(Action::None, Action::Drop)
        } else {
            Action::Click
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picking_up_a_window_does_not_pan_and_drop_keeps_the_press_identity() {
        let mut drag = Gesture::new((20, 20), Some(42));
        assert_eq!(drag.motion((23, 23)), Action::None);
        assert_eq!(drag.motion((27, 20)), Action::Preview(42));
        assert_eq!(drag.motion((400, 90)), Action::Preview(42));
        assert_eq!(drag.release((402, 90)), Action::Drop(42));
    }

    #[test]
    fn exact_release_can_cross_threshold_before_any_motion_is_consumed() {
        assert_eq!(
            Gesture::new((0, 0), Some(15)).release((0, 7)),
            Action::Drop(15)
        );
    }

    #[test]
    fn background_pans_but_never_drops_and_short_window_movement_clicks() {
        let mut background: Gesture<u8> = Gesture::new((20, 20), None);
        assert_eq!(background.motion((28, 20)), Action::Pan((8, 0)));
        assert_eq!(background.motion((32, 19)), Action::Pan((4, -1)));
        assert_eq!(background.release((32, 19)), Action::None);
        assert_eq!(Gesture::new((0, 0), Some(1)).release((3, 3)), Action::Click);
    }

    #[test]
    fn returning_to_press_point_does_not_turn_a_drag_back_into_a_click() {
        let mut drag = Gesture::new((0, 0), Some(1));
        assert_eq!(drag.motion((8, 0)), Action::Preview(1));
        assert_eq!(drag.release((0, 0)), Action::Drop(1));
        assert_eq!(different_target(1, Some(1)), None);
        assert_eq!(different_target(1, None), None);
        assert_eq!(different_target(1, Some(2)), Some(2));
    }
}
