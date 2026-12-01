//! Overview transition sampling, independent of Win32 and workspace ownership.

use std::time::Duration;

use crate::animation::curve::cubic_bezier;

// Caelestia's expressiveFastSpatial token (Config/tokens.hpp).
const FAST_SPATIAL: [f64; 4] = [0.42, 1.67, 0.21, 0.9];

#[derive(Clone, Copy)]
pub(crate) struct OverviewMotion {
    pub(crate) duration: Duration,
    curve: [f64; 4],
}

impl OverviewMotion {
    pub(crate) const DEFAULT: Self = Self {
        duration: Duration::from_millis(350),
        curve: FAST_SPATIAL,
    };

    pub(crate) fn new(enabled: bool, duration_ms: u64, curve: Option<[f64; 4]>) -> Self {
        let curve = curve.filter(|[x1, y1, x2, y2]| {
            (0.0..=1.0).contains(x1)
                && (0.0..=1.0).contains(x2)
                && y1.is_finite()
                && y2.is_finite()
        });
        Self {
            duration: Duration::from_millis(if enabled { duration_ms.clamp(10, 1000) } else { 0 }),
            curve: curve.unwrap_or(FAST_SPATIAL),
        }
    }

    pub(crate) fn progress(self, time: f64) -> f64 {
        cubic_bezier(self.curve, time.clamp(0.0, 1.0))
    }
}

/// The base interpolation never leaves its endpoints. Only presentation scale
/// overshoots, avoiding a negative camera scale at tight zoom or small cards.
pub(crate) fn bounded_pose(progress: f64) -> (f64, f64) {
    let spatial = progress.clamp(0.0, 1.0);
    let extra = (progress - spatial).clamp(-0.15, 0.15);
    (spatial, 1.0 - extra * 0.4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_spatial_solves_elapsed_time_and_overshoots() {
        let peak = (0..=1000)
            .map(|i| OverviewMotion::DEFAULT.progress(i as f64 / 1000.0))
            .fold(0.0, f64::max);
        assert!(peak > 1.09 && peak < 1.095, "raw spatial peak: {peak}");
        // The parametric cubic at u=.5 gives x=.36125 and y=1.08875.
        assert!((OverviewMotion::DEFAULT.progress(0.36125) - 1.08875).abs() < 0.0001);
        assert_eq!(OverviewMotion::DEFAULT.progress(0.0), 0.0);
        assert_eq!(OverviewMotion::DEFAULT.progress(1.0), 1.0);
    }

    #[test]
    fn spatial_bounce_keeps_fixed_endpoints_and_positive_scale() {
        assert_eq!(bounded_pose(0.0), (0.0, 1.0));
        assert_eq!(bounded_pose(1.0), (1.0, 1.0));
        let peak = OverviewMotion::DEFAULT.progress(0.36125);
        let (open, open_scale) = bounded_pose(peak);
        let (close, close_scale) = bounded_pose(1.0 - peak);
        assert_eq!((open, close), (1.0, 0.0));
        assert!(open_scale < 0.97 && close_scale > 1.03);
        for p in [-1e30, 0.25, 0.75, 1e30] {
            let (e, scale) = bounded_pose(p);
            for zoom in [0.35, 1.0, 8.0] {
                assert!((1.0 + (zoom - 1.0) * e) * scale > 0.0);
            }
            assert!((0.94..=1.06).contains(&scale));
        }
    }

    #[test]
    fn bad_curve_falls_back_and_duration_is_bounded() {
        let unbounded = OverviewMotion::new(true, u64::MAX, Some([2.0, 0.0, 0.0, f64::NAN]));
        assert_eq!(unbounded.duration, Duration::from_millis(1000));
        assert_eq!(unbounded.progress(0.5), OverviewMotion::DEFAULT.progress(0.5));
        assert_eq!(OverviewMotion::new(true, 0, None).duration, Duration::from_millis(10));
        assert_eq!(OverviewMotion::new(false, 350, None).duration, Duration::ZERO);
    }
}
