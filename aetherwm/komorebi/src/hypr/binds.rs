//! Hyprland keybinds, handled by the window manager itself (no whkd, no process per key press).
//!
//! One thread owns a low-level keyboard hook and a low-level mouse hook. The hooks only match binds and
//! queue work; a worker thread runs the dispatchers (the hooks must return quickly or Windows drops them).
//! Bounded move and resize workers drain previews before handing button-up to layout.
//!
//! - `bind` fires on key down, `bindr` on release, `binde` repeats while held, `bindn` lets the key through,
//!   `bindm` drags the window under the cursor (movewindow / resizewindow) while the button is held.
//! - Submaps: only binds of the active submap match (`submap = name` / `submap, reset`).
//! - A consumed combo with SUPER or ALT injects an unassigned key (0xE8) so the Start menu / menu bar does not
//!   open on release - and Aether's shell, which opens its launcher on a lone SUPER tap, sees a key press too.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU8;
use std::sync::atomic::Ordering;

use crossbeam_channel::Sender;
use parking_lot::Mutex;
use parking_lot::RwLock;
use windows::Win32::Foundation::HWND;
use windows::Win32::Foundation::LPARAM;
use windows::Win32::Foundation::LRESULT;
use windows::Win32::Foundation::POINT;
use windows::Win32::Foundation::WPARAM;
use windows::Win32::UI::Input::KeyboardAndMouse::INPUT;
use windows::Win32::UI::Input::KeyboardAndMouse::INPUT_0;
use windows::Win32::UI::Input::KeyboardAndMouse::INPUT_KEYBOARD;
use windows::Win32::UI::Input::KeyboardAndMouse::KEYBD_EVENT_FLAGS;
use windows::Win32::UI::Input::KeyboardAndMouse::KEYBDINPUT;
use windows::Win32::UI::Input::KeyboardAndMouse::KEYEVENTF_KEYUP;
use windows::Win32::UI::Input::KeyboardAndMouse::MAPVK_VSC_TO_VK;
use windows::Win32::UI::Input::KeyboardAndMouse::MapVirtualKeyW;
use windows::Win32::UI::Input::KeyboardAndMouse::SendInput;
use windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY;
use windows::Win32::UI::WindowsAndMessaging::CallNextHookEx;
use windows::Win32::UI::WindowsAndMessaging::DispatchMessageW;
use windows::Win32::UI::WindowsAndMessaging::GA_ROOT;
use windows::Win32::UI::WindowsAndMessaging::GetAncestor;
use windows::Win32::UI::WindowsAndMessaging::GetMessageW;
use windows::Win32::UI::WindowsAndMessaging::HC_ACTION;
use windows::Win32::UI::WindowsAndMessaging::InternalGetWindowText;
use windows::Win32::UI::WindowsAndMessaging::KBDLLHOOKSTRUCT;
use windows::Win32::UI::WindowsAndMessaging::LLKHF_INJECTED;
use windows::Win32::UI::WindowsAndMessaging::LLKHF_UP;
use windows::Win32::UI::WindowsAndMessaging::MSG;
use windows::Win32::UI::WindowsAndMessaging::MSLLHOOKSTRUCT;
use windows::Win32::UI::WindowsAndMessaging::SetWindowsHookExW;
use windows::Win32::UI::WindowsAndMessaging::TranslateMessage;
use windows::Win32::UI::WindowsAndMessaging::WH_KEYBOARD_LL;
use windows::Win32::UI::WindowsAndMessaging::WH_MOUSE_LL;
use windows::Win32::UI::WindowsAndMessaging::WM_LBUTTONDOWN;
use windows::Win32::UI::WindowsAndMessaging::WM_LBUTTONUP;
use windows::Win32::UI::WindowsAndMessaging::WM_MBUTTONDOWN;
use windows::Win32::UI::WindowsAndMessaging::WM_MBUTTONUP;
use windows::Win32::UI::WindowsAndMessaging::WM_MOUSEMOVE;
use windows::Win32::UI::WindowsAndMessaging::WM_MOUSEWHEEL;
use windows::Win32::UI::WindowsAndMessaging::WM_RBUTTONDOWN;
use windows::Win32::UI::WindowsAndMessaging::WM_RBUTTONUP;
use windows::Win32::UI::WindowsAndMessaging::WindowFromPoint;

use super::conf::Bind;
use super::conf::Mods;
use super::dispatch::Action;
use super::dispatch::MouseDrag;
use crate::Window;
use crate::core::Rect;
use crate::modifier_drag_route::ModifierRelease;
use crate::window_manager::WindowManager;
use crate::window_manager_event::ModifierDragKind;
use crate::window_manager_event::WindowManagerEvent;
use crate::windows_api::WindowsApi;
use crate::winevent_listener;

mod drag_motion;
use drag_motion::{DragGeometry, DragMailbox, DragMotion, Placed};

/// dwExtraInfo of the keys we inject ourselves ("HYPR"); the hook lets them pass untouched
const MARKER: usize = 0x4859_5052;
const MASK_KEY: u16 = 0xE8;

const SHIFT: u8 = 1;
const CTRL: u8 = 2;
const ALT: u8 = 4;
const SUPER: u8 = 8;

