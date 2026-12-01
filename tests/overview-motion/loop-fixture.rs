#![allow(dead_code, non_snake_case)]

use std::cell::{Cell, RefCell};
use std::time::Duration;

mod hypr {
    #[path = "conf.rs"]
    pub mod conf;
    pub mod lua {
        pub fn merge(_: &std::path::Path, _: &mut super::conf::HyprConf) {
            panic!("this fixture parses an inline config without Lua includes");
        }
    }
    pub fn config_path() -> std::path::PathBuf {
        panic!("this fixture does not load a live config");
    }
}
mod conf {
    pub use crate::hypr::conf::Animation;
}
use hypr::conf::HyprConf;

#[path = "curve.rs"]
mod curve;
mod animation {
    pub(crate) use crate::curve;
}
#[path = "overview_motion.rs"]
mod motion;
#[cfg(has_resolver)]
use motion::OverviewMotion;

thread_local! {
    static ELAPSED: Cell<u64> = const { Cell::new(0) };
    static SYSTEM_ENABLED: Cell<bool> = const { Cell::new(true) };
    #[cfg(has_resolver)]
    static MOTION: Cell<OverviewMotion> = const { Cell::new(OverviewMotion::DEFAULT) };
}

struct Instant;
impl Instant {
    fn now() -> Self {
        ELAPSED.set(0);
        Self
    }
    fn elapsed(&self) -> Duration {
        let ms = ELAPSED.get();
        ELAPSED.set(ms + 50);
        Duration::from_millis(ms)
    }
}

#[derive(Default)]
struct Screen(RefCell<Vec<f64>>);
impl Screen {
    fn place(&self, progress: f64) {
        self.0.borrow_mut().push(progress);
    }
}

fn pump() {}
unsafe fn DwmFlush() -> Result<(), ()> {
    Ok(())
}

fn system_animations_enabled() -> bool {
    SYSTEM_ENABLED.get()
}

#[cfg(has_resolver)]
fn overview_motion() -> OverviewMotion {
    MOTION.get()
}

fn run(text: &str, os_motion: bool, zoom_out: bool) -> Vec<f64> {
    run_with_override(text, os_motion, zoom_out, None)
}

fn run_with_override(text: &str, os_motion: bool, zoom_out: bool, motion_override: Option<bool>) -> Vec<f64> {
    let conf = HyprConf::parse_str(text, std::path::Path::new("."));
    assert!(conf.errors.is_empty(), "{:?}", conf.errors);
    SYSTEM_ENABLED.set(os_motion);
    #[cfg(has_resolver)]
    MOTION.set(resolve_overview_motion(&conf, motion_override));
    let screens = [Screen::default(), Screen::default()];
    animate(&screens, zoom_out);
    assert_eq!(*screens[0].0.borrow(), *screens[1].0.borrow());
    screens[0].0.take()
}

mod overview_loop {
    use super::*;

    #[test]
    fn parsed_linear_duration_reaches_both_render_paths() {
        let config = "animations {\n animation = overview, 1, 2, linear\n}\n";
        for (opening, want) in [(true, [0.0, 0.25, 0.5, 0.75, 1.0]), (false, [1.0, 0.75, 0.5, 0.25, 0.0])] {
            let actual = run(config, true, opening);
            assert_eq!(actual.len(), want.len(), "frames: {actual:?}");
            assert_eq!(actual[0], want[0]);
            assert_eq!(actual[4], want[4]);
            assert!(actual.iter().zip(want).all(|(x, y)| (x - y).abs() < 0.00002), "{actual:?}");
        }
    }

    #[test]
    fn disabled_or_reduced_motion_only_publishes_the_endpoint() {
        for (text, os_motion) in [
            ("animations {\n animation = overview, 0, 2, linear\n}\n", true),
            ("animations {\n enabled = false\n animation = overview, 1, 2, linear\n}\n", true),
            ("animations {\n animation = overview, 1, 2, linear\n}\n", false),
        ] {
            assert_eq!(run(text, os_motion, true), [1.0]);
            assert_eq!(run(text, os_motion, false), [0.0]);
        }
        let config = "animations {\n enabled = true\n animation = overview, 1, 2, linear\n}\n";
        assert_eq!(run_with_override(config, true, true, Some(false)), [1.0]);
    }

    #[test]
    fn named_curve_overrides_global_and_has_overshoot() {
        let config = "animations {\n animation = global, 1, 2, linear\n}\n";
        let linear = run(config, true, true);
        assert_eq!(linear.len(), 5);
        assert!(linear.iter().all(|&e| e <= 1.0));
        let config = "animations {\n animation = global, 1, 2, linear\n bezier = bounce, 0.42, 1.67, 0.21, 0.90\n animation = overview, 1, 3.5, bounce\n}\n";
        let open = run(config, true, true);
        let close = run(config, true, false);
        assert_eq!(open.len(), 8);
        assert!(open.iter().any(|&e| e > 1.08));
        assert!(close.iter().any(|&e| e < -0.08));
        assert_eq!((open[0], open[7], close[0], close[7]), (0.0, 1.0, 1.0, 0.0));
    }
}
