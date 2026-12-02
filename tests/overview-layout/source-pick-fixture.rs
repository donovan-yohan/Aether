#![allow(non_snake_case, dead_code)]
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex, MutexGuard},
};
#[path = "GESTURE_PATH"]
mod gesture;
use gesture::{Action, Gesture};
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
struct RECT {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
type Rect = RECT;
#[derive(Clone, Copy)]
struct POINT {
    x: i32,
    y: i32,
}
type WorkspaceRoute = usize;
#[derive(Clone, Copy)]
struct DragSource {
    hwnd: isize,
    owner: (u32, u32),
    route: WorkspaceRoute,
}
struct Ghost;
struct WindowView {
    hwnd: isize,
    move_owner: Option<(u32, u32)>,
}
struct WorkspaceView {
    route: Option<WorkspaceRoute>,
    windows: Vec<WindowView>,
}
struct MonitorView {
    size: Rect,
    work_area: Rect,
    focused_workspace: usize,
    workspaces: Vec<WorkspaceView>,
}
#[derive(Default)]
struct EditScreen {
    selected: usize,
    cards: Vec<(RECT, Option<WorkspaceRoute>)>,
}
#[derive(Default)]
struct EditSurface {
    screens: Vec<(isize, EditScreen)>,
}
#[derive(Default)]
struct Lock<T>(Mutex<T>);
impl<T> Lock<T> {
    fn lock(&self) -> MutexGuard<'_, T> {
        self.0.lock().unwrap()
    }
}
static EDIT_SURFACE: LazyLock<Lock<EditSurface>> = LazyLock::new(Default::default);
static PAINT: LazyLock<Lock<HashMap<isize, (Vec<RECT>, usize, Option<usize>)>>> =
    LazyLock::new(Default::default);
static SUBMITTED: LazyLock<Lock<HashMap<isize, RECT>>> = LazyLock::new(Default::default);
const BACKDROP: usize = usize::MAX;
const BACKDROP_DIM: f64 = 90.0;
struct HWND(*mut ());
unsafe fn InvalidateRect(_: Option<HWND>, _: Option<&RECT>, _: bool) {}
fn update_with_opacity(_: isize, _: RECT, _: RECT, _: u8) {}
fn update(id: isize, destination: RECT, _: RECT) {
    SUBMITTED.lock().insert(id, destination);
}