/// A bind ready for matching.
#[derive(Debug, Clone)]
struct Compiled {
    trigger: Trigger,
    mods: u8,
    bind: Bind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Trigger {
    Key(u32),
    /// 1 left, 2 right, 3 middle
    Button(u8),
    /// +1 up, -1 down
    Wheel(i8),
}

enum Job {
    Run(String, String),
}

struct Drag {
    button: u8,
    mailbox: &'static DragMailbox,
}

impl Drag {
    fn begin(
        kind: MouseDrag,
        button: u8,
        hwnd: isize,
        start: POINT,
    ) -> color_eyre::Result<Option<Self>> {
        let owner = WindowsApi::window_thread_process_id(hwnd);
        // Only the hook can claim a slot; workers can only retire claims. Fence
        // this HWND across both kinds, including gestures already released.
        if owner.1 == 0
            || MOVE_MAILBOXES.iter().chain(&RESIZE_MAILBOXES).any(|slot| slot.owns(hwnd))
        {
            return Ok(None);
        }
        let geometry = match kind {
            MouseDrag::Move => {
                let outer_origin = WindowsApi::window_outer_origin(hwnd)?;
                DragGeometry::Move { outer_origin: (outer_origin.x, outer_origin.y) }
            }
            MouseDrag::Resize => {
                let frame = WindowsApi::window_rect(hwnd)?;
                DragGeometry::Resize {
                    origin: (frame.left, frame.top),
                    size: (frame.right, frame.bottom),
                }
            }
        };
        let motion = DragMotion {
            hwnd,
            owner,
            start: (start.x, start.y),
            geometry,
        };
        let slots = match kind {
            MouseDrag::Move => &MOVE_MAILBOXES,
            MouseDrag::Resize => &RESIZE_MAILBOXES,
        };
        Ok(slots
            .iter()
            .find(|slot| slot.begin(motion))
            .map(|mailbox| Self { button, mailbox }))
    }

    fn preview(&self, point: POINT) {
        self.mailbox.preview((point.x, point.y));
    }

    fn release(self, point: POINT) {
        let release = RELEASE_WM.get().map_or_else(
            || ModifierRelease::cancelled((point.x, point.y)),
            |wm| capture_modifier_release(wm, point),
        );
        self.mailbox.release(release);
    }
}

pub(crate) fn capture_modifier_release(wm: &Mutex<WindowManager>, point: POINT) -> ModifierRelease {
    let monitor = WindowsApi::monitor_from_point(point); // No HWND or display enumeration.
    let point = (point.x, point.y);
    // Button-up is the only hook path allowed to observe the authoritative WM.
    // Don't queue a lookup for later: contention may be the very navigation we're fencing.
    wm.try_lock().map_or_else(
        || ModifierRelease::cancelled(point),
        |mut wm| wm.modifier_release_for_monitor(point, monitor),
    )
}

fn drag_owner_is_current(drag: DragMotion) -> bool {
    WindowsApi::window_thread_process_id(drag.hwnd) == drag.owner
}

fn position_modifier_drag(drag: DragMotion, point: (i32, i32)) -> Result<Placed, ()> {
    if !drag_owner_is_current(drag) {
        return Err(());
    }
    let (dx, dy) = drag.delta_at(point);
    match drag.geometry {
        DragGeometry::Move {
            outer_origin: (x, y),
        } => WindowsApi::move_modifier_preview(drag.hwnd, drag.owner, x + dx, y + dy)
            .map(|()| Placed::Move)
            .map_err(|_| ()),
        DragGeometry::Resize {
            origin: (x, y),
            size: (width, height),
        } => {
            let rect = Rect {
                left: x,
                top: y,
                right: (width + dx).max(120),
                bottom: (height + dy).max(80),
            };
            // No async Win32 post: the WM must see this placement completed before
            // it can reassert a hidden workspace's park or apply a layout resize.
            WindowsApi::resize_modifier_preview(drag.hwnd, drag.owner, &rect)
                .map(|settled| Placed::Resize((settled.right - width, settled.bottom - height)))
                .map_err(|_| ())
        }
    }
}

fn modifier_drag_end_event(
    drag: DragMotion,
    release: ModifierRelease,
    delta: (i32, i32),
) -> WindowManagerEvent {
    let owner = drag.owner;
    let kind = match drag.geometry {
        DragGeometry::Move { .. } => ModifierDragKind::Move { owner },
        DragGeometry::Resize { .. } => ModifierDragKind::Resize { owner, delta },
    };
    WindowManagerEvent::ModifierDragEnd(Window::from(drag.hwnd), release, kind)
}

/// Produce a real settled resize event without installing a hook or publishing to
/// the process-global listener. The fixture can interpose before WM consumption.
#[cfg(test)]
pub(crate) fn fixture_resize_release(
    window: Window,
    release: ModifierRelease,
    sample: Option<(i32, i32)>,
) -> color_eyre::Result<WindowManagerEvent> {
    let frame = WindowsApi::window_rect(window.hwnd)?;
    let drag = DragMotion {
        hwnd: window.hwnd,
        owner: WindowsApi::window_thread_process_id(window.hwnd),
        start: (0, 0),
        geometry: DragGeometry::Resize {
            origin: (frame.left, frame.top),
            size: (frame.right, frame.bottom),
        },
    };
    let mailbox = DragMailbox::new();
    assert!(mailbox.begin(drag));
    if let Some(point) = sample {
        mailbox.preview(point);
    }
    mailbox.release(release);
    let mut event = None;
    mailbox.process_next(position_modifier_drag, |drag, release, delta| {
        event = Some(modifier_drag_end_event(drag, release, delta));
        true
    });
    Ok(event.expect("fixture release did not publish"))
}

static TABLE: RwLock<Vec<Compiled>> = RwLock::new(Vec::new());
static SUBMAP: RwLock<Option<String>> = RwLock::new(None);
static MODS: AtomicU8 = AtomicU8::new(0);
static JOBS: OnceLock<Sender<Job>> = OnceLock::new();
static RELEASE_WM: OnceLock<Arc<Mutex<WindowManager>>> = OnceLock::new();
static DRAG: Mutex<Option<Drag>> = Mutex::new(None);
// One slot per kind can be draining while another HWND uses the spare. If both
// are occupied, pass the next press through; never start a worker on the hook.
const DRAG_SLOTS_PER_KIND: usize = 2;
static MOVE_MAILBOXES: [DragMailbox; DRAG_SLOTS_PER_KIND] =
    [const { DragMailbox::new() }; DRAG_SLOTS_PER_KIND];
static RESIZE_MAILBOXES: [DragMailbox; DRAG_SLOTS_PER_KIND] =
    [const { DragMailbox::new() }; DRAG_SLOTS_PER_KIND];
static STARTED: AtomicBool = AtomicBool::new(false);
/// keys held down (auto-repeat detection, release binds)
static HELD: Mutex<Option<HashSet<u32>>> = Mutex::new(None);
/// a non-modifier key went down since the last modifier press (for `bindr = SUPER, SUPER_L, ...`)
static OTHER_KEY: AtomicBool = AtomicBool::new(false);
/// buttons whose press we consumed: their release is consumed too
static EATEN_BUTTONS: AtomicU8 = AtomicU8::new(0);

/// Keep a published drag owned through WM apply or its transferred native
/// recovery turn. The hook never waits for this acknowledgement.
pub(crate) struct ModifierDragCompletion(pub(crate) isize, pub(crate) ModifierDragKind);

impl Drop for ModifierDragCompletion {
    fn drop(&mut self) {
        let (slots, owner) = match self.1 {
            ModifierDragKind::Move { owner } => (&MOVE_MAILBOXES, owner),
            ModifierDragKind::Resize { owner, .. } => (&RESIZE_MAILBOXES, owner),
        };
        // Stop at the exact retiring slot. The hook can reuse it immediately.
        for slot in slots {
            if slot.complete(self.0, owner) {
                break;
            }
        }
    }
}

fn mod_bits(m: &Mods) -> u8 {
    (if m.shift { SHIFT } else { 0 }) | (if m.ctrl { CTRL } else { 0 }) | (if m.alt { ALT } else { 0 }) | (if m.sup { SUPER } else { 0 })
}

fn modifier_bit(vk: u32) -> u8 {
    match vk {
        0x10 | 0xA0 | 0xA1 => SHIFT,
        0x11 | 0xA2 | 0xA3 => CTRL,
        0x12 | 0xA4 | 0xA5 => ALT,
        0x5B | 0x5C => SUPER,
        _ => 0,
    }
}

/// Hyprland key name (xkb keysym) -> Windows virtual key
pub fn vk_for(name: &str) -> Option<u32> {
    let n = name.trim();
    if n.get(..5).is_some_and(|prefix| prefix.eq_ignore_ascii_case("code:")) {
        // xkb keycode = evdev code + 8; evdev codes are PC scancodes for the main block
        let code: u32 = n[5..].trim().parse().ok()?;
        let vk = unsafe { MapVirtualKeyW(code.checked_sub(8)?, MAPVK_VSC_TO_VK) };
        return (vk != 0).then_some(vk);
    }
    if n.chars().count() == 1 {
        let c = n.chars().next()?.to_ascii_uppercase();
        if c.is_ascii_alphanumeric() {
            return Some(c as u32);
        }
    }
    let lower = n.to_ascii_lowercase();
    if let Some(num) = lower.strip_prefix('f').and_then(|d| d.parse::<u32>().ok())
        && (1..=24).contains(&num)
    {
        return Some(0x6F + num);
    }
    Some(match lower.as_str() {
        "return" | "enter" | "kp_enter" => 0x0D,
        "space" => 0x20,
        "tab" => 0x09,
        "escape" | "esc" => 0x1B,
        "backspace" => 0x08,
        "delete" => 0x2E,
        "insert" => 0x2D,
        "home" => 0x24,
        "end" => 0x23,
        "prior" | "page_up" | "pageup" => 0x21,
        "next" | "page_down" | "pagedown" => 0x22,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "print" => 0x2C,
        "pause" => 0x13,
        "caps_lock" => 0x14,
        "comma" => 0xBC,
        "period" => 0xBE,
        "minus" => 0xBD,
        "equal" | "plus" => 0xBB,
        "slash" => 0xBF,
        "backslash" => 0xDC,
        "semicolon" => 0xBA,
        "apostrophe" => 0xDE,
        "grave" => 0xC0,
        "bracketleft" => 0xDB,
        "bracketright" => 0xDD,
        "super_l" => 0x5B,
        "super_r" => 0x5C,
        "alt_l" => 0xA4,
        "alt_r" => 0xA5,
        "control_l" => 0xA2,
        "control_r" => 0xA3,
        "shift_l" => 0xA0,
        "shift_r" => 0xA1,
        "xf86audioraisevolume" => 0xAF,
        "xf86audiolowervolume" => 0xAE,
        "xf86audiomute" => 0xAD,
        "xf86audioplay" | "xf86audiopause" => 0xB3,
        "xf86audionext" => 0xB0,
        "xf86audioprev" => 0xB1,
        "xf86audiostop" => 0xB2,
        "kp_0" => 0x60,
        "kp_1" => 0x61,
        "kp_2" => 0x62,
        "kp_3" => 0x63,
        "kp_4" => 0x64,
        "kp_5" => 0x65,
        "kp_6" => 0x66,
        "kp_7" => 0x67,
        "kp_8" => 0x68,
        "kp_9" => 0x69,
        _ => return None,
    })
}

fn trigger_for(key: &str) -> Option<Trigger> {
    match key.trim().to_ascii_lowercase().as_str() {
        "mouse:272" => Some(Trigger::Button(1)),
        "mouse:273" => Some(Trigger::Button(2)),
        "mouse:274" => Some(Trigger::Button(3)),
        "mouse_up" => Some(Trigger::Wheel(1)),
        "mouse_down" => Some(Trigger::Wheel(-1)),
        _ => vk_for(key).map(Trigger::Key),
    }
}

/// Windows reserves these SUPER combos below any hook (they can never be bound): SUPER+L locks the PC.
pub const RESERVED_SUPER_KEYS: &[&str] = &["L"];

/// `alt_too`: every SUPER bind also works with ALT instead (unless that ALT combo is bound already), so ALT can be
/// the main modifier while SUPER keeps working - and SUPER+L, which Windows keeps for locking, gets a usable ALT+L.
pub fn with_alt_variants(binds: &[Bind]) -> Vec<Bind> {
    alt_variants(binds, false)
}

pub(super) fn alt_variants(binds: &[Bind], numbered: bool) -> Vec<Bind> {
    let mut out: Vec<Bind> = binds.to_vec();
    for bind in binds {
        if !bind.mods.sup || bind.mods.alt {
            continue;
        }
        let mut alt = bind.clone();
        alt.mods.sup = false;
        alt.mods.alt = true;
        let taken = binds.iter().any(|b| {
            b.key.eq_ignore_ascii_case(&alt.key) && b.mods == alt.mods && b.submap == alt.submap && b.flags.release == alt.flags.release
        });
        let numbered_taken = numbered
            && alt.submap.is_none()
            && mod_bits(&alt.mods) == ALT
            && trigger_for(&alt.key).is_some_and(|trigger| {
                matches!(trigger, Trigger::Key(0x30..=0x39)) && binds.iter().any(|b| {
                    b.submap.is_none()
                        && (b.flags.ignore_mods || mod_bits(&b.mods) == ALT)
                        && trigger_for(&b.key) == Some(trigger)
                })
            });
        if !taken && !numbered_taken {
            out.push(alt);
        }
    }
    out
}

/// Replaces the bind table (config load / reload). Returns the keys that could not be understood.
pub fn set_binds(binds: &[Bind], numbered: bool) -> Vec<String> {
    let mut table = Vec::new();
    let mut unknown = Vec::new();
    for bind in binds {
        if bind.mods.sup && RESERVED_SUPER_KEYS.iter().any(|k| bind.key.eq_ignore_ascii_case(k)) {
            tracing::warn!("hypr: SUPER+{} is kept by Windows (it locks the PC) and cannot be bound - use the ALT version (--hyprland-alt)", bind.key);
        }
        match trigger_for(&bind.key) {
            Some(trigger) => table.push(Compiled { trigger, mods: mod_bits(&bind.mods), bind: bind.clone() }),
            None => unknown.push(bind.key.clone()),
        }
    }
    if numbered {
        for number in 1..=super::ipc::IDS_PER_MONITOR {
            let vk = 0x30 + (number % 10) as u32;
            let trigger = Trigger::Key(vk);
            // A release-only or non-consuming explicit binding owns the chord, too.
            if table.iter().any(|c| {
                c.trigger == trigger
                    && c.bind.submap.is_none()
                    && (c.mods == ALT || c.bind.flags.ignore_mods)
            }) {
                continue;
            }
            table.push(Compiled {
                trigger,
                mods: ALT,
                bind: Bind {
                    mods: Mods { alt: true, ..Mods::default() },
                    key: (vk as u8 as char).to_string(),
                    dispatcher: "workspace".into(),
                    arg: number.to_string(),
                    ..Bind::default()
                },
            });
        }
    }
    *TABLE.write() = table;
    *SUBMAP.write() = None;
    unknown
}

/// the binds in use now (keyword bind = ... adds to them)
pub fn current_binds() -> Vec<Bind> {
    TABLE.read().iter().map(|c| c.bind.clone()).collect()
}

pub fn current_submap() -> Option<String> {
    SUBMAP.read().clone()
}

/// Starts the hook thread and the worker (once). Binds come from `set_binds`.
pub fn start(wm: Arc<Mutex<WindowManager>>) {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let (tx, rx) = crossbeam_channel::unbounded::<Job>();
    let _ = JOBS.set(tx);
    let _ = RELEASE_WM.set(Arc::clone(&wm));
    *HELD.lock() = Some(HashSet::new());

    std::thread::Builder::new()
        .name("hypr-binds-worker".into())
        .spawn(move || {
            for job in rx {
                match job {
                    Job::Run(dispatcher, arg) => run(&wm, &dispatcher, &arg),
                }
            }
        })
        .expect("could not start the keybind worker");

    for (name, mailbox) in [
        ("hypr-move-worker", &MOVE_MAILBOXES),
        ("hypr-resize-worker", &RESIZE_MAILBOXES),
    ]
    .into_iter()
    .flat_map(|(name, slots)| slots.iter().map(move |slot| (name, slot)))
    {
        std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                let events = winevent_listener::event_tx();
                loop {
                    mailbox.process_next(position_modifier_drag, |drag, release, delta| {
                        drag_owner_is_current(drag)
                            && events
                                .send(modifier_drag_end_event(drag, release, delta))
                                .is_ok()
                    });
                }
            })
            .expect("could not start a modifier drag worker");
    }

    std::thread::Builder::new()
        .name("hypr-binds-hook".into())
        .spawn(|| unsafe {
            let keyboard = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), None, 0);
            let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), None, 0);
            if keyboard.is_err() || mouse.is_err() {
                tracing::error!("hypr: could not install the keyboard/mouse hooks: {:?} {:?}", keyboard.err(), mouse.err());
                return;
            }
            tracing::info!("hypr: keybinds active");
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        })
        .expect("could not start the keybind hook thread");
}