fn scene(zoom: f64) -> Screen {
    let monitor = Rect {
        left: -200,
        top: -30,
        right: 200,
        bottom: 200,
    };
    let thumb = Thumb {
        id: 7,
        window: Some((7, (1, 2))),
        workspace: 0,
        rect: Rect {
            left: 5,
            top: 5,
            right: 9,
            bottom: 9,
        },
        ..Default::default()
    };
    Screen {
        overlay: 41,
        tiles: vec![RECT {
            left: 20,
            top: 20,
            right: 50,
            bottom: 50,
        }],
        scale: 0.55,
        thumbs: vec![thumb],
        zoom,
        pan: if zoom == 8.0 {
            (560.0, 560.0)
        } else {
            (0.0, 0.0)
        },
        zoom_into: 0,
        edited: None,
        view: MonitorView {
            size: monitor,
            work_area: monitor,
            focused_workspace: 0,
            workspaces: vec![WorkspaceView {
                route: Some(17),
                windows: vec![WindowView {
                    hwnd: 7,
                    move_owner: Some((1, 2)),
                }],
            }],
        },
    }
}
fn assert_drag_edges(zoom: f64) {
    let screen = scene(zoom);
    screen.place(1.0);
    let r = SUBMITTED.lock()[&7];
    assert!(
        r.left >= 0
            && r.right < screen.view.size.right
            && r.top >= 0
            && r.bottom < screen.view.size.bottom
    );
    let last = POINT {
        x: r.right - 1,
        y: r.bottom - 1,
    };
    let last_pick = Press::new(0, &screen, last);
    assert!(
        matches!(
            last_pick.gesture.release((last.x + 12, last.y)),
            Action::Drop(DragSource { hwnd: 7, .. })
        ),
        "eligible last pixel {},{} of {r:?} must start a drop at zoom {zoom}",
        last.x,
        last.y
    );
    for x in r.left - 1..=r.right {
        for y in r.top - 1..=r.bottom {
            let point = POINT { x, y };
            let inside = x >= r.left && x < r.right && y >= r.top && y < r.bottom;
            let press = Press::new(0, &screen, point);
            assert_eq!(
                matches!(
                    press.gesture.release((x + 12, y)),
                    Action::Drop(DragSource {
                        hwnd: 7,
                        route: 17,
                        ..
                    })
                ),
                inside,
                "press {x},{y}, submitted {r:?}, zoom {zoom}"
            );
        }
    }
}
#[test]
fn fractional_scale_at_default_zoom() {
    assert_drag_edges(1.0);
}
#[test]
fn fractional_scale_at_maximum_zoom() {
    assert_drag_edges(8.0);
}
#[test]
fn release_on_a_negative_origin_peer_uses_its_own_painted_card() {
    let source = scene(1.0);
    let mut peer = scene(1.0);
    peer.overlay = 42;
    peer.view.size.left = -500;
    peer.view.size.top = -50;
    peer.view.size.right = 300;
    peer.view.work_area = peer.view.size;
    peer.tiles.push(RECT {
        left: 100,
        top: 30,
        right: 160,
        bottom: 80,
    });
    peer.view.workspaces.push(WorkspaceView {
        route: Some(18),
        windows: vec![],
    });
    let screens = [source, peer];
    for screen in &screens {
        screen.place(1.0);
    }
    let grabbed = DragSource {
        hwnd: 7,
        owner: (1, 2),
        route: 17,
    };
    for (x, y, expected) in [(159, 79, Some((1, 18))), (160, 79, None), (23, 23, None)] {
        let (i, local) = screen_under(
            &screens,
            0,
            POINT {
                x: x - 300,
                y: y - 20,
            },
        )
        .unwrap();
        assert_eq!((i, local.x, local.y), (1, x, y));
        assert_eq!(screens[i].drop_target(local, grabbed), expected);
    }
}
#[test]
fn normal_sized_tile_edge_admits_but_adjacent_background_does_not() {
    let mut s = scene(1.0);
    s.view.size = Rect {
        left: -1920,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    s.view.work_area = s.view.size;
    s.tiles[0] = RECT {
        left: 48,
        top: 150,
        right: 910,
        bottom: 750,
    };
    s.thumbs[0].rect = Rect {
        left: 115,
        top: 40,
        right: 1101,
        bottom: 670,
    };
    s.place(1.0);
    let r = SUBMITTED.lock()[&7];
    for (x, y, inside) in [
        (r.right - 1, r.bottom - 1, true),
        (r.right, r.bottom - 1, false),
    ] {
        assert_eq!(
            matches!(
                Press::new(0, &s, POINT { x, y })
                    .gesture
                    .release((x + 12, y)),
                Action::Drop(_)
            ),
            inside
        );
    }
}
#[test]
fn an_ineligible_topmost_thumbnail_does_not_pass_through() {
    let mut s = scene(1.0);
    s.thumbs.push(Thumb {
        id: 8,
        window: Some((8, (3, 4))),
        workspace: 0,
        rect: s.thumbs[0].rect,
        ..Default::default()
    });
    s.view.workspaces[0].windows.push(WindowView {
        hwnd: 8,
        move_owner: None,
    });
    s.place(1.0);
    assert_eq!(s.hit(POINT { x: 24, y: 24 }), Some((0, Some((8, (3, 4))))));
    let mut press = Press::new(0, &s, POINT { x: 24, y: 24 });
    assert!(matches!(press.gesture.motion((36, 24)), Action::Pan(_)));
}