/// Runs one dispatcher (also used by the IPC's `dispatch`).
pub fn run(wm: &Arc<Mutex<WindowManager>>, dispatcher: &str, arg: &str) {
    // the infinite canvas (milestone 7): canvas = go there / back, movetocanvas = push the active window onto it
    match dispatcher {
        "canvas" => return super::special::canvas_toggle(wm),
        "movetocanvas" => return super::special::canvas_push(wm),
        "aether" => return super::ipc::aether_event(arg), // eg. aether, wallpaper next (the shell listens)
        "openfloating" => {
            if let Err(error) = super::open_floating::dispatch_chooser(arg) {
                tracing::warn!(%error, "open floating: could not open the chooser");
            }
            return;
        }
        // niri's column actions: niri, switch-preset-column-width / maximize-column / set-column-width -10% ...
        "niri" => {
            let (action, rest) = arg.trim().split_once(' ').unwrap_or((arg.trim(), ""));
            if !crate::niri::action(wm, action, rest) {
                tracing::warn!("niri: unknown action {action}");
            }
            return;
        }
        "workspace" => super::special::canvas_leave(wm, false),
        _ => {}
    }
    // dwindle workspaces: togglesplit / resizeactive act on the split itself (exact pixels, one split)
    let dwindle_op = match dispatcher {
        "layoutmsg" if arg.trim() == "togglesplit" => Some(("togglesplit", "")),
        "togglesplit" | "resizeactive" => Some((dispatcher, arg)),
        _ => None,
    };
    if let Some((d, a)) = dwindle_op
        && super::dwindle_action(wm, d, a)
    {
        return;
    }
    // master workspaces: layoutmsg mfact / orientation...
    if dispatcher == "layoutmsg" && super::master_action(wm, arg) {
        return;
    }
    // fullscreen 0 (and fullscreenstate): the whole monitor; fullscreen 1 stays maximize-with-gaps (monocle)
    if (dispatcher == "fullscreen" && matches!(arg.trim(), "" | "0")) || dispatcher == "fullscreenstate" {
        super::toggle_true_fullscreen(wm);
        return;
    }
    let action = super::dispatch::translate(dispatcher, arg);
    if dispatcher.starts_with("movetoworkspace") && matches!(action, Action::Wm(_))
        && let Ok(hwnd) = WindowsApi::foreground_window()
        && super::special::release(hwnd)
    {
        // komorebi manages it again (asynchronously); give it a moment before moving it
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
    match action {
        Action::Wm(messages) => {
            for message in messages {
                if let Err(error) = crate::process_command::run_command(wm, message) {
                    tracing::warn!("hypr: {dispatcher} {arg}: {error}");
                }
            }
        }
        Action::Exec(command) => exec(&command),
        Action::Submap(name) => {
            tracing::info!("hypr: submap {:?}", name);
            super::ipc::submap_changed(name.as_deref());
            *SUBMAP.write() = name;
        }
        Action::ToggleSpecial(name) => super::special::toggle(wm, &name),
        Action::MoveToSpecial { name, silent } => super::special::move_active(wm, &name, silent),
        Action::Drag(_) => {} // handled by the mouse hook
        Action::Nothing => {}
        Action::Unsupported(what) => tracing::info!("hypr: not supported yet: {what}"),
    }
}

/// `exec`: through the Windows shell, detached, without a console window
pub fn exec(command: &str) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let command = command.trim();
    if command.is_empty() {
        return;
    }
    let result = std::process::Command::new("cmd.exe")
        .raw_arg(format!("/D /C start \"\" {command}"))
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    if let Err(error) = result {
        tracing::warn!("hypr: exec {command}: {error}");
    }
}

fn queue(bind: &Bind) {
    if let Some(tx) = JOBS.get() {
        let _ = tx.send(Job::Run(bind.dispatcher.clone(), bind.arg.clone()));
    }
}

fn route_overview_layout(bind: &Bind, dispatch: bool, owner: Option<u64>) -> Option<u64> {
    let wm = RELEASE_WM.get()?;
    let edit = crate::overview::LayoutEdit::from_binding(&bind.dispatcher, &bind.arg)?;
    crate::overview::queue_layout_edit(wm, edit, dispatch, owner)
}

fn queue_key(bind: &Bind, dispatch: bool, owner: Option<u64>) -> Option<u64> {
    let routed = route_overview_layout(bind, dispatch, owner);
    if routed.is_none() && owner.is_none() && dispatch {
        queue(bind);
    }
    routed
}

fn inject_mask() {
    let key = |up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(MASK_KEY),
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                time: 0,
                dwExtraInfo: MARKER,
            },
        },
    };
    unsafe {
        SendInput(&[key(false), key(true)], std::mem::size_of::<INPUT>() as i32);
    }
}

/// the binds of the active submap with this trigger whose mods match (`bindi` ignores mods)
fn matching(trigger: Trigger, mods: u8, release: bool) -> Vec<Bind> {
    let submap = SUBMAP.read().clone();
    TABLE
        .read()
        .iter()
        .filter(|c| c.trigger == trigger && c.bind.submap == submap && c.bind.flags.release == release)
        .filter(|c| {
            if c.bind.flags.ignore_mods {
                return true;
            }
            // a modifier key bound to itself (`bindr = SUPER, SUPER_L`): its own bit is not required twice
            let own = match trigger {
                Trigger::Key(vk) => modifier_bit(vk),
                _ => 0,
            };
            c.mods & !own == mods & !own
        })
        .map(|c| c.bind.clone())
        .collect()
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code as u32 != HC_ACTION {
        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    }
    let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
    let injected = info.flags.0 & LLKHF_INJECTED.0 != 0;
    if injected && info.dwExtraInfo == MARKER {
        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    }
    let up = info.flags.0 & LLKHF_UP.0 != 0;
    let vk = info.vkCode;
    // A press consumed by the overview owns its repeat and release even after
    // that overview closes. Synthetic input cannot release a physical key's claim.
    static OVERVIEW_HELD: Mutex<Option<HashMap<(u32, bool), u64>>> = Mutex::new(None);
    let key = (vk, injected);
    let owner = OVERVIEW_HELD.lock().as_mut().and_then(|held| {
        if up { held.remove(&key) } else { held.get(&key).copied() }
    });
    let remember = |session| {
        OVERVIEW_HELD.lock().get_or_insert_with(HashMap::new).insert(key, session);
    };

    let bit = modifier_bit(vk);
    if bit != 0 {
        if up {
            // release binds on a lone modifier (`bindr = SUPER, SUPER_L, exec, ...`)
            let mods = MODS.load(Ordering::SeqCst);
            let lone = !OTHER_KEY.load(Ordering::SeqCst);
            MODS.fetch_and(!bit, Ordering::SeqCst);
            if lone {
                let binds = matching(Trigger::Key(vk), mods, true);
                for bind in &binds {
                    queue_key(bind, true, owner);
                }
            }
        } else {
            if MODS.load(Ordering::SeqCst) & bit == 0 {
                OTHER_KEY.store(false, Ordering::SeqCst);
            }
            let mods = MODS.fetch_or(bit, Ordering::SeqCst) | bit;
            if owner.is_none()
                && let Some(session) = matching(Trigger::Key(vk), mods, true)
                    .iter().find_map(|bind| route_overview_layout(bind, false, None))
            {
                remember(session);
            }
        }
        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    }

    let mods = MODS.load(Ordering::SeqCst);
    // Input attribution is physical-only; synthetic down/up must not prime
    // or rearm it. Leave the existing binding-repeat policy untouched.
    static APP_HELD: Mutex<Option<HashSet<u32>>> = Mutex::new(None);
    let physical_press = !injected && {
        let mut keys = APP_HELD.lock();
        let keys = keys.get_or_insert_with(HashSet::new);
        if up {
            keys.remove(&vk);
            false
        } else {
            keys.insert(vk)
        }
    };
    let mut held_guard = HELD.lock();
    let held = held_guard.get_or_insert_with(HashSet::new);

    if up {
        held.remove(&vk);
        drop(held_guard);
        let binds = matching(Trigger::Key(vk), mods, true);
        let mut overview_owned = owner.is_some();
        for bind in &binds {
            overview_owned |= queue_key(bind, true, owner).is_some();
        }
        if overview_owned || binds.iter().any(|b| !b.flags.non_consuming) {
            return LRESULT(1);
        }
        // the key's press was consumed by a bind: eat its release as well
        if TABLE.read().iter().any(|c| c.trigger == Trigger::Key(vk) && !c.bind.flags.non_consuming && !c.bind.flags.release && c.mods == mods) {
            return LRESULT(1);
        }
        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    }

    OTHER_KEY.store(true, Ordering::SeqCst);
    let repeat = !held.insert(vk);
    drop(held_guard);

    let binds = matching(Trigger::Key(vk), mods, false);
    if owner.is_none() && physical_press && crate::desktop_reveal::observes_app_input()
        && !binds.iter().any(|bind| bind.dispatcher.eq_ignore_ascii_case("toggledesktop"))
        && (desktop_switch_key(vk, mods)
            || (binds.iter().all(|bind| bind.flags.non_consuming)
                && desktop_app_key(vk, mods)
                && WindowsApi::foreground_window().ok().is_some_and(|hwnd| {
                    WindowsApi::is_window_visible(hwnd) && WindowManager::desktop_foreground_app(hwnd)
                })))
    {
        crate::desktop_reveal::note_app_input();
    }
    let mut overview_owned = owner;
    for bind in &binds {
        let routed = queue_key(bind, !repeat || bind.flags.repeat, owner);
        overview_owned = overview_owned.or(routed);
    }
    // A release binding must reach key-up, not first open the highlighted card on key-down.
    if overview_owned.is_none() && binds.iter().all(|b| b.flags.non_consuming) {
        overview_owned = matching(Trigger::Key(vk), mods, true)
            .iter()
            .find_map(|bind| route_overview_layout(bind, false, None));
    }
    if let Some(session) = overview_owned {
        remember(session);
    } else if binds.iter().all(|b| b.flags.non_consuming) {
        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    }
    if !repeat && mods & (SUPER | ALT) != 0 {
        inject_mask();
    }
    LRESULT(1)
}

fn desktop_switch_key(vk: u32, mods: u8) -> bool {
    (mods & ALT != 0 && matches!(vk, 0x09 | 0x1b))
        || (mods & SUPER != 0 && matches!(vk, 0x09 | 0x30..=0x39))
}

fn desktop_app_key(vk: u32, mods: u8) -> bool {
    mods & (SUPER | ALT | CTRL) == 0
        && matches!(vk, 0x08 | 0x09 | 0x0d | 0x1b | 0x20..=0x28 | 0x2e
            | 0x30..=0x39 | 0x41..=0x5a | 0x60..=0x6f | 0xba..=0xc0 | 0xdb..=0xdf | 0xe2)
}

/// a window bindm may drag: titled, not a tool/no-activate window (the shell's wallpaper, bars, the desktop are not)
fn draggable(hwnd: isize) -> bool {
    const WS_EX_TOOLWINDOW: isize = 0x80;
    const WS_EX_NOACTIVATE: isize = 0x0800_0000;
    const WS_EX_APPWINDOW: isize = 0x40000;
    let ex = WindowsApi::gwl_ex_style(hwnd).unwrap_or(0) as isize;
    if ex & WS_EX_NOACTIVATE != 0 || (ex & WS_EX_TOOLWINDOW != 0 && ex & WS_EX_APPWINDOW == 0) {
        return false;
    }
    let class = WindowsApi::real_window_class_w(hwnd).unwrap_or_default();
    // Read the cached caption; GetWindowText can send WM_GETTEXT to our own process.
    let mut caption = [0; 2];
    !matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
        && (unsafe { InternalGetWindowText(HWND(hwnd as _), &mut caption) }) > 0
}

fn root_window_at(pt: POINT) -> isize {
    unsafe {
        let hwnd = WindowFromPoint(pt);
        let root = GetAncestor(hwnd, GA_ROOT);
        if root.0.is_null() { hwnd.0 as isize } else { root.0 as isize }
    }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code as u32 != HC_ACTION {
        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    }
    let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
    let message = wparam.0 as u32;
    let mods = MODS.load(Ordering::SeqCst);

    let button = match message {
        WM_LBUTTONDOWN | WM_LBUTTONUP => 1,
        WM_RBUTTONDOWN | WM_RBUTTONUP => 2,
        WM_MBUTTONDOWN | WM_MBUTTONUP => 3,
        _ => 0,
    };
    let down = matches!(message, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN);

    match message {
        WM_MOUSEMOVE => {
            let drag = DRAG.lock();
            if let Some(drag) = drag.as_ref() {
                drag.preview(info.pt);
            }
        }
        _ if button != 0 && down => {
            if crate::desktop_reveal::observes_app_input()
                && WindowManager::desktop_foreground_app(root_window_at(info.pt))
            {
                crate::desktop_reveal::note_app_input();
            }
            let binds = matching(Trigger::Button(button), mods, false);
            if let Some(bind) = binds.first() {
                OTHER_KEY.store(true, Ordering::SeqCst);
                if bind.flags.mouse {
                    if DRAG.lock().is_some() {
                        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
                    }
                    let kind = if bind.dispatcher == "resizewindow" { MouseDrag::Resize } else { MouseDrag::Move };
                    let hwnd = root_window_at(info.pt);
                    if !draggable(hwnd) {
                        // not an app window: let the click through untouched
                        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
                    }
                    if let Ok(Some(drag)) = Drag::begin(kind, button, hwnd, info.pt) {
                        *DRAG.lock() = Some(drag);
                    } else {
                        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
                    }
                } else {
                    // As with wheel binds, run every ordinary action in order.
                    // A drag still has to own the press from the first match.
                    for action in binds.iter().filter(|b| !b.flags.mouse) {
                        queue(action);
                    }
                }
                EATEN_BUTTONS.fetch_or(1 << button, Ordering::SeqCst);
                if mods & (SUPER | ALT) != 0 {
                    inject_mask();
                }
                return LRESULT(1);
            }
        }
        _ if button != 0 => {
            if EATEN_BUTTONS.fetch_and(!(1 << button), Ordering::SeqCst) & (1 << button) != 0 {
                let mut drag = DRAG.lock();
                if drag.as_ref().is_some_and(|d| d.button == button)
                    && let Some(drag) = drag.take()
                {
                    drag.release(info.pt);
                }
                return LRESULT(1);
            }
        }
        WM_MOUSEWHEEL => {
            let delta = (info.mouseData >> 16) as i16;
            let binds = matching(Trigger::Wheel(if delta > 0 { 1 } else { -1 }), mods, false);
            if !binds.is_empty() {
                for bind in &binds {
                    queue(bind);
                }
                return LRESULT(1);
            }
        }
        _ => {}
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifier_move_drains_stalled_win32_preview_before_exact_drop() -> color_eyre::Result<()> {
        use std::sync::atomic::AtomicUsize;
        use std::thread;
        use std::time::Duration;
        use crossbeam_channel::{Receiver, RecvTimeoutError, bounded};
        use windows::Win32::Foundation::RECT;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowRect, PM_REMOVE,
            PeekMessageW, WINDOW_EX_STYLE, WM_WINDOWPOSCHANGED, WNDCLASSW, WS_OVERLAPPEDWINDOW,
        };
        use windows::core::w;

        const WAIT: Duration = Duration::from_secs(3);
        static ARMED: AtomicBool = AtomicBool::new(false);
        static CHANGES: AtomicUsize = AtomicUsize::new(0);
        static STALL: OnceLock<(Sender<()>, Receiver<()>)> = OnceLock::new();
        unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
            if msg == WM_WINDOWPOSCHANGED
                && ARMED.load(Ordering::Acquire)
                && CHANGES.fetch_add(1, Ordering::SeqCst) == 0
                && let Some((entered, resume)) = STALL.get()
            {
                let _ = entered.try_send(());
                let _ = resume.recv_timeout(WAIT);
            }
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }

        let (enter, entered) = bounded(1);
        let (resume, held) = bounded(1);
        assert!(STALL.set((enter, held)).is_ok());
        let (ready, window) = bounded(1);
        let (stop, stopping) = bounded::<()>(1);
        let target = thread::spawn(move || -> color_eyre::Result<()> {
            let module = WindowsApi::module_handle_w()?;
            let name = w!("AetherStalledModifierMoveTest");
            WindowsApi::register_class_w(&WNDCLASSW {
                hInstance: module.into(),
                lpszClassName: name,
                lpfnWndProc: Some(proc),
                ..Default::default()
            })?;
            let hwnd = unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0), name, name, WS_OVERLAPPEDWINDOW,
                    50, 70, 420, 310, None, None, Some(module.into()), None,
                )?
            };
            ARMED.store(true, Ordering::Release);
            if ready.send(hwnd.0 as isize).is_ok() {
                let mut msg = MSG::default();
                while stopping.recv_timeout(Duration::from_millis(1)) == Err(RecvTimeoutError::Timeout) {
                    while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                        unsafe { DispatchMessageW(&msg) };
                    }
                }
            }
            unsafe { DestroyWindow(hwnd)? };
            Ok(())
        });
        let hwnd = window.recv_timeout(WAIT)?;
        let mut before = RECT::default();
        unsafe { GetWindowRect(HWND(hwnd as _), &mut before)? };
        let origin = WindowsApi::window_outer_origin(hwnd)?;
        let drag = DragMotion {
            hwnd,
            owner: WindowsApi::window_thread_process_id(hwnd),
            start: (50, 70),
            geometry: DragGeometry::Move { outer_origin: (origin.x, origin.y) },
        };
        let mailbox = Arc::new(DragMailbox::new());
        assert!(mailbox.begin(drag));
        let worker = Arc::clone(&mailbox);
        let (returned, first) = bounded(1);
        let (commit, drop_event) = bounded(1);
        let producer = thread::spawn(move || {
            worker.process_next(
                |drag, point| {
                    let placed = position_modifier_drag(drag, point);
                    let _ = returned.send(placed.is_ok());
                    placed
                },
                |_, _, _| panic!("preview committed"),
            );
            worker.process_next(position_modifier_drag, |drag, release, delta| {
                assert_eq!(delta, (0, 0));
                commit.send((drag.hwnd, release.point, CHANGES.load(Ordering::SeqCst))).is_ok()
            });
        });
        mailbox.preview((51, 71));
        entered.recv_timeout(WAIT)?;
        for i in 2..=120 {
            mailbox.preview((50 + i, 70 - i));
        }
        let release = (210, 23);
        let mut identity = crate::modifier_drag_route::WorkspaceRouteIdentity::default();
        mailbox.release(ModifierRelease::capture(release, 1, &mut identity));
        assert_eq!(first.recv_timeout(Duration::from_millis(100)), Err(RecvTimeoutError::Timeout));
        assert_eq!(CHANGES.load(Ordering::SeqCst), 1);
        resume.send(())?;
        assert!(first.recv_timeout(WAIT)?);
        assert_eq!(drop_event.recv_timeout(WAIT)?, (hwnd, release, 2));
        assert!(mailbox.complete(hwnd, drag.owner));
        let mut after = RECT::default();
        unsafe { GetWindowRect(HWND(hwnd as _), &mut after)? };
        assert_eq!(
            (after.left, after.top, after.right, after.bottom),
            (before.left + 160, before.top - 47, before.right + 160, before.bottom - 47)
        );
        producer.join().unwrap();
        stop.send(())?;
        target.join().unwrap()?;
        assert!(!drag_owner_is_current(drag));
        assert!(position_modifier_drag(drag, release).is_err());
        Ok(())
    }

    #[test]
    fn modifier_move_positions_the_win32_window_without_recalculating_its_frame()
    -> color_eyre::Result<()> {
        use std::sync::atomic::AtomicUsize;
        use windows::Win32::Foundation::{HWND, RECT};
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowRect, WINDOW_EX_STYLE,
            WM_NCCALCSIZE, WNDCLASSW, WS_OVERLAPPEDWINDOW,
        };
        use windows::core::w;

        static FRAME_CALCULATIONS: AtomicUsize = AtomicUsize::new(0);

        unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
            if msg == WM_NCCALCSIZE {
                FRAME_CALCULATIONS.fetch_add(1, Ordering::Relaxed);
            }
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }

        struct TestWindow(HWND);
        impl Drop for TestWindow {
            fn drop(&mut self) {
                let _ = unsafe { DestroyWindow(self.0) };
            }
        }

        let module = WindowsApi::module_handle_w()?;
        let name = w!("AetherModifierMoveTest");
        WindowsApi::register_class_w(&WNDCLASSW {
            hInstance: module.into(),
            lpszClassName: name,
            lpfnWndProc: Some(proc),
            ..Default::default()
        })?;
        let hwnd = TestWindow(unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0), name, name, WS_OVERLAPPEDWINDOW,
                50, 70, 420, 310, None, None, Some(module.into()), None,
            )?
        });
        let before = {
            let mut rect = RECT::default();
            unsafe { GetWindowRect(hwnd.0, &mut rect)? };
            rect
        };
        let handle = Window::from(hwnd.0).hwnd;
        let drag = DragMotion {
            hwnd: handle,
            owner: WindowsApi::window_thread_process_id(handle),
            start: (107, 125),
            geometry: DragGeometry::Move { outer_origin: (before.left, before.top) },
        };
        assert!(
            FRAME_CALCULATIONS.load(Ordering::Relaxed) > 0,
            "fixture did not see creation of the native frame"
        );
        FRAME_CALCULATIONS.store(0, Ordering::Relaxed);
        for (dx, dy) in [(70, 40), (94, 63), (110, 97)] {
            assert_eq!(
                position_modifier_drag(drag, (drag.start.0 + dx, drag.start.1 + dy)),
                Ok(Placed::Move)
            );
            let mut after = RECT::default();
            unsafe { GetWindowRect(hwnd.0, &mut after)? };
            assert_eq!(
                (after.left, after.top, after.right, after.bottom),
                (before.left + dx, before.top + dy, before.right + dx, before.bottom + dy)
            );
        }
        assert_eq!(
            FRAME_CALCULATIONS.load(Ordering::Relaxed), 0,
            "a move-only modifier drag forced the app to recalculate its window frame"
        );
        Ok(())
    }

    #[test]
    fn key_names() {
        assert_eq!(vk_for("Q"), Some('Q' as u32));
        assert_eq!(vk_for("q"), Some('Q' as u32));
        assert_eq!(vk_for("1"), Some('1' as u32));
        assert_eq!(vk_for("Return"), Some(0x0D));
        assert_eq!(vk_for("left"), Some(0x25));
        assert_eq!(vk_for("F12"), Some(0x7B));
        assert_eq!(vk_for("XF86AudioRaiseVolume"), Some(0xAF));
        assert_eq!(vk_for("SUPER_L"), Some(0x5B));
        assert_eq!(vk_for("nonsense_key"), None);
        assert_eq!(trigger_for("mouse:272"), Some(Trigger::Button(1)));
        assert_eq!(trigger_for("mouse_down"), Some(Trigger::Wheel(-1)));
    }

    #[test]
    fn alt_variants() {
        let conf = super::super::conf::HyprConf::parse_str(
            "bind = SUPER, Q, killactive
bind = SUPER, L, exec, a
bind = ALT, L, exec, mine
bindm = SUPER, mouse:272, movewindow
bind = SUPER ALT, X, exec, b
",
            std::path::Path::new("."),
        );
        let all = with_alt_variants(&conf.binds);
        let alt: Vec<String> = all.iter().filter(|b| b.mods.alt && !b.mods.sup).map(|b| format!("{}:{}", b.key, b.arg)).collect();
        // ALT+Q added, ALT+L kept as the user wrote it (not replaced), ALT drag added, SUPER+ALT+X untouched
        assert_eq!(alt, vec!["L:mine".to_string(), "Q:".to_string(), "mouse:272:".to_string()]);
    }

    #[test]
    fn the_users_config_compiles() {
        let conf = super::super::conf::HyprConf::parse_str(
            "$mainMod = SUPER\nbind = $mainMod, Return, exec, wt.exe\nbind = $mainMod CTRL, left, resizeactive, -40 0\nbindm = $mainMod, mouse:272, movewindow\nbind = $mainMod, S, togglespecialworkspace, magic\n",
            std::path::Path::new("."),
        );
        assert!(set_binds(&conf.binds, false).is_empty());
        let table = TABLE.read();
        assert_eq!(table.len(), 4);
        assert_eq!(table[1].mods, SUPER | CTRL);
        assert_eq!(table[2].trigger, Trigger::Button(1));
    }
}
