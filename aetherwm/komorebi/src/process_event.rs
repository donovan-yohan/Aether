use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use color_eyre::eyre;
use color_eyre::eyre::OptionExt;
use crossbeam_utils::atomic::AtomicConsume;
use parking_lot::Mutex;

use crate::core::OperationDirection;
use crate::core::Rect;
use crate::core::Sizing;
use crate::core::WindowContainerBehaviour;

use crate::CURRENT_VIRTUAL_DESKTOP;
use crate::DefaultLayout;
use crate::HIDDEN_HWNDS;
use crate::Layout;
use crate::Notification;
use crate::NotificationEvent;
use crate::REGEX_IDENTIFIERS;
use crate::TRAY_AND_MULTI_WINDOW_IDENTIFIERS;
use crate::VirtualDesktopNotification;
use crate::Window;
use crate::border_manager;
use crate::border_manager::BORDER_OFFSET;
use crate::border_manager::BORDER_WIDTH;
use crate::current_virtual_desktop;
use crate::hypr::binds::ModifierDragCompletion;
use crate::modifier_drag_route::{ModifierRelease, Point, unique_monitor_index};
use crate::notify_subscribers;
use crate::splash;
use crate::splash::mdm_enrollment;
use crate::stackbar_manager;
use crate::state::State;
use crate::transparency_manager;
use crate::window::RuleDebug;
use crate::window::should_act;
use crate::window_manager::WindowManager;
use crate::window_manager_event::ModifierDragKind;
use crate::window_manager_event::WindowManagerEvent;
use crate::windows_api::WindowsApi;
use crate::winevent::WinEvent;
use crate::workspace::WorkspaceLayer;

// The WM guard serializes receive accounting and tail reservations. Native
// producers racing the length snapshot are wholly before or after it.
#[derive(Debug, Default)]
pub(crate) struct FollowUps {
    received: usize,
    pending: std::collections::VecDeque<(usize, WindowManagerEvent, bool)>,
    commands: usize,
    space: Arc<parking_lot::Condvar>,
    configuration: Option<crossbeam_channel::Sender<eyre::Result<()>>>,
}

impl FollowUps {
    const COMMAND_LIMIT: usize = 20;
    // Before CompleteConfiguration there is no reader. Bound the script's
    // backlog separately and fail startup rather than block its own handshake.
    const SCRIPT_LIMIT: usize = 1024;

    pub(crate) fn begin_configuration(&mut self) -> crossbeam_channel::Receiver<eyre::Result<()>> {
        let (tx, rx) = crossbeam_channel::bounded(1);
        self.configuration = Some(tx);
        rx
    }

    pub(crate) fn configuring(&self) -> bool {
        self.configuration.is_some()
    }

    pub(crate) fn finish_configuration(&mut self, result: eyre::Result<()>) {
        if let Some(tx) = self.configuration.take() {
            let _ = tx.send(result);
        }
    }

    pub(crate) fn enqueue(&mut self, rx: &crossbeam_channel::Receiver<WindowManagerEvent>, event: WindowManagerEvent) {
        self.pending.push_back((self.received.wrapping_add(rx.len()), event, false));
    }

    pub(crate) fn check_capacity(&self) -> eyre::Result<()> {
        let limit = if self.configuring() { Self::SCRIPT_LIMIT } else { Self::COMMAND_LIMIT };
        if self.commands >= limit {
            return Err(std::io::Error::other("lifecycle command queue is full").into());
        }
        Ok(())
    }

    pub(crate) fn submit(
        &mut self,
        tx: &crossbeam_channel::Sender<WindowManagerEvent>,
        event: WindowManagerEvent,
    ) -> eyre::Result<()> {
        self.check_capacity()?;
        match tx.try_send(event) {
            Ok(()) => Ok(()),
            Err(crossbeam_channel::TrySendError::Full(event)) => {
                // Full until the guard is released: the reader already has a wakeup.
                self.pending.push_back((self.received.wrapping_add(tx.len()), event, true));
                self.commands += 1;
                Ok(())
            }
            Err(error) => Err(error.into()),
        }
    }

    fn ready(&mut self) -> Option<WindowManagerEvent> {
        if self.pending.front()?.0 != self.received {
            return None;
        }
        let (_, event, command) = self.pending.pop_front()?;
        if command {
            self.commands -= 1;
            self.space.notify_all();
        }
        Some(event)
    }

    fn received(&mut self) {
        self.received = self.received.wrapping_add(1);
    }

    fn next(&mut self, rx: &crossbeam_channel::Receiver<WindowManagerEvent>) -> Result<WindowManagerEvent, crossbeam_channel::TryRecvError> {
        if let Some(event) = self.ready() {
            return Ok(event);
        }
        let event = rx.try_recv()?;
        self.received();
        Ok(event)
    }
}

// A socket write has already returned to the caller. Saturation is backpressure,
// not a reason to discard its command. Release the manager so the reader can drain.
pub(crate) fn wait_for_command_space(wm: &mut parking_lot::MutexGuard<'_, WindowManager>) -> eyre::Result<()> {
    while wm.follow_ups.check_capacity().is_err() {
        if wm.follow_ups.configuring() {
            let limit = FollowUps::SCRIPT_LIMIT;
            wm.follow_ups.finish_configuration(Err(eyre::eyre!("configuration exceeds {limit} queued lifecycle events")));
            eyre::bail!("configuration queue exhausted");
        }
        if crate::quit::requested() {
            eyre::bail!("window manager is shutting down");
        }
        let space = wm.follow_ups.space.clone();
        space.wait_for(wm, std::time::Duration::from_secs(1));
    }
    Ok(())
}

#[cfg(test)]
mod event_saturation {
    use super::*;
    use crossbeam_channel::bounded;

    #[test]
    fn configuration_batch_can_signal_before_a_reader_exists() -> eyre::Result<()> {
        let (tx, rx) = bounded(20);
        let mut work = FollowUps::default();
        let completion = work.begin_configuration();
        let count = 2 * FollowUps::COMMAND_LIMIT + 1;
        for hwnd in 1..=count {
            work.submit(&tx, WindowManagerEvent::Manage(Window::from(hwnd as isize)))?;
        }
        assert!(work.check_capacity().is_ok());
        work.finish_configuration(Ok(()));
        completion.try_recv()??;
        assert!(work.check_capacity().is_err());
        for hwnd in 1..=count {
            assert_eq!(work.next(&rx)?.hwnd(), hwnd as isize);
        }
        assert!(work.check_capacity().is_ok() && work.pending.is_empty());
        Ok(())
    }

    #[test]
    fn oversized_configuration_signals_failure_instead_of_waiting() -> eyre::Result<()> {
        let (tx, rx) = bounded(1);
        let socket = std::env::temp_dir().join(format!("aether-{}.sock", uuid::Uuid::new_v4()));
        let wm = Mutex::new(WindowManager::new(rx, Some(socket.clone()))?);
        let mut manager = wm.lock();
        let completion = manager.follow_ups.begin_configuration();
        let event = WindowManagerEvent::Manage(Window::from(1isize));
        for _ in 0..=FollowUps::SCRIPT_LIMIT {
            manager.follow_ups.submit(&tx, event)?;
        }
        assert!(wait_for_command_space(&mut manager).is_err());
        assert!(completion.try_recv()?.is_err());
        drop(manager);
        drop(wm);
        let _ = std::fs::remove_file(socket);
        Ok(())
    }

    #[test]
    fn saturated_commands_keep_their_place_across_native_refill() {
        let (tx, rx) = bounded(2);
        let mut work = FollowUps::default();
        let window = |hwnd: isize| Window::from(hwnd);
        work.submit(&tx, WindowManagerEvent::Manage(window(1))).unwrap();
        tx.try_send(WindowManagerEvent::Unmanage(window(2))).unwrap();
        work.submit(&tx, WindowManagerEvent::UnmanageExplicit(window(3), (42, 73))).unwrap();
        work.enqueue(&rx, WindowManagerEvent::Manage(window(4)));
        work.submit(&tx, WindowManagerEvent::Raise(window(5))).unwrap();
        assert_eq!(work.next(&rx).unwrap().hwnd(), 1);
        tx.try_send(WindowManagerEvent::Manage(window(6))).unwrap();
        work.submit(&tx, WindowManagerEvent::Unmanage(window(7))).unwrap();
        assert_eq!(work.next(&rx).unwrap().hwnd(), 2);
        assert!(matches!(work.next(&rx), Ok(WindowManagerEvent::UnmanageExplicit(w, (42, 73))) if w.hwnd == 3));
        for expected in 4..=7 {
            assert_eq!(work.next(&rx).unwrap().hwnd(), expected);
        }
        assert!(work.pending.is_empty() && rx.is_empty());
        assert_eq!(work.commands, 0);
    }

    #[test]
    fn full_command_reservations_release_the_manager_while_waiting() -> eyre::Result<()> {
        let (tx, rx) = bounded(1);
        let socket = std::env::temp_dir().join(format!("aether-{}.sock", uuid::Uuid::new_v4()));
        let wm = Mutex::new(WindowManager::new(rx.clone(), Some(socket.clone()))?);
        let event = WindowManagerEvent::Manage(Window::from(1isize));
        tx.try_send(event)?;
        for _ in 0..FollowUps::COMMAND_LIMIT {
            wm.lock().follow_ups.submit(&tx, event)?;
        }
        assert!(wm.lock().follow_ups.submit(&tx, event).is_err());
        let (entered, waiting) = bounded(0);
        std::thread::scope(|scope| {
            let waiter = scope.spawn(|| {
                let mut manager = wm.lock();
                entered.send(()).unwrap();
                wait_for_command_space(&mut manager).unwrap();
                manager.follow_ups.submit(&tx, event).unwrap();
            });
            waiting.recv().unwrap();
            // Keep the queue full past the old one-second command timeout.
            std::thread::sleep(std::time::Duration::from_millis(1100));
            let mut manager = wm.lock();
            manager.follow_ups.next(&rx).unwrap();
            manager.follow_ups.next(&rx).unwrap();
            drop(manager);
            waiter.join().unwrap();
        });
        for _ in 0..FollowUps::COMMAND_LIMIT {
            wm.lock().follow_ups.next(&rx)?;
        }
        assert!(wm.lock().follow_ups.pending.is_empty() && rx.is_empty());
        drop(wm);
        let _ = std::fs::remove_file(socket);
        Ok(())
    }

    #[test]
    fn startup_admission_preserves_native_and_canvas_order() {
        let (tx, rx) = bounded(2);
        let mut work = FollowUps::default();
        tx.try_send(WindowManagerEvent::Manage(Window::from(1isize))).unwrap();
        work.enqueue(&rx, WindowManagerEvent::Unmanage(Window::from(2isize)));
        tx.try_send(WindowManagerEvent::Destroy(WinEvent::ObjectDestroy, Window::from(3isize))).unwrap();
        for hwnd in 4isize..50 {
            work.enqueue(&rx, WindowManagerEvent::Manage(Window::from(hwnd)));
        }
        for hwnd in 1..50 {
            let event = work.ready().unwrap_or_else(|| {
                let event = rx.try_recv().unwrap();
                work.received();
                event
            });
            assert_eq!(event.hwnd(), hwnd);
            match hwnd {
                2 => assert!(matches!(event, WindowManagerEvent::Unmanage(_))),
                3 => assert!(matches!(event, WindowManagerEvent::Destroy(..))),
                _ => assert!(matches!(event, WindowManagerEvent::Manage(_))),
            }
        }
        assert!(rx.is_empty() && work.pending.is_empty());
    }

    #[test]
    fn held_producer_cannot_overtake_a_saturated_follow_up() {
        let (tx, rx) = bounded(1);
        let mut work = FollowUps::default();
        tx.try_send(WindowManagerEvent::Unmanage(Window::from(1isize))).unwrap();
        let (held, ready) = bounded(0);
        let producer = std::thread::spawn(move || {
            let later = WindowManagerEvent::Destroy(WinEvent::ObjectDestroy, Window::from(2isize));
            let refused = tx.try_send(later).unwrap_err();
            assert!(refused.is_full());
            held.send(()).unwrap();
            tx.send(refused.into_inner()).unwrap();
        });
        ready.recv().unwrap();
        work.enqueue(&rx, WindowManagerEvent::Manage(Window::from(1isize)));
        assert!(work.ready().is_none());
        assert!(matches!(rx.try_recv().unwrap(), WindowManagerEvent::Unmanage(_)));
        work.received();
        producer.join().unwrap();
        assert!(matches!(work.ready().unwrap(), WindowManagerEvent::Manage(_)));
        assert!(matches!(rx.try_recv().unwrap(), WindowManagerEvent::Destroy(..)));
        assert!(rx.is_empty() && work.pending.is_empty());
    }

    #[test]
    fn focus_follow_ups_are_bounded_with_continuous_refill() {
        let (tx, rx) = bounded(20);
        let mut work = FollowUps::default();
        let focus = |hwnd: isize| WindowManagerEvent::FocusChange(WinEvent::SystemForeground, Window::from(hwnd));
        for hwnd in 1..=20 {
            tx.try_send(focus(hwnd)).unwrap();
        }
        let mut managed = Vec::new();
        for hwnd in 1..=200 {
            while let Some(event) = work.ready() {
                managed.push(event.hwnd());
            }
            let event = rx.try_recv().unwrap();
            work.received();
            assert_eq!(event.hwnd(), hwnd);
            // Force the competing producer to win the just-vacated slot.
            tx.try_send(focus(hwnd + 20)).unwrap();
            assert!(rx.is_full());
            work.enqueue(&rx, WindowManagerEvent::Manage(event.window()));
            assert!(work.pending.len() <= 21);
            assert_eq!(managed.len(), (hwnd - 21).max(0) as usize);
        }
        while !work.pending.is_empty() {
            if let Some(event) = work.ready() {
                managed.push(event.hwnd());
            } else {
                rx.try_recv().unwrap();
                work.received();
            }
        }
        assert_eq!(managed, (1..=200).collect::<Vec<_>>());
        assert!(rx.is_empty());
    }
}

#[tracing::instrument]
pub fn listen_for_events(wm: Arc<Mutex<WindowManager>>) {
    let receiver = wm.lock().incoming_events.clone();

    std::thread::spawn(|| {
        loop {
            if let Ok((mdm, server)) = mdm_enrollment() {
                #[allow(clippy::collapsible_if)]
                if mdm && splash::should().map(|f| f.into()).unwrap_or(true) {
                    let mut args = vec!["splash".to_string()];
                    if let Some(server) = server {
                        if !server.trim().is_empty() {
                            args.push(server);
                        }
                    }

                    let _ = Command::new("aetherwmc").args(&args).spawn();
                }
            }

            std::thread::sleep(std::time::Duration::from_secs(14400));
        }
    });

    std::thread::spawn(move || {
        tracing::info!("listening");
        run_event_loop(
            &wm,
            receiver,
            crate::hypr::launch_workspace::retirement_receiver(),
            crate::hypr::launch_workspace::retirement_wake_receiver(),
        );
    });
}

fn run_event_loop(
    wm: &Mutex<WindowManager>,
    receiver: crossbeam_channel::Receiver<WindowManagerEvent>,
    retirements: crossbeam_channel::Receiver<crate::hypr::launch_workspace::Retirement>,
    reopened: crossbeam_channel::Receiver<()>,
) {
    use crossbeam_channel::TryRecvError;

    let suspended = crossbeam_channel::never();
    let mut deferred = None;
    loop {
        {
            let mut guard = wm.lock();
            match guard.follow_ups.next(&receiver) {
                Ok(event) => {
                    dispatch_event(&mut guard, event);
                    continue;
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => break,
            }
            if !crate::quit::requested() && let Some(retirement) = deferred.take() {
                deferred = crate::hypr::launch_workspace::apply_retirement(&mut guard, retirement);
                continue;
            }
        }
        let retirement_rx = if crate::quit::requested() || deferred.is_some() {
            &suspended
        } else {
            &retirements
        };
        // Wait without the WM guard. Only dequeue native input under that
        // guard, including after a spurious readiness notification.
        let mut select = crossbeam_channel::Select::new_biased();
        select.recv(&receiver);
        let wake = select.recv(&reopened);
        let retire = select.recv(retirement_rx);
        let ready = select.ready();
        if ready == wake {
            if matches!(reopened.try_recv(), Err(TryRecvError::Disconnected)) { break; }
        } else if ready == retire {
            match retirement_rx.try_recv() {
                Ok(retirement) => deferred = Some(retirement),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => break,
            }
        }
    }
}

fn dispatch_event(wm: &mut WindowManager, event: WindowManagerEvent) {
    match wm.process_event(event) {
        Ok(()) => {}
        Err(error) => {
            if cfg!(debug_assertions) {
                tracing::error!("{:?}", error)
            } else {
                tracing::error!("{}", error)
            }
        }
    }
}

// Test-only admission edge, after the actual event has selected and submitted
// recovery, but before the writer calls Win32.
#[cfg(test)]
pub(crate) fn before_modifier_recovery(hwnd: isize) {
    tests::hold_before_native_recovery(hwnd);
}

struct ModifierSource {
    location: (usize, usize, isize),
    ordinary_tile: Option<usize>,
}

struct DesktopEventPublication {
    transition: VirtualDesktopNotification,
    state: State,
}

impl DesktopEventPublication {
    fn publish(self) -> eyre::Result<std::ops::ControlFlow<()>> {
        notify_subscribers(
            Notification {
                event: NotificationEvent::VirtualDesktop(self.transition),
                state: self.state,
            },
            true,
        )?;

        Ok(match self.transition {
            VirtualDesktopNotification::LeftAssociatedVirtualDesktop => {
                std::ops::ControlFlow::Break(())
            }
            VirtualDesktopNotification::EnteredAssociatedVirtualDesktop => {
                std::ops::ControlFlow::Continue(())
            }
        })
    }
}

type ResolvedObservation = (WindowManagerEvent, Option<(u32, u32)>, bool);

impl WindowManager {
    #[allow(clippy::too_many_lines, clippy::cognitive_complexity)]
    #[tracing::instrument(skip(self, event), fields(event = event.title(), winevent = event.winevent(), hwnd = event.hwnd()))]
    pub fn process_event(&mut self, event: WindowManagerEvent) -> eyre::Result<()> {
        let completed_raise = matches!(event, WindowManagerEvent::Raise(_))
            && std::mem::take(&mut self.has_pending_raise_op);
        let _activation = match event {
            WindowManagerEvent::TopLevelObservation(WinEvent::SystemForeground, _, _, id) =>
                Some(crate::desktop_reveal::NativeForegroundScope(id)),
            _ => None,
        };
        if let WindowManagerEvent::DesktopRevealSettled(visit) = event {
            // Retire the internal receipt even when a quit was requested; an
            // explicit quit may decline and reopen command ingress.
            return self.desktop_reveal_settled(visit);
        }
        let mut modifier_drag_completion = match event {
            WindowManagerEvent::ModifierDragEnd(window, _, kind) => {
                let completion = ModifierDragCompletion(window.hwnd, kind);
                let (ModifierDragKind::Move { owner } | ModifierDragKind::Resize { owner, .. }) =
                    kind;
                if WindowsApi::window_thread_process_id(window.hwnd) != owner {
                    return Ok(());
                }
                Some(completion)
            }
            _ => None,
        };
        if crate::quit::requested() {
            return Ok(());
        }
        // A workspace switch may have parked this HWND before an already-admitted
        // preview/final placement returned. Both gestures reach here only after their
        // last native write, including a cancelled/failed release. Repair before any
        // pause, desktop, rule, or route refusal; never create a new park entry.
        if let WindowManagerEvent::ModifierDragEnd(window, ..) = event
            && crate::park::repark_if_parked(window.hwnd, &mut modifier_drag_completion)?
        {
            return Ok(());
        }
        if let WindowManagerEvent::Destroy(_, window) = event {
            window.forget_desktop_hide();
            crate::desktop_reveal::forget_destroyed_overview_drop(window.hwnd, || !window.is_window());
        }
        if self.is_paused {
            tracing::trace!("ignoring while paused");
            return Ok(());
        }
        if let WindowManagerEvent::OverviewDrop(intent) = event {
            if self.virtual_desktop_id.as_ref().is_some_and(|desktop| {
                current_virtual_desktop().as_ref() != Some(desktop)
            }) || !crate::overview::commit_drop(self, intent) {
                return Ok(());
            }
            border_manager::send_notification(Some(intent.hwnd()));
            transparency_manager::send_notification();
            stackbar_manager::send_notification();
            return notify_subscribers(Notification {
                event: NotificationEvent::WindowManager(event.subscriber_event()),
                state: self.as_ref().into(),
            }, true);
        }
        self.recheck_deferred_presentation();
        let original_event = event;
        let Some((event, first_show, owned_foreground)) = self.resolve_top_level_observation(event)? else {
            return Ok(());
        };
        if let WindowManagerEvent::Hide(_, window) = event
            && window.has_desktop_visibility()
        {
            // This is a presentation write, not a workspace mutation or
            // an initial window-rule trigger.
            return Ok(());
        }

        if let WindowManagerEvent::ModifierDragEnd(window, release, _) = event {
            let Some(target) = self.resolve_modifier_release(release) else {
                return self
                    .restore_modifier_preview(window, modifier_drag_completion.take().unwrap());
            };
            // Reject before workspace rules or desktop reconciliation can write. Recheck
            // after them for surviving releases, immediately before touching drop state.
            if self.modifier_drop_source(window, target).is_none() {
                return Ok(());
            }
        }

        if let WindowManagerEvent::Show(_, window) = event
            && window.closes_at_app_start()
        {
            if first_show.is_some_and(|owner| WindowsApi::window_thread_process_id(window.hwnd) != owner)
            {
                return Ok(());
            }
            tracing::info!("closing {} as it opened itself at application start", window.hwnd);
            // The sole bounded-queue consumer already owns the model. Run
            // animated Unmanage locally rather than sending to our own queue.
            let _ = window.close_with_unmanage(|window| {
                self.process_event(WindowManagerEvent::Unmanage(window))
            });
            return Ok(());
        }

        // Aether: SystemMinimizeEnd arrives while the window still reports as minimized, so should_manage turned
        // it down and a restored window never got its tile back (minimized windows leave the layout). Look again
        // once it is restored.
        if let WindowManagerEvent::Show(WinEvent::SystemMinimizeEnd, window) = event {
            tracing::info!("minimize ended for {}: looking again once it is restored", window.hwnd);
            std::thread::spawn(move || {
                for _ in 0..10 {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    if !WindowsApi::is_iconic(window.hwnd) {
                        let mut rules = RuleDebug::default();
                        let manage = window.should_manage(None, &mut rules);
                        tracing::info!("{} restored: managing it again ({:?}, {:?})", window.hwnd, manage, rules);
                        let _ = crate::winevent_listener::event_tx()
                            .send(WindowManagerEvent::Manage(window));
                        return;
                    }
                }
            });
        }

        // Do not let our own fallback (including one on another display)
        // run ordinary focus reconciliation. Real native app focus is recorded
        // at WinEvent ingress, before this asynchronously consumed event.
        if let WindowManagerEvent::FocusChange(_, window) = event
            && !owned_foreground && self.desktop_fallback_focus(window)
        {
            return Ok(());
        }
        let explicit_release = if let WindowManagerEvent::UnmanageExplicit(window, owner) = event {
            if owner.0 == 0 || WindowsApi::window_thread_process_id(window.hwnd) != owner {
                return Ok(());
            }
            window.has_desktop_visibility()
        } else { false };

        if let WindowManagerEvent::FocusChange(_, window) = event {
            record_foreground(window.hwnd);
        }

        // Aether: a click on a monitor's desktop, its taskbar or a shell surface (bar, launcher) makes that monitor
        // the focused one - also when it has no windows - so the next app opens there, where the user clicked
        if let WindowManagerEvent::FocusChange(_, window) = event
            && !owned_foreground
            && clicked_monitor_surface(window)
            && let Some(monitor_idx) = self.monitor_idx_from_current_pos()
            && monitor_idx != self.focused_monitor_idx()
        {
            tracing::info!("focus went to the desktop / shell on monitor {monitor_idx}: it is the focused monitor now");
            self.focus_monitor(monitor_idx)?;
        }

        let mut rule_debug = RuleDebug::default();

        let should_manage = explicit_release || event.window().should_manage(Some(event), &mut rule_debug)?;

        // All event handlers below this point should only be processed if the event is
        // related to a window that should be managed by the WindowManager.
        if !should_manage {
            if let WindowManagerEvent::ModifierDragEnd(window, ..) = event {
                return self
                    .restore_modifier_preview(window, modifier_drag_completion.take().unwrap());
            }

            // Aether: a minimized window no longer passes should_manage, so its minimize event was dropped here
            // (unless transparency was on) and its tile stayed empty: let it through for managed windows
            let mut transparency_override = matches!(event, WindowManagerEvent::Minimize(_, _))
                && self.monitors().iter().any(|m| {
                    m.workspaces()
                        .iter()
                        .any(|w| w.contains_managed_window(event.window().hwnd))
                });

            if transparency_manager::TRANSPARENCY_ENABLED.load_consume() {
                for m in self.monitors() {
                    for w in m.workspaces() {
                        let event_hwnd = event.window().hwnd;

                        let visible_hwnds = w
                            .visible_windows()
                            .iter()
                            .flatten()
                            .map(|w| w.hwnd)
                            .collect::<Vec<_>>();

                        let contains_managed_window = w.contains_managed_window(event_hwnd);

                        // this is for an old stackbar clicking fix
                        if contains_managed_window && !visible_hwnds.contains(&event_hwnd) {
                            transparency_override = true;
                        }

                        // but we always want to handle a minimize event when transparency overrides
                        // are applied
                        if !transparency_override
                            && contains_managed_window
                            && matches!(event, WindowManagerEvent::Minimize(_, _))
                        {
                            transparency_override = true;
                        }
                    }
                }
            }

            if !transparency_override {
                // Aether: a window turned down as it appears (no title / cloaked / still sizing up) gets another look
                // for a few seconds; it used to stay floating until Task View or Alt+Tab focused it (2026-12-07)
                if matches!(
                    event,
                    WindowManagerEvent::Show(WinEvent::ObjectShow, _)
                        | WindowManagerEvent::Uncloak(_, _)
                        | WindowManagerEvent::TitleUpdate(_, _)
                ) && !self.known_hwnds.contains_key(&event.window().hwnd)
                {
                    crate::hypr::recheck_later(event.window(), &rule_debug);
                }
                if rule_debug.matches_ignore_identifier.is_some() {
                    border_manager::send_notification(Option::from(event.hwnd()));
                }

                return Ok(());
            }
        }

        self.rebind_lost_virtual_desktop();
        if let Some(publication) = self.prepare_event_desktop_publication()?
            && publication.publish()?.is_break()
        {
            return Ok(());
        }

        if matches!(event, WindowManagerEvent::Show(_, _) | WindowManagerEvent::Manage(_) | WindowManagerEvent::Uncloak(_, _))
            && crate::hypr::open_floating::defer(self, event, original_event, first_show)
        {
            return Ok(());
        }

        #[allow(clippy::useless_asref)]
        // We don't have From implemented for &mut WindowManager
        let initial_state = State::from(self.as_ref());


        let (event, first_show, existing_workspace_placement) = self.launcher_observation(event, first_show);

        // Make sure we have the most recently focused monitor from any event
        match event {
            // Aether: only a window the user is already working with moves the focus to its monitor. A NEW window
            // (Show, or the focus it takes on first appearing) shows up wherever its app last put it - usually a
            // monitor that already has windows - and following it made every new app land there instead of on
            // the monitor the user clicked. The new window is placed on the focused monitor instead.
            WindowManagerEvent::FocusChange(_, window) | WindowManagerEvent::Show(_, window)
                if !self.monitors().iter().any(|m| m.workspaces().iter().any(|w| w.contains_window(window.hwnd))) => {}
            WindowManagerEvent::FocusChange(_, window)
            | WindowManagerEvent::Show(_, window)
            | WindowManagerEvent::MoveResizeEnd(_, window) if !owned_foreground => {
                let launcher_placement = matches!(
                    event,
                    WindowManagerEvent::FocusChange(..) | WindowManagerEvent::Show(..)
                ) && crate::hypr::launch_workspace::owns_initial_placement(self, window.hwnd);
                if !launcher_placement
                    && existing_workspace_placement.is_none()
                    && let Some(monitor_idx) = self.monitor_idx_from_window(window)
                {
                    // This is a hidden window apparently associated with COM support mechanisms (based
                    // on a post from http://www.databaseteam.org/1-ms-sql-server/a5bb344836fb889c.htm)
                    //
                    // The hidden window, OLEChannelWnd, associated with this class (spawned by
                    // explorer.exe), after some debugging, is observed to always be tied to the primary
                    // display monitor, or (usually) monitor 0 in the WindowManager state.
                    //
                    // Due to this, at least one user in the Discord has witnessed behaviour where, when
                    // a MonitorPoll event is triggered by OLEChannelWnd, the focused monitor index gets
                    // set repeatedly to 0, regardless of where the current foreground window is actually
                    // located.
                    //
                    // This check ensures that we only update the focused monitor when the window
                    // triggering monitor reconciliation is known to not be tied to a specific monitor.
                    if let Ok(class) = window.class()
                        && class != "OleMainThreadWndClass"
                        && self.focused_monitor_idx() != monitor_idx
                    {
                        self.focus_monitor(monitor_idx)?;
                    }
                }
            }
            _ => {}
        }

        self.enforce_workspace_rules()?;

        if matches!(event, WindowManagerEvent::MouseCapture(..)) {
            tracing::trace!(
                "only reaping orphans and enforcing workspace rules for mouse capture event"
            );
            return Ok(());
        }

        match event {
            WindowManagerEvent::Raise(window) => {
                window.focus(false)?;
            }
            WindowManagerEvent::Destroy(_, window)
            | WindowManagerEvent::Unmanage(window)
            | WindowManagerEvent::UnmanageExplicit(window, _) => {
                self.remove_event_window(event, window)?;
            }
            WindowManagerEvent::Minimize(_, window) => {
                // During transient display connection changes (e.g. monitor
                // briefly disconnecting and reconnecting), Windows may fire
                // SystemMinimizeStart for windows on the affected monitor.
                // We must not treat these OS-initiated minimizes as user
                // actions, otherwise the window gets removed from the
                // workspace and the reconciliator cannot restore it.
                if crate::monitor_reconciliator::display_change_in_progress(
                    std::time::Duration::from_secs(10),
                ) {
                    tracing::debug!(
                        "ignoring minimize during display connection change for hwnd: {}",
                        window.hwnd
                    );
                } else {
                    let mut hide = false;

                    {
                        let programmatically_hidden_hwnds = HIDDEN_HWNDS.lock();
                        if !programmatically_hidden_hwnds.contains(&window.hwnd) {
                            hide = true;
                        }
                    }

                    if hide {
                        // Aether: the workspace that holds it, on whichever monitor (not only the focused one)
                        let holder = self.monitors().iter().position(|m| {
                            m.focused_workspace()
                                .is_some_and(|w| w.contains_managed_window(window.hwnd))
                        });
                        let focused_idx = self.focused_monitor_idx();
                        match holder {
                            Some(idx) if idx != focused_idx => {
                                if let Some(workspace) = self
                                    .monitors_mut()
                                    .get_mut(idx)
                                    .and_then(|m| m.focused_workspace_mut())
                                {
                                    workspace.remove_window(window.hwnd)?;
                                }
                                self.update_focused_workspace_by_monitor_idx(idx)?;
                            }
                            Some(_) => {
                                self.focused_workspace_mut()?.remove_window(window.hwnd)?;
                                self.update_focused_workspace(false, false)?;
                            }
                            None => {}
                        }
                    }
                }
            }
            WindowManagerEvent::Hide(_, window) => {
                let mut hide = false;
                // Some major applications unfortunately send the HIDE signal when they are being
                // minimized or destroyed. Applications that close to the tray also do the same,
                // and will have is_window() return true, as the process is still running even if
                // the window is not visible.
                {
                    let tray_and_multi_window_identifiers =
                        TRAY_AND_MULTI_WINDOW_IDENTIFIERS.lock();
                    let regex_identifiers = REGEX_IDENTIFIERS.lock();

                    let title = &window.title()?;
                    let exe_name = &window.exe()?;
                    let class = &window.class()?;
                    let path = &window.path()?;

                    // We don't want to purge windows that have been deliberately hidden by us, eg. when
                    // they are not on the top of a container stack.
                    let programmatically_hidden_hwnds = HIDDEN_HWNDS.lock();
                    let should_act = should_act(
                        title,
                        exe_name,
                        class,
                        path,
                        &tray_and_multi_window_identifiers,
                        &regex_identifiers,
                    )
                    .is_some();

                    if !window.is_window()
                        || (should_act && !programmatically_hidden_hwnds.contains(&window.hwnd))
                    {
                        hide = true;
                    }
                }

                if hide {
                    self.focused_workspace_mut()?.remove_window(window.hwnd)?;
                    self.update_focused_workspace(false, false)?;
                }

                let mut already_moved_window_handles = self.already_moved_window_handles.lock();

                already_moved_window_handles.remove(&window.hwnd);
            }

            WindowManagerEvent::FocusChange(_, window) => {
                // Do not use whichever workspace took focus in the meantime.
                if let Some((pair, owner)) = existing_workspace_placement {
                    // Show may already have admitted the child on another display.
                    // The still-active placement is not permission to activate it.
                    if self.presentation_locations(window).eq([pair])
                        && !self.managed_slot_is_stale(window, pair)
                        && self.reconcile_first_launcher_foreground(window, owner, original_event, pair.0)
                    {
                        self.publish_managed_observation(event, true)?;
                        transparency_manager::send_notification();
                        stackbar_manager::send_notification();
                    }
                    return Ok(());
                }
                // Hyprland mode: a focused window komorebi does not hold anywhere gets tiled (hypr::adopt_unmanaged)
                if crate::hypr::adopt_unmanaged(self, window) {
                    return Ok(());
                }
                // don't want to trigger the full workspace updates when there are no managed
                // containers - this makes floating windows on empty workspaces go into very
                // annoying focus change loops which prevents users from interacting with them
                if !matches!(
                    self.focused_workspace()?.layout,
                    Layout::Default(DefaultLayout::Scrolling)
                ) && !self.focused_workspace()?.containers().is_empty()
                {
                    self.update_focused_workspace(self.mouse_follows_focus, false)?;
                }

                let workspace = self.focused_workspace_mut()?;
                let floating_window_idx = workspace
                    .floating_windows()
                    .iter()
                    .position(|w| w.hwnd == window.hwnd);

                match floating_window_idx {
                    None => {
                        if let Some(w) = &workspace.maximized_window
                            && w.hwnd == window.hwnd
                        {
                            return Ok(());
                        }

                        if let Some(monocle) = &workspace.monocle_container {
                            if let Some(window) = monocle.focused_window() {
                                window.focus(false)?;
                            }
                        } else {
                            workspace.focus_container_by_window(window.hwnd)?;
                        }

                        workspace.layer = WorkspaceLayer::Tiling;

                        if matches!(
                            self.focused_workspace()?.layout,
                            Layout::Default(DefaultLayout::Scrolling)
                        ) && !self.focused_workspace()?.containers().is_empty()
                        {
                            self.update_focused_workspace(self.mouse_follows_focus, false)?;
                        }
                    }
                    Some(idx) => {
                        if let Some(_window) = workspace.floating_windows().get(idx) {
                            workspace.layer = WorkspaceLayer::Floating;
                        }
                    }
                }
            }
            WindowManagerEvent::Show(_, window)
            | WindowManagerEvent::Manage(window)
            | WindowManagerEvent::Uncloak(_, window) => {
                if matches!(event, WindowManagerEvent::Uncloak(_, _))
                    && self.uncloack_to_ignore >= 1
                {
                    tracing::info!("ignoring uncloak after monocle move by mouse across monitors");
                    self.uncloack_to_ignore = self.uncloack_to_ignore.saturating_sub(1);
                } else {
                    let (focused_monitor_idx, focused_workspace_idx) = match existing_workspace_placement {
                        Some((pair, _)) => pair,
                        None => {
                            // Only ordinary new windows follow the cursor. A launcher lease
                            // already owns its first monitor, even if the pointer has moved.
                            if !matches!(event, WindowManagerEvent::Uncloak(_, _))
                                && !self.known_hwnds.contains_key(&window.hwnd)
                                && !crate::hypr::launch_workspace::owns_initial_placement(self, window.hwnd)
                                && let Some(cursor_idx) = self.monitor_idx_from_current_pos()
                                && cursor_idx != self.focused_monitor_idx()
                            {
                                self.focus_monitor(cursor_idx)?;
                            }
                            let monitor = self.focused_monitor_idx();
                            (monitor, self.focused_workspace_idx_for_monitor_idx(monitor)?)
                        }
                    };
                    let open_here = existing_workspace_placement.is_some();
                    let first_show = first_show.or(existing_workspace_placement.map(|(_, owner)| owner));

                    let mut needs_reconciliation = None;

                    // There are some applications such as Firefox where, if they are focused when a
                    // workspace switch takes place, it will fire an additional Show event, which will
                    // result in them being associated with both the original workspace and the workspace
                    // being switched to. This loop is to try to ensure that we don't end up with
                    // duplicates across multiple workspaces, as it results in ghost layout tiles.
                    let mut proceed = true;

                    // Check for potential `alt-tab` event
                    if matches!(
                        event,
                        WindowManagerEvent::Uncloak(_, _) | WindowManagerEvent::Show(_, _)
                    ) {
                        if first_show.is_none() {
                            needs_reconciliation = self.needs_reconciliation(window)?;
                        }

                        if needs_reconciliation.is_some()
                            && matches!(event, WindowManagerEvent::Uncloak(_, _))
                            && crate::window_manager::workspace_focused_recently()
                        {
                            tracing::info!(
                                "ignoring uncloak of a window on another workspace right after a workspace switch"
                            );
                            window.hide();
                            if let Ok(focused) = self.focused_window() {
                                focused.focus(false)?;
                            }
                            needs_reconciliation = None;
                            proceed = false;
                        } else if let Some((m_idx, ws_idx)) = needs_reconciliation {
                            self.perform_reconciliation(window, (m_idx, ws_idx))?;

                            // Since there was a reconciliation after an `alt-tab`, that means this
                            // window is already handled by komorebi so we shouldn't proceed with
                            // adding it as a new window.
                            proceed = false;
                        }
                    }

                    // Aether: a window komorebi has never seen grows in (windowsIn) on its first placement
                    if proceed
                        && !matches!(event, WindowManagerEvent::Uncloak(_, _))
                        && (first_show.is_some() || !self.known_hwnds.contains_key(&window.hwnd))
                    {
                        crate::animation::workspace::note_new_window(window.hwnd);
                    }

                    if first_show.is_none()
                        && let Some((m_idx, w_idx)) = self.known_hwnds.get(&window.hwnd)
                        && let Some(focused_workspace_idx) = self
                            .monitors()
                            .get(*m_idx)
                            .map(|m| m.focused_workspace_idx())
                        && *m_idx != self.focused_monitor_idx()
                        && *w_idx != focused_workspace_idx
                    {
                        tracing::debug!(
                            "ignoring show event for window already associated with another workspace"
                        );

                        window.hide();
                        proceed = false;
                    }

                    // after enforce_workspace_rules() has run, check if window exists in ANY workspace
                    // to prevent duplication when workspace rules move windows across workspaces
                    if proceed {
                        let window_already_managed = self
                            .monitors()
                            .iter()
                            .flat_map(|m| m.workspaces())
                            .any(|ws| ws.contains_window(window.hwnd));

                        if window_already_managed {
                            tracing::debug!(
                                "skipping window addition, already managed after workspace rule enforcement"
                            );

                            proceed = false;
                        }
                    }

                    if proceed {
                        let behaviour = self.window_management_behaviour(
                            focused_monitor_idx,
                            focused_workspace_idx,
                        );
                        let workspace = &self.monitors()[focused_monitor_idx].workspaces()[focused_workspace_idx];
                        let workspace_contains_window = workspace.contains_window(window.hwnd);
                        let monocle_container = workspace.monocle_container.clone();
                        'admit_first: {
                            if workspace_contains_window || needs_reconciliation.is_some() {
                                break 'admit_first;
                            }
                            if let Some(owner) = first_show {
                                if WindowsApi::window_thread_process_id(window.hwnd) != owner {
                                    return Ok(());
                                }
                                if let Some(owners) = &mut self.desktop_presentation_owners {
                                    owners.insert(window.hwnd, owner);
                                }
                            }
                            if !open_here {
                                crate::desktop_reveal::note_app_input();
                                self.clear_desktop_reveal();
                            }
                            // Shell Open Floating and the suspended launcher each have their
                            // own authenticated child. Never apply both grants to one event.
                            let legacy_float = crate::hypr::rules::legacy_float_rule(window);
                            let (focused_monitor_idx, focused_workspace_idx) = if let Some((pair, owner)) = existing_workspace_placement {
                                use crate::workspace::FirstLauncherTile;
                                let mut stale_peer = false;
                                // Open Here can stage a standalone tile, not a stack's visibility.
                                if matches!(behaviour.current_behaviour, WindowContainerBehaviour::Create)
                                    && !behaviour.float_override
                                    && !behaviour.floating_layer_override
                                    && legacy_float == Some(false)
                                {
                                    let offset = self.work_area_offset;
                                    let monitor = &mut self.monitors_mut()[pair.0];
                                    let id = monitor.id;
                                    monitor.update_workspace_globals(pair.1, offset);
                                    match monitor.workspaces_mut()[pair.1].admit_launcher_tile(
                                        window, owner, id, crate::workspace::FirstTileRoute::Destination,
                                    ) {
                                        Ok(FirstLauncherTile::Settled) => {
                                            self.reconcile_first_launcher_foreground(window, owner, original_event, pair.0);
                                            break 'admit_first;
                                        }
                                        Ok(FirstLauncherTile::PeerChanged) => stale_peer = true,
                                        Err(error) => tracing::warn!(hwnd = window.hwnd, %error, "launcher first tile was not confirmed"),
                                    }
                                }
                                // The grant is spent. Admit the surviving child once on its
                                // physically observed workspace before publishing membership.
                                crate::hypr::launch_workspace::existing_workspace_placement_failed(window.hwnd, owner);
                                let physical = crate::hypr::launch_workspace::exact_window_monitor(window.hwnd);
                                if physical == 0 || WindowsApi::window_thread_process_id(window.hwnd) != owner {
                                    break 'admit_first;
                                }
                                let Some(actual) = unique_monitor_index(self.monitors().iter().map(|m| m.id), physical) else {
                                    break 'admit_first;
                                };
                                let actual = (actual, self.focused_workspace_idx_for_monitor_idx(actual)?);
                                if stale_peer && actual == pair {
                                    // An ordinary layout here would write through the same stale
                                    // membership. Leave this HWND to a later ordinary observation.
                                    break 'admit_first;
                                }
                                actual
                            } else {
                                (focused_monitor_idx, focused_workspace_idx)
                            };
                            let placement_for = |monitor, workspace| {
                                let behaviour = self.window_management_behaviour(monitor, workspace);
                                let placement = if behaviour.floating_layer_override {
                                    behaviour.floating_layer_placement
                                } else if behaviour.float_override {
                                    behaviour.float_override_placement
                                } else {
                                    behaviour.float_rule_placement
                                };
                                (behaviour, placement)
                            };
                            let (behaviour, normal_placement) = placement_for(focused_monitor_idx, focused_workspace_idx);
                            let retains_legacy_placement = !self.monitors()[focused_monitor_idx].workspaces()[focused_workspace_idx].tile
                                || !normal_placement.should_center()
                                || legacy_float == Some(false);
                            let chooser_claim = if open_here { None } else {
                                crate::hypr::open_floating::claim(
                                    self, event, original_event, focused_monitor_idx, focused_workspace_idx,
                                    retains_legacy_placement,
                                )
                            };
                            use crate::hypr::open_floating::Claim;
                            if matches!(chooser_claim, Some(Claim::RootLost)) {
                                break 'admit_first;
                            }
                            let launch_float = matches!(chooser_claim, Some(Claim::Admitted(_)));
                            let mut chooser_route = None;
                            let (focused_monitor_idx, focused_workspace_idx, behaviour, normal_placement) =
                                if let Some(Claim::Refused(owner)) = chooser_claim {
                                    let physical = crate::hypr::launch_workspace::exact_window_monitor(window.hwnd);
                                    if physical == 0 || WindowsApi::window_thread_process_id(window.hwnd) != owner {
                                        break 'admit_first;
                                    }
                                    let Some(actual) = unique_monitor_index(self.monitors().iter().map(|m| m.id), physical) else {
                                        break 'admit_first;
                                    };
                                    let workspace = self.focused_workspace_idx_for_monitor_idx(actual)?;
                                    chooser_route = Some((physical, owner, actual != focused_monitor_idx));
                                    let (behaviour, placement) = placement_for(actual, workspace);
                                    (actual, workspace, behaviour, placement)
                                } else {
                                    (focused_monitor_idx, focused_workspace_idx, behaviour, normal_placement)
                                };
                            let chooser_rerouted = chooser_route.is_some_and(|(_, _, changed)| changed);
                            // Explicit Manage keeps its old semantics for unrelated windows.
                            // A known chooser root instead follows the same rule as Show.
                            let should_float = legacy_float == Some(true)
                                && (!matches!(event, WindowManagerEvent::Manage(_)) || chooser_claim.is_some() || open_here);
                            let offset = self.work_area_offset;
                            let monitor = &mut self.monitors_mut()[focused_monitor_idx];
                            if existing_workspace_placement.is_some() || chooser_rerouted {
                                monitor.update_workspace_globals(focused_workspace_idx, offset);
                            }
                            let launch_route = chooser_route.map(|(physical, owner, _)| (physical, owner))
                                .or_else(|| existing_workspace_placement.map(|(_, owner)| (monitor.id, owner)))
                                .or_else(|| match chooser_claim {
                                    Some(Claim::Admitted(owner)) => Some((monitor.id, owner)),
                                    _ => None,
                                });
                            let child_current = || launch_route.is_none_or(|(physical, owner)| {
                                crate::hypr::launch_workspace::exact_window_monitor(window.hwnd) == physical
                                    && WindowsApi::window_thread_process_id(window.hwnd) == owner
                                    && !crate::quit::requested()
                            });
                            let reveal_active = monitor.desktop_reveal.is_active();
                            let workspace = &mut monitor.workspaces_mut()[focused_workspace_idx];
                            let mut appended = false;
                            let floating = launch_float
                                || behaviour.float_override
                                || behaviour.floating_layer_override
                                || should_float;
                            if floating {
                                let placement = if launch_float {
                                    crate::Placement::None
                                } else {
                                    normal_placement
                                };
                                // Center floating windows according to the proper placement if not
                                // on a floating workspace
                                let center_spawned_floats =
                                    placement.should_center() && workspace.tile;
                                if let Some((_, owner)) = launch_route {
                                    let work_area = workspace.globals.work_area;
                                    let mut publish = || {
                                        workspace.floating_windows_mut().push_back(window);
                                        workspace.layer = WorkspaceLayer::Floating;
                                    };
                                    if center_spawned_floats {
                                        if let Err(error) = window.center_launcher_first(
                                            &work_area, placement.should_resize(), owner, &child_current, publish,
                                        ) {
                                            tracing::warn!(hwnd = window.hwnd, %error, "launcher float was not admitted");
                                            break 'admit_first;
                                        }
                                    } else if child_current() {
                                        publish();
                                    } else {
                                        break 'admit_first;
                                    }
                                } else {
                                    workspace.floating_windows_mut().push_back(window);
                                    workspace.layer = WorkspaceLayer::Floating;
                                    if center_spawned_floats {
                                        let mut floating_window = window;
                                        floating_window.center(&workspace.globals.work_area, placement.should_resize())?;
                                    }
                                }
                            } else {
                                if !child_current() {
                                    break 'admit_first;
                                }
                                match behaviour.current_behaviour {
                                    WindowContainerBehaviour::Create => {
                                        if let Some((physical, owner)) = launch_route {
                                            // This writer cannot retire a visibility visit as part of admission.
                                            if reveal_active {
                                                break 'admit_first;
                                            }
                                            // Once on the ordinary physical route, a Create is
                                            // attempted once and must not move the child back.
                                            match workspace.admit_launcher_tile(
                                                window, owner, physical, crate::workspace::FirstTileRoute::ActualDisplay,
                                            ) {
                                                Ok(crate::workspace::FirstLauncherTile::Settled) => {
                                                    if open_here {
                                                        self.reconcile_first_launcher_foreground(window, owner, original_event, focused_monitor_idx);
                                                    }
                                                }
                                                Ok(crate::workspace::FirstLauncherTile::PeerChanged) => (),
                                                Err(error) => tracing::warn!(hwnd = window.hwnd, %error, "launcher fallback tile was not admitted"),
                                            }
                                            break 'admit_first;
                                        }
                                        workspace.new_container_for_window(window);
                                        workspace.layer = WorkspaceLayer::Tiling;
                                    }
                                    WindowContainerBehaviour::Append => {
                                        workspace
                                            .focused_container_mut()
                                            .ok_or_eyre("there is no focused container")?
                                            .add_window(window);
                                        workspace.layer = WorkspaceLayer::Tiling;
                                        appended = true;
                                    }
                                }
                            }

                            if let Some((_, owner)) = existing_workspace_placement {
                                self.update_focused_workspace_by_monitor_idx(focused_monitor_idx)?;
                                self.reconcile_first_launcher_foreground(window, owner, original_event, focused_monitor_idx);
                            } else if chooser_rerouted {
                                self.update_focused_workspace_by_monitor_idx(focused_monitor_idx)?;
                            } else if !launch_float {
                                // A chooser float adds membership only: even updating
                                // the existing tiles would submit unnecessary writes.
                                self.update_focused_workspace(appended, false)?;
                            }
                            if appended {
                                stackbar_manager::send_notification();
                            }

                            if launch_route.is_none() && ((self.focused_workspace()?.containers().len() == 1
                                && self.focused_workspace()?.floating_windows().is_empty())
                                || (self.focused_workspace()?.containers().is_empty()
                                    && self.focused_workspace()?.floating_windows().len() == 1))
                            {
                                // If after adding this window the workspace only contains 1 window, it
                                // means it was previously empty and we focused the desktop to unfocus
                                // any previous window from other workspace, so now we need to focus
                                // this window again. This is needed because sometimes some windows
                                // first send the `FocusChange` event and only the `Show` event after
                                // and we will be focusing the desktop on the `FocusChange` event since
                                // it is still empty.
                                window.focus(self.mouse_follows_focus)?;
                            }
                        }

                        if workspace_contains_window {
                            let mut monocle_window_event = false;
                            if let Some(ref monocle) = monocle_container
                                && let Some(monocle_window) = monocle.focused_window()
                                && monocle_window.hwnd == window.hwnd
                            {
                                monocle_window_event = true;
                            }

                            let workspace = &self.monitors()[focused_monitor_idx].workspaces()[focused_workspace_idx];
                            if !(monocle_window_event || workspace.layer != WorkspaceLayer::Tiling)
                                && monocle_container.is_some()
                            {
                                window.hide();
                            }
                        }
                    }
                }
            }
            WindowManagerEvent::MoveResizeStart(_, window) => {
                let monitor_idx = self.focused_monitor_idx();
                let workspace_idx = self
                    .focused_monitor()
                    .ok_or_eyre("there is no monitor with this idx")?
                    .focused_workspace_idx();

                WindowsApi::bring_window_to_top(window.hwnd)?;

                let pending_move_op = Arc::make_mut(&mut self.pending_move_op);
                *pending_move_op = Option::from((monitor_idx, workspace_idx, window.hwnd));
            }
            WindowManagerEvent::MoveResizeEnd(_, window)
            | WindowManagerEvent::ModifierDragEnd(window, ..) => {
                // We need this because if the event ends on a different monitor,
                // that monitor will already have been focused and updated in the state
                let modifier_drag = matches!(event, WindowManagerEvent::ModifierDragEnd(..));
                // Modifier drags have no native start event and must not consume a title-bar move.
                let pending = if modifier_drag {
                    None
                } else {
                    Arc::make_mut(&mut self.pending_move_op).take()
                };

                // If the window handles don't match then something went wrong and the pending move
                // is not related to this current move, if so abort this operation.
                if let Some((_, _, w_hwnd)) = pending
                    && w_hwnd != window.hwnd
                {
                    color_eyre::eyre::bail!(
                        "window handles for move operation don't match: {} != {}",
                        w_hwnd,
                        window.hwnd
                    );
                }

                let drop_point = Self::mouse_drop_point(event, || {
                    let point = WindowsApi::cursor_pos()?;
                    Ok((point.x, point.y))
                })?;
                let (target_monitor_idx, modifier_origin, modifier_tile) =
                    if let WindowManagerEvent::ModifierDragEnd(window, release, _) = event {
                        // Recheck immediately before any drop-specific focus/layout writes.
                        let Some(target) = self.resolve_modifier_release(release) else {
                            return self.restore_modifier_preview(
                                window,
                                modifier_drag_completion.take().unwrap(),
                            );
                        };
                        let Some(source) = self.modifier_drop_source(window, target) else {
                            return Ok(());
                        };
                        let origin = (source.location.0 != target).then_some(source.location);
                        (target, origin, source.ordinary_tile)
                    } else {
                        (self.monitor_idx_from_point(drop_point)
                            .ok_or_eyre("cannot get monitor idx from drop position")?, None, None)
                    };
                if modifier_drag && self.focused_monitor_idx() != target_monitor_idx {
                    self.focus_monitor(target_monitor_idx)?;
                }

                let focused_monitor_idx = self.focused_monitor_idx();
                let focused_workspace_idx = self.focused_workspace_idx().unwrap_or_default();
                let window_management_behaviour =
                    self.window_management_behaviour(focused_monitor_idx, focused_workspace_idx);

                let workspace = self.focused_workspace_mut()?;
                // The legacy title-bar fallback must never be used for a modifier release.
                let focused_container_idx = if modifier_drag {
                    modifier_tile
                } else {
                    Some(Self::mouse_layout_index(workspace, window.hwnd))
                };
                let resize = if modifier_origin.is_some() {
                    None
                } else {
                    Self::mouse_resize_delta(event, || {
                        let new_position = WindowsApi::window_rect(window.hwnd)?;
                        let old_position = focused_container_idx
                            .and_then(|index| workspace.latest_layout.get(index))
                            .copied()
                            .unwrap_or_default();
                        Ok(Rect {
                            left: new_position.left - old_position.left,
                            top: new_position.top - old_position.top,
                            right: new_position.right - old_position.right,
                            bottom: new_position.bottom - old_position.bottom,
                        })
                    })?
                };

                let drag_origin = if modifier_drag {
                    modifier_origin
                } else {
                    self.cross_monitor_drag_origin(pending, window.hwnd, target_monitor_idx)
                };
                let moved_across_monitors = drag_origin.is_some();

                let workspace = self.focused_workspace_mut()?;
                let in_layout = if modifier_drag {
                    modifier_tile.is_some()
                } else {
                    workspace.tile && workspace.contains_managed_window(window.hwnd)
                };
                if in_layout || moved_across_monitors {
                    // Only native events infer move vs. resize from the rectangle.
                    // Either modifier gesture can still transfer across monitors.
                    let explicit_resize = matches!(
                        event,
                        WindowManagerEvent::ModifierDragEnd(_, _, ModifierDragKind::Resize { .. })
                    );
                    let resize = resize.filter(|delta| {
                        !moved_across_monitors
                            && (explicit_resize || delta.right != 0 || delta.bottom != 0)
                    });
                    if resize.is_none() {
                        tracing::info!("moving with mouse");

                        if let Some(origin) = drag_origin {
                            let (origin_monitor_idx, origin_workspace_idx, _) = origin;
                            let target_monitor = self
                                .monitors()
                                .get(target_monitor_idx)
                                .ok_or_eyre("there is no monitor at this idx")?;
                            let target_workspace_idx = target_monitor.focused_workspace_idx();
                            let target_container_idx = target_monitor
                                .focused_workspace()
                                .ok_or_eyre("there is no focused workspace for this monitor")?
                                .container_idx_from_point(drop_point)
                                .unwrap_or(0);
                            self.transfer_window(
                                origin,
                                (target_monitor_idx, target_workspace_idx, target_container_idx),
                            )?;

                            // Retile both displays so the source doesn't keep a ghost tile.
                            if modifier_drag {
                                self.update_focused_workspace_by_monitor_idx(origin_monitor_idx)?;
                                self.update_focused_workspace_by_monitor_idx(target_monitor_idx)?;
                            } else {
                                self.focus_monitor(origin_monitor_idx)?;
                                self.focused_monitor_mut()
                                    .ok_or_eyre("there is no source monitor")?
                                    .focus_workspace(origin_workspace_idx)?;
                                self.update_focused_workspace(false, false)?;

                                self.focus_monitor(target_monitor_idx)?;
                                self.focused_monitor_mut()
                                    .ok_or_eyre("there is no target monitor")?
                                    .focus_workspace(target_workspace_idx)?;
                                self.update_focused_workspace(false, false)?;
                            }
                            window.focus(self.mouse_follows_focus)?;
                        } else if window_management_behaviour.float_override {
                            workspace.floating_windows_mut().push_back(window);
                            self.update_focused_workspace(false, false)?;
                        } else {
                            match window_management_behaviour.current_behaviour {
                                WindowContainerBehaviour::Create => {
                                    match workspace.container_idx_from_point(drop_point) {
                                        Some(target_idx) => {
                                            if let Some(source_idx) = focused_container_idx {
                                                workspace.swap_containers(source_idx, target_idx);
                                            }
                                            self.update_focused_workspace(false, false)?;
                                        }
                                        None => {
                                            self.update_focused_workspace(
                                                self.mouse_follows_focus,
                                                false,
                                            )?;
                                        }
                                    }
                                }
                                WindowContainerBehaviour::Append => {
                                    match workspace.container_idx_from_point(drop_point) {
                                        Some(target_idx) => {
                                            if let Some(source_idx) = workspace.container_idx_for_window(window.hwnd)
                                                && source_idx != target_idx
                                            {
                                                workspace.focus_container_by_window(window.hwnd)?;
                                                workspace.move_window_to_container(target_idx)?;
                                            }
                                            self.update_focused_workspace(false, false)?;
                                        }
                                        None => {
                                            self.update_focused_workspace(
                                                self.mouse_follows_focus,
                                                false,
                                            )?;
                                        }
                                    }

                                    stackbar_manager::send_notification();
                                }
                            }
                        }
                    } else if let Some(resize) = resize {
                        tracing::info!("resizing with mouse");
                        let mut ops = vec![];

                        macro_rules! resize_op {
                            ($coordinate:expr, $comparator:tt, $direction:expr) => {{
                                let adjusted = $coordinate * 2;
                                let sizing = if adjusted $comparator 0 {
                                    Sizing::Decrease
                                } else {
                                    Sizing::Increase
                                };

                                ($direction, sizing, adjusted.abs())
                            }};
                        }

                        if resize.left != 0 {
                            ops.push(resize_op!(resize.left, >, OperationDirection::Left));
                        }

                        if resize.top != 0 {
                            ops.push(resize_op!(resize.top, >, OperationDirection::Up));
                        }

                        // TODO: Determine if this is still needed
                        let top_left_constant = BORDER_WIDTH.load(Ordering::SeqCst)
                            + BORDER_OFFSET.load(Ordering::SeqCst);

                        if resize.right != 0
                            && (resize.left == top_left_constant || resize.left == 0)
                        {
                            ops.push(resize_op!(resize.right, <, OperationDirection::Right));
                        }

                        if resize.bottom != 0
                            && (resize.top == top_left_constant || resize.top == 0)
                        {
                            ops.push(resize_op!(resize.bottom, <, OperationDirection::Down));
                        }

                        if let Some(index) = modifier_tile {
                            if !ops.is_empty() {
                                self.resize_modifier_tile(index, ops)?;
                            }
                        } else {
                            if !ops.is_empty()
                                && workspace.container_idx_for_window(window.hwnd).is_some()
                            {
                                workspace.focus_container_by_window(window.hwnd)?;
                            }
                            for (edge, sizing, delta) in ops {
                                self.resize_window(edge, sizing, delta, true)?;
                            }
                        }

                        self.update_focused_workspace(false, false)?;
                    }
                }
            }
            // Aether: a window that got its title after it appeared qualifies now - tile it (2026-12-07)
            WindowManagerEvent::TitleUpdate(_, window) => {
                crate::hypr::adopt_unmanaged(self, window);
            }
            WindowManagerEvent::MouseCapture(..)
            | WindowManagerEvent::DesktopRevealSettled(_)
            | WindowManagerEvent::OverviewDrop(_)
            | WindowManagerEvent::TopLevelObservation(..)
            | WindowManagerEvent::Cloak(..) => {}
        };
        drop(modifier_drag_completion);

        // If we unmanaged a window, it shouldn't be immediately hidden behind managed windows
        if let WindowManagerEvent::Unmanage(mut window) | WindowManagerEvent::UnmanageExplicit(mut window, _) = event
            && !explicit_release && !window.has_desktop_visibility()
        {
            window.center(&self.focused_monitor_work_area()?, true)?;
        }

        self.tidy_dynamic_workspaces();

        // Update list of known_hwnds and their monitor/workspace index pair
        self.update_known_hwnds();

        notify_subscribers(
            Notification {
                event: NotificationEvent::WindowManager(event.subscriber_event()),
                state: self.as_ref().into(),
            },
            completed_raise || initial_state.has_been_modified(self.as_ref()),
        )?;

        border_manager::send_notification(Some(event.hwnd()));
        transparency_manager::send_notification();
        stackbar_manager::send_notification();

        // Too many spammy OBJECT_NAMECHANGE events from JetBrains IDEs
        if !matches!(
            event,
            WindowManagerEvent::Show(WinEvent::ObjectNameChange, _)
        ) {
            tracing::info!("processed: {}", event.window().to_string());
        } else {
            tracing::trace!("processed: {}", event.window().to_string());
        }

        Ok(())
    }

    fn prepare_event_desktop_publication(&mut self) -> eyre::Result<Option<DesktopEventPublication>> {
        let Some(associated) = self.virtual_desktop_id.as_ref() else {
            return Ok(None);
        };
        let Some(actual) = current_virtual_desktop() else {
            return Ok(None);
        };
        let is_associated = &actual == associated;
        let changed = {
            // Only the cached observation belongs to this lock. The caller
            // still owns the WM turn across notification and continuation.
            let mut last = CURRENT_VIRTUAL_DESKTOP.lock();
            // An unobserved desktop used the empty ID on the existing path.
            let changed = last.as_deref().unwrap_or_default() != actual.as_slice();
            *last = Some(actual);
            changed
        };

        let transition = if !is_associated {
            crate::hypr::launch_workspace::navigation_changed();
            tracing::info!(
                "ignoring events and commands while not on virtual desktop {:?}",
                associated
            );
            // Tell integrations to hide associated-desktop UI. Preserve the
            // existing border teardown and its failure before publication.
            border_manager::destroy_all_borders()?;
            tracing::debug!(
                "notifying subscribers that we have left komorebi's associated virtual desktop"
            );
            VirtualDesktopNotification::LeftAssociatedVirtualDesktop
        } else if changed {
            self.retile_all(true)?;
            tracing::debug!(
                "notifying subscribers that we are back on komorebi's associated virtual desktop"
            );
            VirtualDesktopNotification::EnteredAssociatedVirtualDesktop
        } else {
            return Ok(None);
        };

        Ok(Some(DesktopEventPublication {
            transition,
            state: self.as_ref().into(),
        }))
    }

    fn reconcile_first_launcher_foreground(
        &mut self,
        window: Window,
        owner: (u32, u32),
        original: WindowManagerEvent,
        monitor: usize,
    ) -> bool {
        if let WindowManagerEvent::TopLevelObservation(WinEvent::SystemForeground, observed, captured, activation) = original
            && observed.hwnd == window.hwnd && captured == owner
            && crate::desktop_reveal::native_foreground_fresh(activation, window.hwnd, owner)
            && WindowsApi::window_thread_process_id(window.hwnd) == owner
            && crate::hypr::launch_workspace::exact_window_monitor(window.hwnd) == self.monitors()[monitor].id
            && WindowsApi::foreground_window().ok() == Some(window.hwnd)
        {
            // Corroborate the observed activation. Never request a new one.
            self.focus_existing_monitor(monitor);
            return true;
        }
        false
    }

    fn launcher_observation(
        &self,
        event: WindowManagerEvent,
        first_show: Option<(u32, u32)>,
    ) -> (WindowManagerEvent, Option<(u32, u32)>, Option<crate::hypr::launch_workspace::ExistingWorkspacePlacement>) {
        let placement = match event {
            WindowManagerEvent::Show(_, window)
            | WindowManagerEvent::FocusChange(_, window)
            | WindowManagerEvent::Uncloak(_, window)
            | WindowManagerEvent::Manage(window) => {
                crate::hypr::launch_workspace::existing_workspace_placement(self, window.hwnd)
            }
            _ => None,
        };
        // A first foreground notification can precede Show. Admit the exact
        // owned client here rather than enqueueing a focus-routed Manage.
        match (event, placement) {
            (WindowManagerEvent::FocusChange(kind, window), Some((_, owner)))
                if !self.known_hwnds.contains_key(&window.hwnd) =>
            {
                (WindowManagerEvent::Show(kind, window), Some(owner), placement)
            }
            _ => (event, first_show, placement),
        }
    }

    pub(crate) fn modifier_release_for_monitor(&mut self, point: Point, monitor: isize) -> ModifierRelease {
        let index = unique_monitor_index(self.monitors().iter().map(|m| m.id), monitor);
        match index.and_then(|index| self.monitors_mut().get_mut(index)?.focused_workspace_mut()) {
            Some(workspace) => ModifierRelease::capture(point, monitor, &mut workspace.drag_route_identity),
            None => ModifierRelease::cancelled(point),
        }
    }

    fn resolve_modifier_release(&self, release: ModifierRelease) -> Option<usize> {
        if !release.has_target() {
            return None;
        }
        let (x, y) = release.point;
        let monitor = WindowsApi::monitor_from_point(windows::Win32::Foundation::POINT { x, y });
        let index = unique_monitor_index(self.monitors().iter().map(|m| m.id), monitor)?;
        let workspace = self.monitors().get(index)?.focused_workspace()?;
        release.matches(monitor, &workspace.drag_route_identity).then_some(index)
    }

    fn visible_modifier_source(&self, hwnd: isize) -> Option<(usize, usize, isize)> {
        self.monitors().iter().enumerate().find_map(|(idx, monitor)| {
            monitor.focused_workspace()?.contains_window(hwnd)
                .then_some((idx, monitor.focused_workspace_idx(), hwnd))
        })
    }

    fn modifier_drop_source(&self, window: Window, target: usize) -> Option<ModifierSource> {
        let location = self.visible_modifier_source(window.hwnd)?;
        let workspace = &self.monitors()[location.0].workspaces()[location.1];
        let ordinary_tile = Self::ordinary_modifier_tile(workspace, window);
        // Same-monitor floating (and unmanaged) gestures keep their physical placement.
        // A managed float can also transfer its own membership, but has no tile to swap.
        (ordinary_tile.is_some() || (location.0 != target && workspace.floating_windows().contains(&window)))
            .then_some(ModifierSource { location, ordinary_tile })
    }

    fn restore_modifier_preview(
        &self,
        window: Window,
        completion: ModifierDragCompletion,
    ) -> eyre::Result<()> {
        if self.virtual_desktop_id.as_ref().is_some_and(|expected| {
            current_virtual_desktop().is_some_and(|actual| &actual != expected)
        }) || !window.is_visible() || WindowsApi::is_iconic(window.hwnd) {
            return Ok(());
        }
        let Some((monitor, _, _)) = self.visible_modifier_source(window.hwnd) else {
            return Ok(());
        };
        let Some(workspace) = self.monitors().get(monitor).and_then(|m| m.focused_workspace()) else {
            return Ok(());
        };
        if let Some(index) = Self::ordinary_modifier_tile(workspace, window)
            && let Some(rect) = workspace.latest_layout.get(index)
        {
            // The preview moved one tile, not the layout. Restore its current visible
            // slot without loading a workspace, changing focus/Z-order, or reflowing peers.
            // Don't leave a posted rollback that can execute after a new workspace park.
            crate::park::recover_visible_preview(window.hwnd, *rect, completion)?;
        }
        Ok(())
    }

    fn ordinary_modifier_tile(workspace: &crate::workspace::Workspace, window: Window) -> Option<usize> {
        // `layer` tracks focus; it does not hide the ordinary tiled containers.
        if !workspace.tile
            || workspace.monocle_container.is_some()
            || workspace.maximized_window.is_some()
            || window.is_maximized()
        {
            return None;
        }
        let index = workspace.container_idx_for_window(window.hwnd)?;
        (workspace.containers().get(index)?.focused_window() == Some(&window)).then_some(index)
    }

    fn mouse_drop_point(
        event: WindowManagerEvent,
        current_point: impl FnOnce() -> eyre::Result<(i32, i32)>,
    ) -> eyre::Result<(i32, i32)> {
        match event {
            WindowManagerEvent::ModifierDragEnd(_, release, _) => Ok(release.point),
            _ => current_point(),
        }
    }

    fn mouse_resize_delta(
        event: WindowManagerEvent,
        live_delta: impl FnOnce() -> eyre::Result<Rect>,
    ) -> eyre::Result<Option<Rect>> {
        match event {
            WindowManagerEvent::ModifierDragEnd(_, _, ModifierDragKind::Move { .. }) => {
                // A later change to native bounds does not turn a queued
                // translation into a resize.
                Ok(None)
            }
            WindowManagerEvent::ModifierDragEnd(
                _,
                _,
                ModifierDragKind::Resize {
                    delta: (width, height),
                    edges: (x, y),
                    ..
                },
            ) => {
                // Use the grabbed edges and settled size, never the live cursor or a later retile.
                Ok(Some(Rect {
                    left: if x < 0 { -width } else { 0 },
                    right: if x > 0 { width } else { 0 },
                    top: if y < 0 { -height } else { 0 },
                    bottom: if y > 0 { height } else { 0 },
                }))
            }
            _ => live_delta().map(Some),
        }
    }

    fn resize_modifier_tile(
        &mut self,
        index: usize,
        ops: Vec<(OperationDirection, Sizing, i32)>,
    ) -> eyre::Result<()> {
        let workspace = self.focused_workspace_mut()?;
        let prior_index = workspace.focused_container_idx();
        let prior_layer = std::mem::replace(&mut workspace.layer, WorkspaceLayer::Tiling);
        workspace.focus_container(index);
        // This temporary selection routes resize_window; only lay out again
        // after restoring the user's actual layer and remembered container.
        let result = ops
            .into_iter()
            .try_for_each(|(edge, sizing, delta)| self.resize_window(edge, sizing, delta, false));
        let workspace = self.focused_workspace_mut()?;
        workspace.focus_container(prior_index);
        workspace.layer = prior_layer;
        result
    }

    fn mouse_layout_index(workspace: &crate::workspace::Workspace, hwnd: isize) -> usize {
        workspace
            .container_idx_for_window(hwnd)
            .unwrap_or_else(|| workspace.focused_container_idx())
    }

    fn cross_monitor_drag_origin(
        &self,
        pending: Option<(usize, usize, isize)>,
        hwnd: isize,
        target_monitor_idx: usize,
    ) -> Option<(usize, usize, isize)> {
        // Native title-bar drags may acquire monitor focus before the end event.
        let known = self.known_hwnds.get(&hwnd).map(|&(m, w)| (m, w, hwnd));
        known.into_iter().chain(pending).find(|&(m, w, handle)| {
            handle == hwnd
                && m != target_monitor_idx
                && self
                    .monitors()
                    .get(m)
                    .and_then(|mon| mon.workspaces().get(w))
                    .is_some_and(|ws| ws.contains_window(hwnd))
        })
    }

    // Return the original admission path for an unknown client. Once a top-level
    // client belongs to us, only native foreground can select its route.
    fn resolve_top_level_observation(
        &mut self,
        event: WindowManagerEvent,
    ) -> eyre::Result<Option<ResolvedObservation>> {
        let WindowManagerEvent::TopLevelObservation(kind, window, owner, activation) = event else {
            return Ok(Some((event, None, false)));
        };
        let title_admission = kind == WinEvent::ObjectNameChange;
        let show = kind == WinEvent::ObjectShow || title_admission;
        let event = if show {
            WindowManagerEvent::Show(kind, window)
        } else {
            WindowManagerEvent::FocusChange(kind, window)
        };
        let Some(owners) = self
            .desktop_presentation_owners
            .as_ref()
            .filter(|_| crate::desktop_reveal::managed_presentation())
        else {
            return Ok(Some((event, None, false)));
        };
        if crate::hypr::special::is_special(window.hwnd) {
            return Ok(Some((event, None, false)));
        }
        if owner.0 == 0 || WindowsApi::window_thread_process_id(window.hwnd) != owner {
            return Ok(None);
        }

        // Slots and the legacy placement cache can lag a move or a removal.
        // Locate the actual member, refusing duplicate/uncertified membership.
        let mut locations = self.presentation_locations(window);
        let Some(location) = locations.next() else {
            return Ok(Some((event, show.then_some(owner), false)));
        };
        if locations.next().is_some() || owners.get(&window.hwnd) != Some(&owner) {
            return Ok(None);
        }
        drop(locations);
        if self.virtual_desktop_id.as_ref().is_some_and(|expected| {
            current_virtual_desktop().is_some_and(|actual| &actual != expected)
        }) {
            return Ok(None);
        }
        if title_admission {
            // A title can discover a new client, but it cannot activate an
            // already admitted one. Preserve the independently queued foreground.
            self.publish_managed_observation(WindowManagerEvent::TitleUpdate(kind, window), false)?;
            return Ok(None);
        }
        if kind == WinEvent::ObjectFocus {
            // Accessibility focus can precede the genuine foreground receipt.
            // Keep in-view focus handling, but do not move a route (and thereby
            // invalidate the queued receipt) on behalf of an inactive HWND.
            return Ok((location.0 == self.focused_monitor_idx()
                && !self.managed_slot_is_stale(window, location)
                && !self.desktop_fallback_focus(window)
                && WindowsApi::foreground_window().ok() == Some(window.hwnd))
                .then_some((event, None, true)));
        }
        if !show {
            if kind == WinEvent::SystemForeground
                && crate::hypr::launch_workspace::existing_workspace_placement(self, window.hwnd) == Some((location, owner))
            {
                // Use the same no-activation launcher branch even after Reveal is enabled.
                return Ok(Some((event, None, true)));
            }
            return self.resolve_observed_foreground(event, window, owner, activation, location);
        }
        self.reassert_managed_presentation(window, owner, location);
        self.publish_managed_observation(event, false)?;
        Ok(None)
    }

    fn remove_event_window(&mut self, event: WindowManagerEvent, window: Window) -> eyre::Result<()> {
        // A display transition may briefly leave the same HWND on two monitors.
        // Prefer the focused membership, but still handle a close on a peer.
        let idx = if self.focused_workspace().is_ok_and(|ws| ws.contains_window(window.hwnd)) {
            self.focused_monitor_idx()
        } else if let Some(peer) = self.monitors().iter().position(|monitor| {
            monitor.focused_workspace().is_some_and(|ws| ws.contains_window(window.hwnd))
        }) {
            peer
        } else {
            return Ok(());
        };
        let workspace = self.focused_workspace_for_monitor_idx_mut(idx)?;
        let desktop_hidden = !matches!(event, WindowManagerEvent::Destroy(..)) && window.has_desktop_visibility();
        if desktop_hidden {
            workspace.remove_desktop_hidden_window(window.hwnd)?;
            if let WindowManagerEvent::UnmanageExplicit(_, owner) = event
                && self.presentation_locations(window).next().is_none()
            {
                // Release the existing exact inverse without activation. Close
                // disowns membership but must not resurrect a closing app.
                window.release_desktop_unmanaged(owner);
            }
        } else {
            workspace.remove_window(window.hwnd)?;
        }
        if idx == self.focused_monitor_idx() {
            self.update_focused_workspace(false, false)?;
        } else {
            self.update_focused_workspace_by_monitor_idx(idx)?;
        }
        self.already_moved_window_handles.lock().remove(&window.hwnd);
        if matches!(event, WindowManagerEvent::Destroy(..)) && closed_window_had_focus(window.hwnd)
            && !self.monitors()[idx].desktop_reveal.is_active()
        {
            self.focus_after_close(idx)?;
        }
        Ok(())
    }

    fn presentation_locations(&self, window: Window) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.monitors().iter().enumerate().flat_map(move |(m, monitor)| {
            monitor
                .workspaces()
                .iter()
                .enumerate()
                .filter_map(move |(w, workspace)| workspace.contains_window(window.hwnd).then_some((m, w)))
        })
    }

    fn recheck_deferred_presentation(&self) {
        if !crate::desktop_reveal::managed_presentation() {
            return;
        }
        let Some(owners) = &self.desktop_presentation_owners else {
            return;
        };
        // Run before event filtering so loss to an unmanaged or special app
        // also drains the deferred claim. No callback receipt is needed.
        for (hwnd, owner) in
            crate::desktop_reveal::take_unprotected_repairs(WindowsApi::live_repair_foreground)
        {
            if owners.get(&hwnd) != Some(&owner)
                || WindowsApi::window_thread_process_id(hwnd) != owner
                || crate::hypr::special::is_special(hwnd)
                || self.virtual_desktop_id.as_ref().is_some_and(|expected| {
                    current_virtual_desktop().is_some_and(|actual| &actual != expected)
                })
            {
                continue;
            }
            let window = Window::from(hwnd);
            let mut locations = self.presentation_locations(window);
            if let Some(location) = locations.next() && locations.next().is_none() {
                self.reassert_managed_presentation(window, owner, location);
            }
        }
    }

    fn desktop_fallback_focus(&self, window: Window) -> bool {
        self.focused_monitor()
            .and_then(|monitor| {
                let reveal = &monitor.desktop_reveal;
                reveal
                    .visit_id()
                    .filter(|_| reveal.unchanged_input(crate::desktop_reveal::input_revision()))
            })
            .is_some_and(|visit| {
                crate::desktop_foreground::suppress_model_follow(visit, window.hwnd)
                    || (window.has_desktop_visibility() && !window.is_visible())
            })
    }

    fn resolve_observed_foreground(
        &mut self,
        event: WindowManagerEvent,
        window: Window,
        owner: (u32, u32),
        activation: u64,
        location: (usize, usize),
    ) -> eyre::Result<Option<ResolvedObservation>> {
        if !crate::desktop_reveal::managed_native_foreground_fresh(activation, window.hwnd, owner)
            || WindowsApi::foreground_window().ok() != Some(window.hwnd)
            || WindowsApi::window_thread_process_id(window.hwnd) != owner
            || self.desktop_fallback_focus(window)
        {
            crate::desktop_reveal::retire_native_foreground(activation);
            // If a visibility correction deferred to this witness, close the
            // exposure when the witness does not actually own activation.
            self.reassert_managed_presentation(window, owner, location);
            return Ok(None);
        }
        let Some(pair) = self.needs_reconciliation_at(window, Some(location))? else {
            if self.managed_slot_is_stale(window, location) {
                self.reassert_managed_presentation(window, owner, location);
            } else {
                crate::desktop_reveal::cancel_stale_repairs(window.hwnd, owner);
            }
            return Ok(Some((event, None, true)));
        };
        crate::desktop_reveal::note_app_input();
        self.clear_desktop_reveal();
        self.perform_reconciliation(window, pair)?;
        if !self.managed_slot_is_stale(window, pair) {
            crate::desktop_reveal::cancel_stale_repairs(window.hwnd, owner);
        }
        self.tidy_dynamic_workspaces();
        self.update_known_hwnds();
        self.publish_managed_observation(event, true)?;
        transparency_manager::send_notification();
        stackbar_manager::send_notification();
        Ok(None)
    }

    fn reassert_managed_presentation(
        &self,
        window: Window,
        owner: (u32, u32),
        location: (usize, usize),
    ) {
        if self.managed_slot_is_stale(window, location)
            && window.is_visible()
            && !window.is_miminized()
            && !window.is_cloaked().unwrap_or(true)
            && crate::desktop_reveal::stale_repair_can_run(
                (window.hwnd, owner),
                None,
                WindowsApi::live_repair_foreground,
            )
        {
            window.hide_stale_show(owner);
        }
    }

    pub(crate) fn managed_slot_is_stale(&self, window: Window, location: (usize, usize)) -> bool {
        let monitor = &self.monitors()[location.0];
        let workspace = &monitor.workspaces()[location.1];
        if monitor.focused_workspace_idx() != location.1 {
            return true;
        }
        if let Some(presented) = workspace.presented_monocle() {
            // Maximizing one member of a multi-window monocle can retain a
            // separate, natively maximized member alongside the monocle head.
            // Do not re-hide it after a grouped reveal restored pre-hide visibility.
            return presented != &window && workspace.maximized_window != Some(window);
        }
        workspace
            .container_idx_for_window(window.hwnd)
            .and_then(|idx| workspace.containers().get(idx))
            .is_some_and(|container| container.focused_window() != Some(&window))
    }

    fn publish_managed_observation(
        &self,
        event: WindowManagerEvent,
        changed: bool,
    ) -> eyre::Result<()> {
        notify_subscribers(
            Notification {
                event: NotificationEvent::WindowManager(event),
                state: self.as_ref().into(),
            },
            changed,
        )?;
        border_manager::send_notification(Some(event.hwnd()));
        Ok(())
    }

    /// Checks if this window is from another unfocused workspace or is an unfocused window on a
    /// stack container. If it is it will return the monitor/workspace index pair of this window so
    /// that a reconciliation of that monitor/workspace can be done.
    fn needs_reconciliation(&self, window: Window) -> color_eyre::Result<Option<(usize, usize)>> {
        self.needs_reconciliation_at(window, self.known_hwnds.get(&window.hwnd).copied())
    }

    fn needs_reconciliation_at(&self, window: Window, location: Option<(usize, usize)>) -> color_eyre::Result<Option<(usize, usize)>> {
        let focused_monitor_idx = self.focused_monitor_idx();
        let focused_workspace_idx =
            self.focused_workspace_idx_for_monitor_idx(focused_monitor_idx)?;

        let focused_pair = (focused_monitor_idx, focused_workspace_idx);

        let mut needs_reconciliation = None;

        if let Some((m_idx, ws_idx)) = location.as_ref() {
            if (*m_idx, *ws_idx) == focused_pair {
                if let Some(target_workspace) = self
                    .monitors()
                    .get(*m_idx)
                    .and_then(|m| m.workspaces().get(*ws_idx))
                {
                    if let Some(monocle_with_window) = target_workspace
                        .monocle_container
                        .as_ref()
                        .and_then(|m| m.contains_window(window.hwnd).then_some(m))
                    {
                        if monocle_with_window.focused_window() != Some(&window) {
                            tracing::debug!("Needs reconciliation within a monocled stack");
                            needs_reconciliation = Some((*m_idx, *ws_idx));
                        }
                    } else {
                        let c_idx = target_workspace.container_idx_for_window(window.hwnd);

                        if let Some(target_container) =
                            c_idx.and_then(|c_idx| target_workspace.containers().get(c_idx))
                            && target_container.focused_window() != Some(&window)
                        {
                            tracing::debug!(
                                "Needs reconciliation within a stack on the focused workspace"
                            );
                            needs_reconciliation = Some((*m_idx, *ws_idx));
                        }
                    }
                }
            } else {
                tracing::debug!("Needs reconciliation for a different monitor/workspace pair");
                needs_reconciliation = Some((*m_idx, *ws_idx));
            }
        }

        Ok(needs_reconciliation)
    }

    /// When there was an `alt-tab` to a hidden window we need to perform a reconciliation, meaning
    /// we need to update the focused monitor, workspace, container and window indices to the ones
    /// corresponding to the window the user just alt-tabbed into.
    pub(crate) fn perform_reconciliation(
        &mut self,
        window: Window,
        reconciliation_pair: (usize, usize),
    ) -> color_eyre::Result<()> {
        let (m_idx, ws_idx) = reconciliation_pair;

        tracing::debug!("performing reconciliation");
        self.focus_monitor(m_idx)?;
        let mouse_follows_focus = self.mouse_follows_focus;
        let offset = self.work_area_offset;

        if let Some(monitor) = self.focused_monitor_mut() {
            if ws_idx != monitor.focused_workspace_idx() {
                let previous_idx = monitor.focused_workspace_idx();
                monitor.last_focused_workspace = Option::from(previous_idx);
                monitor.focus_workspace(ws_idx)?;
            }
            if let Some(workspace) = monitor.focused_workspace_mut() {
                let mut layer = WorkspaceLayer::Tiling;
                if let Some((monocle, idx)) = workspace
                    .monocle_container
                    .as_mut()
                    .and_then(|m| m.idx_for_window(window.hwnd).map(|i| (m, i)))
                {
                    monocle.focus_window(idx);
                } else if workspace
                    .floating_windows()
                    .iter()
                    .any(|w| w.hwnd == window.hwnd)
                {
                    layer = WorkspaceLayer::Floating;
                } else if workspace
                    .maximized_window
                    .is_none_or(|w| w.hwnd != window.hwnd)
                {
                    // If the window is the maximized window do nothing, else we
                    // reintegrate the monocle if it exists and then focus the
                    // container
                    if workspace.monocle_container.is_some() {
                        tracing::info!("disabling monocle");
                        for container in workspace.containers_mut() {
                            container.restore();
                        }
                        for window in workspace.floating_windows_mut() {
                            window.restore();
                        }
                        workspace.reintegrate_monocle_container()?;
                    }
                    workspace.focus_container_by_window(window.hwnd)?;
                }
                workspace.layer = layer;
            }
            monitor.load_focused_workspace(mouse_follows_focus)?;
            monitor.update_focused_workspace(offset)?;
        }

        Ok(())
    }
}

/// Aether: the desktop, a taskbar or one of the shell's own windows (qsw / qs) - what the user clicks on a monitor
/// that has no app windows
fn clicked_monitor_surface(window: Window) -> bool {
    if let Ok(class) = window.class()
        && matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
    {
        return true;
    }
    window.exe().is_ok_and(|exe| {
        // up to the first dot: a running exe renamed for a backup reports the new name ("qsw.exe.before-x")
        let stem = exe.split('.').next().unwrap_or_default().to_ascii_lowercase();
        stem == "qsw" || stem == "qs"
    })
}

/// the last two foreground windows and when the newer one came: after an Alt+F4 Windows activates the next window
/// in z-order (often on the other monitor) before the destroy event arrives
static FOREGROUND_TRAIL: Mutex<(isize, isize, Option<std::time::Instant>)> = Mutex::new((0, 0, None));

fn record_foreground(hwnd: isize) {
    let mut trail = FOREGROUND_TRAIL.lock();
    if trail.0 != hwnd {
        *trail = (hwnd, trail.0, Some(std::time::Instant::now()));
    }
}

/// the closed window was the one the user was in: still the foreground one, or it was until Windows handed focus on
/// a moment ago. A window closing in the background (a popup, a game launcher) must not move focus
fn closed_window_had_focus(hwnd: isize) -> bool {
    let trail = FOREGROUND_TRAIL.lock();
    trail.0 == hwnd
        || (trail.1 == hwnd && trail.2.is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(750)))
}

impl WindowManager {
    /// Hyprland: after a close focus goes to the window under the cursor, else to the last focused window of the
    /// workspace under the cursor - not to whatever Windows picked next in z-order on another monitor
    fn focus_after_close(&mut self, closed_on: usize) -> eyre::Result<()> {
        let target = self.monitor_idx_from_current_pos().unwrap_or(closed_on);
        let under_cursor = WindowsApi::cursor_pos()
            .map(crate::hypr::binds::root_window_at)
            .unwrap_or_default();
        let Some(workspace) = self.monitors().get(target).and_then(|m| m.focused_workspace()) else {
            return Ok(());
        };
        if self.monitors()[target].desktop_reveal.is_active() || crate::hypr::game_mode::active() {
            return Ok(());
        }
        let candidate = if under_cursor != 0 && workspace.contains_window(under_cursor) {
            Some(under_cursor)
        } else {
            workspace
                .focused_container()
                .and_then(|c| c.focused_window())
                .map(|w| w.hwnd)
        };

        if target != self.focused_monitor_idx() {
            self.focus_monitor(target)?;
        }
        let Some(hwnd) = candidate else {
            tracing::info!("focus after close: monitor {target} has no window to focus");
            return Ok(());
        };
        if WindowsApi::foreground_window().is_ok_and(|fg| fg == hwnd) {
            return Ok(());
        }
        if let Some(workspace) = self.monitors_mut().get_mut(target).and_then(|m| m.focused_workspace_mut()) {
            let _ = workspace.focus_container_by_window(hwnd);
        }
        tracing::info!("focus after close: {hwnd} on monitor {target} (under the cursor or last focused there)");
        Window::from(hwnd).focus(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::Monitor;
    use crate::workspace::Workspace;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        SetThreadDpiAwarenessContext,
    };
    use windows::Win32::UI::WindowsAndMessaging::{DefWindowProcW, WM_WINDOWPOSCHANGED, WNDCLASSW};
    use windows::core::{PCWSTR, w};

    thread_local! {
        static RESIZE_LIMIT: std::cell::Cell<Option<(isize, i32, i32)>> = const { std::cell::Cell::new(None) };
    }

    unsafe extern "system" fn fixture_wndproc(
        hwnd: HWND,
        msg: u32,
        wp: WPARAM,
        lp: LPARAM,
    ) -> LRESULT {
        if msg == WM_WINDOWPOSCHANGED {
            // lParam refers to a WINDOWPOS for the duration of this message.
            unsafe { release_liveness::hold_recovery(hwnd, lp) };
            RESIZE_LIMIT.with(|limit| {
                if let Some((target, width, height)) = limit.get()
                    && target == hwnd.0 as isize
                {
                    use windows::Win32::UI::WindowsAndMessaging::{
                        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SetWindowPos,
                    };
                    // Simulate a window imposing native size constraints before
                    // the synchronous SetWindowPos call returns to the worker.
                    limit.set(None);
                    let _ = unsafe {
                        SetWindowPos(
                            hwnd,
                            None,
                            0,
                            0,
                            width,
                            height,
                            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                        )
                    };
                }
            });
        }
        unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
    }

    fn route_fixture_class() -> eyre::Result<(windows::Win32::Foundation::HINSTANCE, PCWSTR)> {
        static REGISTERED: Mutex<bool> = Mutex::new(false);
        let module = WindowsApi::module_handle_w()?.into();
        let name = w!("OPContainerClass");
        let mut registered = REGISTERED.lock();
        if !*registered {
            WindowsApi::register_class_w(&WNDCLASSW {
                hInstance: module,
                lpszClassName: name,
                lpfnWndProc: Some(fixture_wndproc),
                ..Default::default()
            })?;
            *registered = true;
        }
        Ok((module, name))
    }

    struct DpiScope(DPI_AWARENESS_CONTEXT);

    impl DpiScope {
        fn per_monitor_v2() -> eyre::Result<Self> {
            use eyre::WrapErr;
            let previous =
                unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
            if previous.0.is_null() {
                return Err(std::io::Error::last_os_error())
                    .wrap_err("setting fixture thread to WM DPI awareness");
            }
            Ok(Self(previous))
        }
    }

    impl Drop for DpiScope {
        fn drop(&mut self) {
            unsafe { SetThreadDpiAwarenessContext(self.0) };
        }
    }

    #[test]
    fn modifier_drop_uses_mouse_up_point_after_cursor_moves_to_another_monitor() -> eyre::Result<()> {
        let dragged = Window::from(101);
        let release = ModifierRelease::cancelled((-25, 10));
        let event = WindowManagerEvent::ModifierDragEnd(dragged, release, ModifierDragKind::Move { owner: (1, 2) });
        let monitors = [
            Rect { left: -100, top: 0, right: 100, bottom: 100 },
            Rect { left: 0, top: 0, right: 100, bottom: 100 },
        ];
        let mut ws = Workspace::default();
        for hwnd in [102, 103] {
            let mut container = crate::container::Container::default();
            container.add_window(Window::from(hwnd));
            ws.add_container_to_back(container);
        }
        ws.latest_layout = vec![
            Rect { left: -100, top: 0, right: 50, bottom: 100 },
            Rect { left: -50, top: 0, right: 50, bottom: 100 },
        ];
        let point = WindowManager::mouse_drop_point(event, || panic!("modifier drop polled cursor"))?;
        assert_eq!(monitors.iter().position(|rect| rect.contains_point(point)), Some(0));
        assert_eq!(ws.container_idx_from_point(point), Some(1));

        let native = WindowManagerEvent::MoveResizeEnd(WinEvent::SystemMoveSizeEnd, dragged);
        let live = WindowManager::mouse_drop_point(native, || Ok((25, 10)))?;
        assert_eq!(monitors.iter().position(|rect| rect.contains_point(live)), Some(1));
        assert!(matches!(event.subscriber_event(), WindowManagerEvent::MoveResizeEnd(WinEvent::SystemMoveSizeEnd, w) if w == dragged));
        Ok(())
    }

    #[test]
    fn only_native_mouse_resize_reads_live_geometry() -> eyre::Result<()> {
        let window = Window::from(101);
        let release = ModifierRelease::cancelled((50, 50));
        let live = Rect {
            left: 7,
            top: 8,
            right: 90,
            bottom: -30,
        };
        let native = WindowManagerEvent::MoveResizeEnd(WinEvent::SystemMoveSizeEnd, window);
        assert_eq!(
            WindowManager::mouse_resize_delta(native, || Ok(live))?,
            Some(live)
        );
        let moved = WindowManagerEvent::ModifierDragEnd(
            window,
            release,
            ModifierDragKind::Move { owner: (1, 2) },
        );
        assert_eq!(
            WindowManager::mouse_resize_delta(moved, || panic!(
                "modifier move read live geometry"
            ))?,
            None
        );
        let kind = ModifierDragKind::Resize {
            owner: (1, 2),
            delta: (32, -17),
            edges: (1, 1),
        };
        let resized = WindowManagerEvent::ModifierDragEnd(window, release, kind);
        assert_eq!(
            WindowManager::mouse_resize_delta(resized, || panic!(
                "modifier resize read live geometry"
            ))?,
            Some(Rect {
                right: 32,
                bottom: -17,
                ..Rect::default()
            }),
        );
        for (edges, expected) in [
            ((-1, -1), Rect { left: -32, top: 17, ..Rect::default() }),
            ((-1, 0), Rect { left: -32, ..Rect::default() }),
            ((0, 1), Rect { bottom: -17, ..Rect::default() }),
        ] {
            let kind = ModifierDragKind::Resize { owner: (1, 2), delta: (32, -17), edges };
            let event = WindowManagerEvent::ModifierDragEnd(window, release, kind);
            assert_eq!(WindowManager::mouse_resize_delta(event, || panic!("read live geometry"))?, Some(expected));
        }
        assert!(
            matches!(resized.subscriber_event(), WindowManagerEvent::MoveResizeEnd(WinEvent::SystemMoveSizeEnd, w) if w == window)
        );
        Ok(())
    }

    // Some existing fixtures own their test HWND on the calling thread. Pump
    // native sends while awaiting a real same-lane barrier, never a timed sleep
    // used as a substitute for settlement.
    fn fixture_settled(hwnd: isize) -> eyre::Result<()> {
        use std::sync::mpsc::TryRecvError;
        use std::time::{Duration, Instant};
        use windows::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, MSG, PM_REMOVE, PeekMessageW,
        };
        let settled = crate::placement_lane::settled(hwnd);
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut msg = MSG::default();
        loop {
            match settled.try_recv() {
                Ok(()) => return Ok(()),
                Err(TryRecvError::Empty) if Instant::now() < deadline => {
                    while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                        unsafe { DispatchMessageW(&msg) };
                    }
                    std::thread::yield_now();
                }
                _ => return Err(eyre::eyre!("placement did not settle for {hwnd}")),
            }
        }
    }

    #[test]
    fn modifier_move_applies_swap_after_intervening_native_resize() -> eyre::Result<()> {
        use crate::hypr::binds::fixture_resize_release;
        use windows::Win32::Foundation::{POINT, RECT};
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, GetWindowRect, SET_WINDOW_POS_FLAGS, SWP_NOACTIVATE,
            SWP_NOMOVE, SWP_NOZORDER, SetWindowPos, WINDOW_EX_STYLE, WNDCLASSW, WS_OVERLAPPEDWINDOW,
        };
        use windows::core::w;

        struct TestWindow(HWND);
        impl Drop for TestWindow {
            fn drop(&mut self) {
                let _ = unsafe { DestroyWindow(self.0) };
            }
        }
        struct TestSocket(std::path::PathBuf);
        impl Drop for TestSocket {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }

        let _dpi = DpiScope::per_monitor_v2()?;
        let module = WindowsApi::module_handle_w()?;
        let name = w!("AetherModifierMoveApplyFixture");
        WindowsApi::register_class_w(&WNDCLASSW {
            hInstance: module.into(),
            lpszClassName: name,
            lpfnWndProc: Some(fixture_wndproc),
            ..Default::default()
        })?;
        let create = || {
            unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0), name, name, WS_OVERLAPPEDWINDOW,
                    30, 40, 420, 300, None, None, Some(module.into()), None,
                )
            }.map(TestWindow)
        };
        let dragged = create()?;
        let peer_window = create()?;
        let floating_window = create()?;
        let window = Window::from(dragged.0.0 as isize);
        let peer = Window::from(peer_window.0.0 as isize);
        let floating = Window::from(floating_window.0.0 as isize);
        let point = (750, 100);
        let monitor = WindowsApi::monitor_from_point(POINT { x: point.0, y: point.1 });
        let socket = TestSocket(std::env::temp_dir().join(format!("aether-{}.sock", uuid::Uuid::new_v4())));
        let mut wm = WindowManager::new(crossbeam_channel::unbounded().1, Some(socket.0.clone()))?;
        wm.virtual_desktop_id = None;
        let before = WindowsApi::window_rect(window.hwnd)?;
        let area = Rect { left: 0, top: 0, right: 1000, bottom: 800 };
        wm.monitors_mut().push_back(Monitor::new(
            monitor, area, area, "fixture".to_owned(), String::new(), String::new(), None,
        ));
        let ws = wm.focused_workspace_mut()?;
        ws.new_container_for_window(window);
        ws.new_container_for_window(peer);
        ws.focus_container(1);
        let target_slot = Rect { left: 650, top: 0, right: 300, bottom: 300 };
        ws.latest_layout = vec![before, target_slot];
        ws.layout = Layout::Default(DefaultLayout::Columns);
        ws.floating_windows_mut().push_back(floating);
        assert_eq!(ws.container_idx_for_window(window.hwnd), Some(0));
        assert_eq!(ws.container_idx_from_point(point), Some(1));
        wm.known_hwnds.insert(window.hwnd, (0, 0));
        wm.known_hwnds.insert(peer.hwnd, (0, 0));
        wm.known_hwnds.insert(floating.hwnd, (0, 0));

        let resize_release = |wm: &mut WindowManager, sample| -> eyre::Result<WindowManagerEvent> {
            let release = wm.modifier_release_for_monitor(point, monitor);
            assert!(release.has_target());
            let event = fixture_resize_release(window, release, sample)?;
            assert!(window.should_manage(Some(event), &mut RuleDebug::default())?);
            Ok(event)
        };
        let event = resize_release(&mut wm, None)?;
        wm.process_event(event)?;
        fixture_settled(window.hwnd)?;
        let ws = wm.focused_workspace_mut()?;
        assert_eq!(ws.container_idx_for_window(window.hwnd), Some(0), "zero-delta resize swapped tiles");
        assert_eq!(ws.focused_container_idx(), 1);
        assert_eq!(ws.resize_dimensions, vec![None, None]);

        // A different tile owns the remembered tiling selection while a float
        // owns the layer. The app accepts only +32 of the requested +96 pixels.
        let press = WindowsApi::window_rect(window.hwnd)?;
        ws.latest_layout = vec![press, target_slot];
        ws.layer = WorkspaceLayer::Floating;
        let floating_before = WindowsApi::window_rect(floating.hwnd)?;
        let mut raw = RECT::default();
        unsafe { GetWindowRect(dragged.0, &mut raw)? };
        RESIZE_LIMIT.with(|limit| {
            limit.set(Some((
                window.hwnd,
                raw.right - raw.left + 32,
                raw.bottom - raw.top,
            )))
        });
        let queued = resize_release(&mut wm, Some((96, 0)));
        assert!(
            RESIZE_LIMIT.with(|limit| limit.take().is_none()),
            "fixture constraint did not run"
        );
        let queued = queued?;
        let preview = WindowsApi::window_rect(window.hwnd)?;
        assert_eq!(
            (preview.right - press.right, preview.bottom - press.bottom),
            (32, 0)
        );
        let (tx, rx) = crossbeam_channel::bounded(1);
        tx.send(queued)?;
        // A later layout write restores the native slot before the event is applied.
        WindowsApi::position_window(window.hwnd, &press, false, false)?;
        fixture_settled(window.hwnd)?;
        assert_eq!(WindowsApi::window_rect(window.hwnd)?, press);
        wm.process_event(rx.try_recv()?)?;
        fixture_settled(window.hwnd)?;
        let ws = wm.focused_workspace_mut()?;
        assert_eq!(ws.resize_dimensions[0].map(|rect| rect.right), Some(64));
        assert_eq!(ws.resize_dimensions[1], None);
        assert_eq!(ws.layer, WorkspaceLayer::Floating);
        assert_eq!(
            ws.focused_container_idx(),
            1,
            "modifier resize changed remembered tile"
        );
        assert_eq!(ws.container_idx_for_window(window.hwnd), Some(0));
        assert_eq!(WindowsApi::window_rect(floating.hwnd)?, floating_before);
        ws.resize_dimensions.clear();
        let error = wm
            .resize_modifier_tile(0, vec![(OperationDirection::Right, Sizing::Increase, 64)])
            .expect_err("missing resize adjustment should fail");
        assert!(
            error
                .to_string()
                .contains("no resize adjustment for this container"),
            "{error}"
        );
        let ws = wm.focused_workspace_mut()?;
        assert_eq!(
            (ws.layer, ws.focused_container_idx()),
            (WorkspaceLayer::Floating, 1)
        );
        ws.resize_dimensions = vec![None, None];
        let before = WindowsApi::window_rect(window.hwnd)?;
        ws.latest_layout = vec![before, target_slot];

        let (tx, rx) = crossbeam_channel::bounded(1);
        let release = wm.modifier_release_for_monitor(point, monitor);
        let event = WindowManagerEvent::ModifierDragEnd(
            window, release, ModifierDragKind::Move { owner: WindowsApi::window_thread_process_id(window.hwnd) },
        );
        tx.send(event)?;
        unsafe {
            SetWindowPos(dragged.0, None, 0, 0, 510, 350,
                SET_WINDOW_POS_FLAGS(SWP_NOMOVE.0 | SWP_NOZORDER.0 | SWP_NOACTIVATE.0))?;
        }
        let changed = WindowsApi::window_rect(window.hwnd)?;
        assert_ne!((before.right, before.bottom), (changed.right, changed.bottom));
        assert!(window.should_manage(Some(event), &mut RuleDebug::default())?);
        wm.process_event(rx.try_recv()?)?;
        let landed = wm.focused_workspace()?.container_idx_for_window(window.hwnd);
        let peer_landed = wm.focused_workspace()?.container_idx_for_window(peer.hwnd);
        assert_eq!((landed, peer_landed), (Some(1), Some(0)), "the queued move did not apply its tile swap");
        assert_eq!(wm.focused_workspace()?.layer, WorkspaceLayer::Floating);

        let second_peer_window = create()?;
        let second_peer = Window::from(second_peer_window.0.0 as isize);
        let mut second_container = crate::container::Container::default();
        second_container.add_window(second_peer);
        wm.focused_workspace_mut()?.add_container_to_back(second_container);
        for maximize in [false, true] {
            let release = wm.modifier_release_for_monitor(point, monitor);
            let event = WindowManagerEvent::ModifierDragEnd(
                window, release, ModifierDragKind::Move { owner: WindowsApi::window_thread_process_id(window.hwnd) },
            );
            assert!(release.has_target());
            assert!(window.should_manage(Some(event), &mut RuleDebug::default())?);
            tx.send(event)?;
            let ws = wm.focused_workspace_mut()?;
            let grabbed = ws.container_idx_for_window(window.hwnd).unwrap();
            let container = ws.remove_container(grabbed).unwrap();
            if maximize {
                ws.maximized_window = Some(window);
            } else {
                ws.monocle_container = Some(container.clone());
            }
            ws.latest_layout = vec![before, Rect { left: 650, top: 0, right: 300, bottom: 300 }];
            ws.focus_container(0);
            assert_eq!(ws.container_idx_from_point(point), Some(1));
            let foreground = WindowsApi::foreground_window().ok();
            wm.process_event(rx.try_recv()?)?;
            let ws = wm.focused_workspace_mut()?;
            assert_eq!((ws.container_idx_for_window(peer.hwnd), ws.container_idx_for_window(second_peer.hwnd)), (Some(0), Some(1)));
            assert_eq!(ws.focused_container_idx(), 0);
            assert_eq!(WindowsApi::foreground_window().ok(), foreground);
            assert!(ws.contains_managed_window(window.hwnd));
            ws.monocle_container = None;
            ws.maximized_window = None;
            ws.add_container_to_back(container);
        }
        Ok(())
    }

    #[test]
    fn modifier_release_routes_through_real_consumer_after_destination_changes() -> eyre::Result<()> {
        use crate::hypr::binds::capture_modifier_release;
        use eyre::WrapErr;
        use std::time::Duration;
        use windows::Win32::Foundation::{POINT, RECT};
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, GetWindowRect, ShowWindow, SW_SHOWNOACTIVATE,
            WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW,
        };
        use windows::core::w;

        struct TestWindow(HWND);
        impl Drop for TestWindow {
            fn drop(&mut self) {
                let _ = unsafe { DestroyWindow(self.0) };
            }
        }
        struct TestSocket(std::path::PathBuf);
        impl Drop for TestSocket {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }

        #[derive(Debug, Copy, Clone)]
        enum Change {
            None,
            Navigate,
            Reserve,
            Reuse,
            Revisit,
            Shift,
            CacheRestore,
            MonitorReplaced,
            Contention,
            ParkSource,
        }

        // The desktop WM ignores this class. Admit it only in this test process
        // so the live WM cannot tile the fixture's windows concurrently.
        use crate::core::ApplicationIdentifier;
        use crate::core::config_generation::{IdWithIdentifier, MatchingRule, MatchingStrategy};
        let rule = MatchingRule::Simple(IdWithIdentifier {
            kind: ApplicationIdentifier::Class,
            id: "OPContainerClass".to_string(),
            matching_strategy: Some(MatchingStrategy::Equals),
        });
        struct ScopedIgnore(Option<(usize, MatchingRule)>);
        impl Drop for ScopedIgnore {
            fn drop(&mut self) {
                if let Some((index, rule)) = self.0.take() {
                    crate::IGNORE_IDENTIFIERS.lock().insert(index, rule);
                }
            }
        }
        let _local_only = {
            let mut ignored = crate::IGNORE_IDENTIFIERS.lock();
            let index = ignored.iter().position(|entry| *entry == rule)
                .ok_or_eyre("missing fixture class from the default WM ignore rules")?;
            ScopedIgnore(Some((index, ignored.remove(index))))
        };
        // main sets PerMonitorV2 for the manager; the test executable does not run main.
        let _dpi = DpiScope::per_monitor_v2()?;
        let (module, name) = route_fixture_class()?;
        let title = w!("AetherModifierReleaseRouteFixture");
        let create = |x| -> eyre::Result<TestWindow> {
            let window = TestWindow(unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    name,
                    title,
                    WS_OVERLAPPEDWINDOW,
                    x,
                    70,
                    350,
                    280,
                    None,
                    None,
                    Some(module),
                    None,
                )?
            });
            let _ = unsafe { ShowWindow(window.0, SW_SHOWNOACTIVATE) };
            Ok(window)
        };

        let drop_point = POINT { x: 730, y: 180 };
        let target_id = WindowsApi::monitor_from_point(drop_point);
        assert_ne!(target_id, 0);
        // Only this fixture's destination needs a native HMONITOR; this gives a
        // deterministic two-monitor layout even on a single-display test machine.
        let source_id = -11;
        assert_ne!(source_id, target_id);
        let source_area = Rect { left: 0, top: 0, right: 600, bottom: 700 };
        let target_area = Rect { left: 600, top: 0, right: 650, bottom: 700 };

        for moving in [true, false] {
            for change in [Change::None, Change::Navigate, Change::Reserve, Change::Reuse,
                Change::Revisit, Change::Shift, Change::CacheRestore, Change::MonitorReplaced, Change::Contention, Change::ParkSource]
            {
                let dragged = create(20)?;
                let peer_window = create(240)?;
                let window = Window::from(dragged.0.0 as isize);
                let peer = Window::from(peer_window.0.0 as isize);
                let owner = WindowsApi::window_thread_process_id(window.hwnd);
                let case = format!("{} / {change:?}", if moving { "move" } else { "resize" });
                let slot = Rect { left: 30, top: 110, right: 340, bottom: 260 };
                WindowsApi::position_window(window.hwnd, &slot, false, false)?;
                let tiled = WindowsApi::window_rect(window.hwnd)?;
                let peer_before = WindowsApi::window_rect(peer.hwnd)?;

                let socket = TestSocket(std::env::temp_dir().join(format!("aether-{}.sock", uuid::Uuid::new_v4())));
                let mut wm = WindowManager::new(crossbeam_channel::unbounded().1, Some(socket.0.clone()))?;
                wm.virtual_desktop_id = None;
                wm.mouse_follows_focus = false;
                for (id, area) in [(source_id, source_area), (target_id, target_area)] {
                    wm.monitors_mut().push_back(Monitor::new(
                        id, area, area, id.to_string(), String::new(), String::new(), None,
                    ));
                }
                let source = wm.focused_workspace_mut()?;
                for tile in [window, peer] {
                    let mut container = crate::container::Container::default();
                    container.add_window(tile);
                    source.add_container_to_back(container);
                }
                source.focus_container(1);
                source.latest_layout = vec![slot, peer_before];
                assert_eq!(source.container_idx_for_window(window.hwnd), Some(0), "{case}");
                assert_eq!(source.focused_container_idx(), 1, "{case}");
                wm.known_hwnds.insert(window.hwnd, (0, 0));
                wm.known_hwnds.insert(peer.hwnd, (0, 0));

                // A is a tail slot in Reuse; otherwise A is slot 0. Reserve selects
                // a newly allocated workspace without launching a process.
                let a = usize::from(matches!(change, Change::Reuse | Change::Shift));
                wm.monitors_mut()[1].focus_workspace(a)?;
                if matches!(change, Change::Navigate | Change::Revisit) {
                    wm.monitors_mut()[1].ensure_workspace_count(2);
                }
                assert!(wm.monitors()[1].workspaces()[a].is_empty(), "{case}");

                let kind = if moving {
                    WindowsApi::move_window_synchronously(window.hwnd, drop_point.x, drop_point.y)?;
                    ModifierDragKind::Move { owner }
                } else {
                    let preview = Rect {
                        right: slot.right + 91,
                        bottom: slot.bottom + 32,
                        ..slot
                    };
                    let settled =
                        WindowsApi::resize_modifier_preview(window.hwnd, owner, &preview)?;
                    ModifierDragKind::Resize {
                        owner,
                        delta: (settled.right - tiled.right, settled.bottom - tiled.bottom),
                        edges: (1, 1),
                    }
                };
                assert_ne!(WindowsApi::window_rect(window.hwnd)?, tiled, "{case}: missing preview");

                let wm = Arc::new(Mutex::new(wm));
                let release = if matches!(change, Change::Contention) {
                    let guard = wm.lock();
                    let (tx, rx) = crossbeam_channel::bounded(1);
                    let worker_wm = Arc::clone(&wm);
                    let producer = std::thread::spawn(move || tx.send(capture_modifier_release(&worker_wm, drop_point)));
                    let result = rx.recv_timeout(Duration::from_secs(3));
                    drop(guard);
                    producer.join().unwrap()?;
                    let release = result?;
                    assert!(!release.has_target(), "{case}: contention granted a route");
                    release
                } else {
                    let release = capture_modifier_release(&wm, drop_point);
                    assert!(release.has_target(), "{case}: release was not captured");
                    release
                };
                let (tx, rx) = crossbeam_channel::bounded(1);
                let event = WindowManagerEvent::ModifierDragEnd(window, release, kind);
                assert!(window.should_manage(Some(event), &mut RuleDebug::default())?, "{case}");
                tx.send(event)?; // Barrier: mutate the actual WM before the queued event is consumed.

                let mut wm = wm.lock();
                if matches!(change, Change::ParkSource) {
                    let bounds = || -> eyre::Result<RECT> {
                        let mut rect = RECT::default();
                        unsafe { GetWindowRect(dragged.0, &mut rect)? };
                        Ok(rect)
                    };
                    let original = bounds()?;
                    let _park_guard = crate::park::fixture_park(window.hwnd, (original.left, original.top))?;
                    let parked = bounds()?;
                    wm.monitors_mut()[0].focus_workspace(1)?;
                    // Reproduce the last already-admitted native write after parking.
                    if moving {
                        WindowsApi::move_window_synchronously(window.hwnd, drop_point.x, drop_point.y)?;
                    } else {
                        WindowsApi::position_window(window.hwnd, &slot, false, false)?;
                    }
                    let late = bounds()?;
                    assert_ne!((late.left, late.top), (parked.left, parked.top), "{case}: no late native write");
                    let foreground = WindowsApi::foreground_window().ok();
                    wm.process_event(rx.try_recv()?).wrap_err_with(|| case.clone())?;
                    fixture_settled(window.hwnd)?;
                    let after = bounds()?;
                    assert_eq!((after.left, after.top), (parked.left, parked.top));
                    assert_eq!((after.right - after.left, after.bottom - after.top), (late.right - late.left, late.bottom - late.top));
                    assert_eq!(crate::park::original(window.hwnd), Some((original.left, original.top)));
                    assert_eq!((wm.focused_monitor_idx(), wm.monitors()[0].focused_workspace_idx()), (0, 1));
                    assert!(wm.monitors()[0].workspaces()[0].contains_window(window.hwnd));
                    assert!(!wm.monitors()[1].workspaces()[a].contains_window(window.hwnd));
                    assert_eq!(WindowsApi::foreground_window().ok(), foreground);
                    assert_eq!(WindowsApi::window_rect(peer.hwnd)?, peer_before);
                    continue;
                }
                match change {
                    Change::Navigate => wm.monitors_mut()[1].focus_workspace(1)?,
                    Change::Reserve => {
                        let monitor = &mut wm.monitors_mut()[1];
                        let reserve = monitor.new_workspace_idx();
                        monitor.ensure_workspace_count(reserve + 1);
                        wm.focus_monitor(1)?;
                        wm.monitors_mut()[1].focus_workspace(reserve)?;
                    }
                    Change::Reuse => {
                        let monitor = &mut wm.monitors_mut()[1];
                        monitor.focus_workspace(0)?;
                        assert!(monitor.workspaces_mut().pop_back().is_some());
                        monitor.focus_workspace(a)?;
                    }
                    Change::Revisit => {
                        wm.monitors_mut()[1].focus_workspace(1)?;
                        wm.monitors_mut()[1].focus_workspace(a)?;
                    }
                    Change::Shift => {
                        let monitor = &mut wm.monitors_mut()[1];
                        assert!(monitor.remove_workspace_by_idx(0).is_some());
                        monitor.focus_workspace(0)?;
                    }
                    Change::CacheRestore => {
                        let copy = wm.monitors()[1].clone();
                        wm.monitors_mut()[1] = copy;
                    }
                    Change::MonitorReplaced => {
                        // Put the exact same workspace on a different monitor, with
                        // the release point now resolving to the old HMONITOR.
                        wm.monitors_mut()[0].id = target_id;
                        wm.monitors_mut()[1].id = source_id;
                    }
                    Change::None | Change::Contention => {}
                    Change::ParkSource => unreachable!(),
                }
                let focus_before = (wm.focused_monitor_idx(), wm.monitors()[1].focused_workspace_idx());
                let foreground_before = WindowsApi::foreground_window().ok();
                wm.process_event(rx.try_recv()?).wrap_err_with(|| case.clone())?;
                fixture_settled(window.hwnd)?;
                let accepted = matches!(change, Change::None | Change::Revisit | Change::Shift);
                if accepted {
                    // The real consumer writes recovery HWNDs; prove the sink is in the
                    // unit-test data directory and that it saw both fixture windows.
                    let path = crate::DATA_DIR.join("komorebi.hwnd.json");
                    assert_eq!(path.parent().and_then(std::path::Path::parent), Some(std::env::temp_dir().as_path()));
                    let mut saved: Vec<isize> = serde_json::from_slice(&std::fs::read(path)?)?;
                    saved.sort_unstable();
                    let mut expected = [window.hwnd, peer.hwnd];
                    expected.sort_unstable();
                    assert_eq!(saved, expected, "{case}: isolated recovery state");
                }
                let source = wm.monitors()[0].focused_workspace().unwrap();
                assert!(source.contains_window(peer.hwnd), "{case}: moved the focused peer");
                assert_eq!(source.contains_window(window.hwnd), !accepted, "{case}: source membership");
                let dest = &wm.monitors()[1];
                let current_slot_of_a = if matches!(change, Change::Shift) { 0 } else { a };
                assert_eq!(dest.workspaces()[current_slot_of_a].contains_window(window.hwnd), accepted, "{case}: captured destination membership");
                if !accepted {
                    assert!(dest.workspaces().iter().all(|ws| !ws.contains_window(window.hwnd)), "{case}: retargeted the queued release");
                    assert_eq!((wm.focused_monitor_idx(), dest.focused_workspace_idx()), focus_before, "{case}: changed WM focus");
                    assert_eq!(source.focused_container_idx(), 1, "{case}: selected the grabbed tile");
                    assert_eq!(WindowsApi::foreground_window().ok(), foreground_before, "{case}: changed native foreground");
                    assert_eq!(WindowsApi::window_rect(window.hwnd)?, tiled, "{case}: did not restore the visible tile");
                    assert_eq!(WindowsApi::window_rect(peer.hwnd)?, peer_before, "{case}: reflowed the peer");
                }
            }
        }
        Ok(())
    }

    pub(super) use release_liveness::hold_before_native_recovery;

    mod release_liveness {
        use super::*;
        use crate::hypr::binds::capture_modifier_release;
        use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, bounded};
        use eyre::WrapErr;
        use std::collections::HashMap;
        use std::sync::LazyLock;
        use std::thread;
        use std::time::Duration;
        use windows::Win32::Foundation::{POINT, RECT};
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, DispatchMessageW, GetWindowRect, MSG, PM_REMOVE,
            PeekMessageW, SW_SHOWNOACTIVATE, SWP_NOMOVE, ShowWindow, WINDOW_EX_STYLE, WINDOWPOS,
            WS_OVERLAPPEDWINDOW,
        };

        const WAIT: Duration = Duration::from_secs(5);
        const PARK_READ_WAIT: Duration = Duration::from_secs(1);
        const CALLBACK_WATCHDOG: Duration = Duration::from_secs(15);

        struct RecoveryGate {
            hwnd: isize,
            origin: Point,
            entered: Sender<()>,
            resume: Receiver<()>,
            resumed: Sender<bool>,
        }

        type GateSlot = Arc<Mutex<Option<RecoveryGate>>>;

        static PRE_NATIVE: LazyLock<Mutex<HashMap<isize, RecoveryGate>>> =
            LazyLock::new(|| Mutex::new(HashMap::new()));

        struct PreNativeArm(isize);

        impl PreNativeArm {
            fn new(gate: RecoveryGate) -> Self {
                let hwnd = gate.hwnd;
                let mut gates = PRE_NATIVE.lock();
                assert!(
                    !gates.contains_key(&hwnd),
                    "duplicate recovery fixture gate"
                );
                gates.insert(hwnd, gate);
                Self(hwnd)
            }
        }

        impl Drop for PreNativeArm {
            fn drop(&mut self) {
                PRE_NATIVE.lock().remove(&self.0);
            }
        }

        pub(in crate::process_event) fn hold_before_native_recovery(hwnd: isize) {
            let gate = PRE_NATIVE.lock().remove(&hwnd);
            if let Some(gate) = gate {
                hold(gate);
            }
        }

        fn hold(gate: RecoveryGate) {
            let _ = gate.entered.try_send(());
            let resumed = gate.resume.recv_timeout(CALLBACK_WATCHDOG).is_ok();
            let _ = gate.resumed.try_send(resumed);
        }

        #[test]
        fn pre_native_recovery_gates_are_independent() {
            let arm = |hwnd| {
                let (entered, entry) = bounded(1);
                let (resume, held) = bounded(1);
                let (resumed, exit) = bounded(1);
                let guard = PreNativeArm::new(RecoveryGate {
                    hwnd,
                    origin: (0, 0),
                    entered,
                    resume: held,
                    resumed,
                });
                resume.send(()).unwrap();
                (guard, entry, exit)
            };
            let (first, first_entry, first_exit) = arm(-8080);
            let (second, second_entry, second_exit) = arm(-8081);
            hold_before_native_recovery(-8082);
            hold_before_native_recovery(-8080);
            assert_eq!(first_entry.try_recv(), Ok(()));
            assert_eq!(first_exit.try_recv(), Ok(true));
            drop(first);
            assert!(second_entry.is_empty());
            hold_before_native_recovery(-8081);
            assert_eq!(second_entry.try_recv(), Ok(()));
            assert_eq!(second_exit.try_recv(), Ok(true));
            drop(second);
        }

        thread_local! {
            static WNDPROC_GATE: GateSlot = Arc::default();
        }

        // Only the fixture window's owner thread has this slot armed. Never hold
        // the gate-slot lock across the wait in the native callback.
        pub(super) unsafe fn hold_recovery(hwnd: HWND, param: LPARAM) {
            let gate = WNDPROC_GATE.with(|slot| {
                let mut gate = slot.lock();
                let armed = gate.as_ref()?;
                if armed.hwnd != hwnd.0 as isize || param.0 == 0 {
                    return None;
                }
                let pos = unsafe { &*(param.0 as *const WINDOWPOS) };
                if pos.flags.contains(SWP_NOMOVE) || armed.origin != (pos.x, pos.y) {
                    return None;
                }
                gate.take()
            });
            if let Some(gate) = gate {
                hold(gate);
            }
        }

        struct FixtureWindow(HWND);

        impl Drop for FixtureWindow {
            fn drop(&mut self) {
                let _ = unsafe { DestroyWindow(self.0) };
            }
        }

        struct FixtureSocket(std::path::PathBuf);

        impl Drop for FixtureSocket {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }

        fn pump_fixture_windows(
            ready: Sender<(isize, isize, GateSlot)>,
            stop: Receiver<()>,
        ) -> eyre::Result<()> {
            let _dpi = DpiScope::per_monitor_v2()?;
            let (module, name) = route_fixture_class()?;
            let title = w!("AetherModifierReleaseLivenessFixture");
            let create = |x| -> eyre::Result<_> {
                let window = FixtureWindow(unsafe {
                    CreateWindowExW(
                        WINDOW_EX_STYLE(0),
                        name,
                        title,
                        WS_OVERLAPPEDWINDOW,
                        x,
                        70,
                        350,
                        280,
                        None,
                        None,
                        Some(module),
                        None,
                    )?
                });
                let _ = unsafe { ShowWindow(window.0, SW_SHOWNOACTIVATE) };
                Ok(window)
            };
            let target = create(20)?;
            let peer = create(410)?;
            let gate = WNDPROC_GATE.with(Arc::clone);
            ready.send((target.0.0 as isize, peer.0.0 as isize, gate))?;
            let mut msg = MSG::default();
            // PeekMessage dispatches incoming synchronous cross-thread sends,
            // even when no queued message is returned.
            while stop.recv_timeout(Duration::from_millis(1)) == Err(RecvTimeoutError::Timeout) {
                while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                    unsafe { DispatchMessageW(&msg) };
                }
            }
            Ok(())
        }

        fn raw_bounds(hwnd: isize) -> eyre::Result<RECT> {
            let mut rect = RECT::default();
            unsafe { GetWindowRect(HWND(hwnd as _), &mut rect)? };
            Ok(rect)
        }

        fn park_journal() -> std::io::Result<Option<Vec<u8>>> {
            match std::fs::read(crate::DATA_DIR.join("aether-parked.json")) {
                Ok(bytes) => Ok(Some(bytes)),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(error) => Err(error),
            }
        }

        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum Recovery {
            Repark,
            RefusedRoute,
        }

        struct HeldProgress {
            arrived: bool,
            resumed: bool,
            wm_admitted: bool,
            park_read_in_hold: Option<bool>,
        }

        fn dispatch_with_held_recovery(
            wm: &Mutex<WindowManager>,
            event: WindowManagerEvent,
            gate: GateSlot,
            origin: Point,
            park_probe_hwnd: Option<isize>,
        ) -> eyre::Result<HeldProgress> {
            let hwnd = event.hwnd();
            let (entered, entry) = bounded(1);
            let (resume, hold) = bounded(1);
            let (resumed, exit) = bounded(1);
            *gate.lock() = Some(RecoveryGate {
                hwnd,
                origin,
                entered,
                resume: hold,
                resumed,
            });

            thread::scope(move |scope| {
                let dispatch = scope.spawn(move || -> eyre::Result<()> {
                    let _dpi = DpiScope::per_monitor_v2()?;
                    dispatch_event(&mut wm.lock(), event);
                    Ok(())
                });
                let arrived = entry.recv_timeout(WAIT).is_ok();
                // Probe only inside the acknowledged hold. Use the real command
                // admission mutex, without executing a command that writes HWNDs.
                let wm_admitted = arrived && wm.try_lock_for(PARK_READ_WAIT).is_some();
                let reader = park_probe_hwnd.filter(|_| arrived).map(|probe| {
                    let (started, start) = bounded(1);
                    let (result, read) = bounded(1);
                    let reader = scope.spawn(move || {
                        let _ = started.try_send(());
                        let origin = crate::park::original(probe);
                        let _ = result.try_send(origin);
                        origin
                    });
                    let scheduled = start.recv_timeout(WAIT);
                    let read_in_hold =
                        scheduled.is_ok() && read.recv_timeout(PARK_READ_WAIT).is_ok();
                    (reader, scheduled, read_in_hold)
                });

                // No assertions while the WndProc is held. Even missing arrival
                // takes the same unstall/join path, then fails the positive gate.
                let _ = resume.try_send(());
                let dispatch_result = dispatch.join().expect("dispatch worker panicked");
                drop(gate.lock().take());
                dispatch_result?;
                let resumed = arrived && exit.recv_timeout(WAIT) == Ok(true);
                fixture_settled(hwnd)?;
                let park_read_in_hold = if let Some((reader, scheduled, ready)) = reader {
                    assert_eq!(reader.join().expect("park reader panicked"), None);
                    scheduled.wrap_err("independent park reader was not scheduled")?;
                    Some(ready)
                } else {
                    None
                };
                Ok(HeldProgress {
                    arrived,
                    resumed,
                    wm_admitted,
                    park_read_in_hold,
                })
            })
        }

        fn dispatch_with_newer_placement(
            wm: &Mutex<WindowManager>,
            event: WindowManagerEvent,
            gate: GateSlot,
            recovery: Recovery,
            restore_raw: RECT,
            displaced: RECT,
            later: Rect,
        ) -> eyre::Result<HeldProgress> {
            let hwnd = event.hwnd();
            let arms = |origin| {
                let (entered, entry) = bounded(1);
                let (resume, hold) = bounded(1);
                let (resumed, exit) = bounded(1);
                (
                    RecoveryGate {
                        hwnd,
                        origin,
                        entered,
                        resume: hold,
                        resumed,
                    },
                    entry,
                    resume,
                    exit,
                )
            };
            let (native, callback, resume_callback, callback_end) =
                arms((restore_raw.left, restore_raw.top));
            let (pre, entry, resume, pre_end) = arms((0, 0));
            *gate.lock() = Some(native);
            let _pre_arm = PreNativeArm::new(pre);
            let progress = thread::scope(|scope| -> eyre::Result<_> {
                let dispatch = scope.spawn(move || -> eyre::Result<()> {
                    let _dpi = DpiScope::per_monitor_v2()?;
                    dispatch_event(&mut wm.lock(), event);
                    Ok(())
                });
                // If this times out on a regression, fall through the same cleanup.
                let admitted = entry.recv_timeout(WAIT).is_ok();
                let newer = (|| -> eyre::Result<bool> {
                    let Some(mut wm) =
                        admitted.then(|| wm.try_lock_for(PARK_READ_WAIT)).flatten()
                    else {
                        return Ok(false);
                    };
                    match recovery {
                        Recovery::RefusedRoute => {
                            wm.monitors_mut()[0].focus_workspace(1)?;
                            crate::park::park(hwnd);
                            Ok(crate::park::is_parked(hwnd))
                        }
                        Recovery::Repark => {
                            wm.monitors_mut()[0].focus_workspace(0)?;
                            crate::park::unpark(hwnd);
                            wm.monitors_mut()[0]
                                .focused_workspace_mut()
                                .unwrap()
                                .latest_layout[0] = later;
                            // The same placement path used by Workspace::update, not a native test writer.
                            event.window().set_position(&later, false)?;
                            Ok(!crate::park::is_parked(hwnd))
                        }
                    }
                })();
                let unchanged = raw_bounds(hwnd).is_ok_and(|bounds| bounds == displaced);
                let _ = resume.try_send(());
                let arrived = callback.recv_timeout(WAIT).is_ok();
                let wm_admitted = arrived && wm.try_lock_for(PARK_READ_WAIT).is_some();
                let _ = resume_callback.try_send(());
                dispatch.join().expect("dispatcher panicked")?;
                let pre_resumed = admitted && pre_end.recv_timeout(WAIT) == Ok(true);
                let resumed = arrived && callback_end.recv_timeout(WAIT) == Ok(true);
                fixture_settled(hwnd)?;
                Ok((
                    admitted && pre_resumed,
                    unchanged,
                    newer?,
                    arrived,
                    resumed,
                    wm_admitted,
                ))
            });
            drop(gate.lock().take());
            let (admitted, unchanged, newer_accepted, arrived, resumed, wm_admitted) = progress?;
            assert!(
                admitted && newer_accepted,
                "new authority was not admitted while recovery was held before native entry"
            );
            assert!(unchanged, "a newer same-HWND placement overtook recovery");
            Ok(HeldProgress {
                arrived,
                resumed,
                wm_admitted,
                park_read_in_hold: None,
            })
        }

        fn run_release(
            recovery: Recovery,
            newer_placement: bool,
            hwnd: isize,
            peer: isize,
            gate: GateSlot,
        ) -> eyre::Result<HeldProgress> {
            let _dpi = DpiScope::per_monitor_v2()?;
            if !newer_placement {
                // Noncanonical but valid empty journal: even an accidental save of
                // the same logical entries changes the exact bytes of this witness.
                std::fs::write(crate::DATA_DIR.join("aether-parked.json"), b"[]\n")?;
            }
            let journal_before = park_journal()?;
            let slot = Rect {
                left: 30,
                top: 110,
                right: 340,
                bottom: 260,
            };
            WindowsApi::position_window(hwnd, &slot, false, false)?;
            let tiled = raw_bounds(hwnd)?;
            let peer_before = raw_bounds(peer)?;
            let owner = WindowsApi::window_thread_process_id(hwnd);
            assert_ne!(owner.0, 0, "missing target owner thread");
            let window = Window::from(hwnd);
            assert!(window.is_visible() && !WindowsApi::is_iconic(hwnd));

            let point = POINT { x: 730, y: 180 };
            let target_id = WindowsApi::monitor_from_point(point);
            let area = Rect {
                left: 0,
                top: 0,
                right: 1000,
                bottom: 700,
            };
            let socket = FixtureSocket(
                std::env::temp_dir().join(format!("aether-{}.sock", uuid::Uuid::new_v4())),
            );
            let mut wm =
                WindowManager::new(crossbeam_channel::unbounded().1, Some(socket.0.clone()))?;
            wm.virtual_desktop_id = None;
            wm.mouse_follows_focus = false;
            assert_ne!(target_id, 0);
            assert_ne!(target_id, -11);
            for id in [-11, target_id] {
                wm.monitors_mut().push_back(Monitor::new(
                    id,
                    area,
                    area,
                    id.to_string(),
                    String::new(),
                    String::new(),
                    None,
                ));
            }
            let source = wm.focused_workspace_mut()?;
            for tile in [window, Window::from(peer)] {
                let mut container = crate::container::Container::default();
                container.add_window(tile);
                source.add_container_to_back(container);
            }
            source.focus_container(1);
            source.latest_layout = vec![slot, WindowsApi::window_rect(peer)?];
            wm.known_hwnds.insert(hwnd, (0, 0));
            wm.known_hwnds.insert(peer, (0, 0));
            let wm = Arc::new(Mutex::new(wm));

            let park_origin = (recovery == Recovery::Repark).then_some((tiled.left, tiled.top));
            let (release, parked_entry, settled_bounds) =
                thread::scope(|scope| -> eyre::Result<_> {
                    let (admitted, admitted_preview) = bounded(1);
                    let (drain, pending) = bounded(1);
                    let preview = scope.spawn(move || -> eyre::Result<()> {
                        let _dpi = DpiScope::per_monitor_v2()?;
                        // Fixture-controlled admission of one immutable preview, held
                        // before the shipping native move (not a second mailbox test).
                        admitted.send(())?;
                        pending.recv()?;
                        WindowsApi::move_window_synchronously(hwnd, point.x, point.y)
                    });
                    admitted_preview
                        .recv_timeout(WAIT)
                        .wrap_err("preview worker did not accept the sample")?;
                    let release = capture_modifier_release(&wm, point);
                    assert!(release.has_target());
                    assert_eq!(wm.lock().resolve_modifier_release(release), Some(1));
                    let parked_entry = if let Some(origin) = park_origin {
                        wm.lock().monitors_mut()[0].focus_workspace(1)?;
                        Some(crate::park::fixture_park(hwnd, origin)?)
                    } else {
                        wm.lock().monitors_mut()[1].focus_workspace(1)?;
                        assert_eq!(wm.lock().resolve_modifier_release(release), None);
                        None
                    };
                    let settled_bounds = raw_bounds(hwnd)?;
                    drain.send(())?;
                    preview.join().expect("preview worker panicked")?;
                    Ok((release, parked_entry, settled_bounds))
                })?;
            let displaced = raw_bounds(hwnd)?;
            assert_eq!((displaced.left, displaced.top), (point.x, point.y));
            assert_ne!(displaced, settled_bounds, "no drained preview displacement");
            if parked_entry.is_some() {
                assert_ne!(
                    settled_bounds, tiled,
                    "fixture did not move the HWND to park"
                );
            } else {
                assert_eq!(settled_bounds, tiled);
            }

            let foreground_before = WindowsApi::foreground_window().ok();
            let event = WindowManagerEvent::ModifierDragEnd(
                window,
                release,
                ModifierDragKind::Move { owner },
            );
            let later = Rect {
                left: 145,
                top: 165,
                right: 390,
                bottom: 320,
            };
            let progress = if newer_placement {
                dispatch_with_newer_placement(
                    &wm,
                    event,
                    gate,
                    recovery,
                    settled_bounds,
                    displaced,
                    later,
                )?
            } else {
                dispatch_with_held_recovery(
                    &wm,
                    event,
                    gate,
                    (settled_bounds.left, settled_bounds.top),
                    parked_entry.is_some().then_some(peer),
                )?
            };

            if newer_placement {
                let after = raw_bounds(hwnd)?;
                let parked = recovery == Recovery::RefusedRoute;
                let journal: Vec<(isize, i32, i32)> = serde_json::from_slice(
                    &park_journal()?.expect("new authority must write the isolated journal"),
                )?;
                if parked {
                    assert_eq!(crate::park::original(hwnd), Some((tiled.left, tiled.top)));
                    assert_eq!((after.left, after.top), (-24000, -24000));
                    assert_eq!(
                        (after.right - after.left, after.bottom - after.top),
                        (tiled.right - tiled.left, tiled.bottom - tiled.top)
                    );
                    assert!(journal.contains(&(hwnd, tiled.left, tiled.top)));
                    crate::park::unpark(hwnd);
                    fixture_settled(hwnd)?;
                    assert_eq!(
                        raw_bounds(hwnd)?,
                        tiled,
                        "new park captured the displaced preview instead of the restored slot"
                    );
                } else {
                    assert_eq!(
                        WindowsApi::window_rect(hwnd)?,
                        later,
                        "new unpark/retile lost to older repark"
                    );
                    assert_eq!(crate::park::original(hwnd), None);
                    assert!(!journal.iter().any(|entry| entry.0 == hwnd));
                }
                assert_eq!(raw_bounds(peer)?, peer_before);
                assert_eq!(WindowsApi::foreground_window().ok(), foreground_before);
                let wm = wm.lock();
                assert_eq!(wm.focused_monitor_idx(), 0);
                assert_eq!(
                    wm.monitors()[0].focused_workspace_idx(),
                    usize::from(parked)
                );
                let source = &wm.monitors()[0].workspaces()[0];
                assert_eq!(source.container_idx_for_window(hwnd), Some(0));
                assert_eq!(source.focused_container_idx(), 1);
                return Ok(progress);
            }

            // The dispatcher and reader are joined; verify authority before
            // reporting a liveness miss on the retained production behavior.
            let after = raw_bounds(hwnd)?;
            if parked_entry.is_some() {
                assert_eq!(
                    (after.left, after.top),
                    (settled_bounds.left, settled_bounds.top),
                    "repark origin"
                );
                assert_eq!(
                    (after.right - after.left, after.bottom - after.top),
                    (
                        displaced.right - displaced.left,
                        displaced.bottom - displaced.top
                    ),
                    "repark preserved the drained size"
                );
            } else {
                assert_eq!(after, settled_bounds, "rollback bounds");
            }
            assert_eq!(raw_bounds(peer)?, peer_before, "peer bounds");
            assert_eq!(
                crate::park::original(hwnd),
                park_origin,
                "park restore origin"
            );
            assert_eq!(park_journal()?, journal_before, "durable park journal");
            assert_eq!(
                WindowsApi::foreground_window().ok(),
                foreground_before,
                "native focus"
            );
            let wm = wm.lock();
            assert_eq!(wm.focused_monitor_idx(), 0);
            assert_eq!(
                wm.monitors()[0].focused_workspace_idx(),
                usize::from(parked_entry.is_some())
            );
            assert_eq!(
                wm.monitors()[1].focused_workspace_idx(),
                usize::from(parked_entry.is_none())
            );
            let source = &wm.monitors()[0].workspaces()[0];
            assert_eq!(source.container_idx_for_window(hwnd), Some(0));
            assert_eq!(source.container_idx_for_window(peer), Some(1));
            assert_eq!(source.focused_container_idx(), 1);
            assert!(
                wm.monitors()[1]
                    .workspaces()
                    .iter()
                    .all(|ws| !ws.contains_window(hwnd))
            );
            Ok(progress)
        }

        fn assert_release_liveness(
            test: &str,
            recovery: Recovery,
            newer_placement: bool,
        ) -> eyre::Result<()> {
            // DATA_DIR is process-owned. Run each journal witness alone, including
            // the real park/unpark controls, without replacing the production sink
            // or assuming other fixture families never write it.
            const CHILD: &str = "AETHERWM_RECOVERY_FIXTURE_CHILD";
            let (_, module) = module_path!().split_once("::").unwrap();
            let filter = format!("{module}::{test}");
            if std::env::var(CHILD).ok().as_deref() != Some(filter.as_str()) {
                let output = Command::new(std::env::current_exe()?)
                    .args([
                        "--exact",
                        &filter,
                        "--test-threads=1",
                        "--format=pretty",
                        "--nocapture",
                    ])
                    .env(CHILD, &filter)
                    .output()?;
                let stdout = String::from_utf8_lossy(&output.stdout);
                let stderr = String::from_utf8_lossy(&output.stderr);
                let passed = format!("test {filter} ... ok");
                assert!(
                    output.status.success()
                        && stdout.contains("1 passed;")
                        && stdout.lines().any(|line| line == passed),
                    "isolated recovery fixture {filter} exited {}:\n{stdout}\n{stderr}",
                    output.status,
                );
                return Ok(());
            }
            let progress = thread::scope(|scope| -> eyre::Result<_> {
                let (ready, windows) = bounded(1);
                let (stop, stopping) = bounded(1);
                let ui = scope.spawn(move || pump_fixture_windows(ready, stopping));
                let result = windows
                    .recv_timeout(WAIT)
                    .wrap_err("creating native fixture windows")
                    .and_then(|(target, peer, gate)| {
                        run_release(recovery, newer_placement, target, peer, gate)
                    });
                drop(stop);
                ui.join().expect("fixture window thread panicked")?;
                result
            })?;
            // A prevention variant needs its own positively consumed release and
            // native pump barrier proving zero recovery writes. Silence here is
            // failed fixture coverage, never evidence of prevention.
            assert!(
                progress.arrived,
                "{recovery:?}: missing target WM_WINDOWPOSCHANGED recovery callback"
            );
            assert!(
                progress.resumed,
                "{recovery:?}: callback did not stay held until explicit resume"
            );
            assert!(
                progress.wm_admitted && progress.park_read_in_hold.unwrap_or(true),
                "{recovery:?}: blocked by held target WndProc: WM command admitted={}, independent park read completed={:?}",
                progress.wm_admitted,
                progress.park_read_in_hold
            );
            Ok(())
        }

        #[test]
        fn modifier_release_repark_keeps_wm_and_park_reader_live() -> eyre::Result<()> {
            assert_release_liveness(
                "modifier_release_repark_keeps_wm_and_park_reader_live",
                Recovery::Repark,
                false,
            )
        }

        #[test]
        fn modifier_release_refused_route_rollback_keeps_wm_live() -> eyre::Result<()> {
            assert_release_liveness(
                "modifier_release_refused_route_rollback_keeps_wm_live",
                Recovery::RefusedRoute,
                false,
            )
        }

        #[test]
        fn newer_park_orders_after_admitted_route_rollback() -> eyre::Result<()> {
            assert_release_liveness(
                "newer_park_orders_after_admitted_route_rollback",
                Recovery::RefusedRoute,
                true,
            )
        }

        #[test]
        fn newer_unpark_and_layout_order_after_admitted_repark() -> eyre::Result<()> {
            assert_release_liveness(
                "newer_unpark_and_layout_order_after_admitted_repark",
                Recovery::Repark,
                true,
            )
        }
    }

    #[test]
    fn hypr_modifier_swap_moves_the_grabbed_tile_not_the_focused_tile() {
        let mut ws = Workspace::default();
        for hwnd in [101, 102, 103] {
            let mut container = crate::container::Container::default();
            container.add_window(Window::from(hwnd));
            ws.add_container_to_back(container);
        }
        ws.focus_container(1);
        let source = WindowManager::mouse_layout_index(&ws, 101);
        ws.swap_containers(source, 2);
        assert_eq!(ws.container_idx_for_window(101), Some(2));
        assert_eq!(ws.container_idx_for_window(102), Some(1));
        assert_eq!(ws.container_idx_for_window(103), Some(0));
    }

    #[test]
    fn hypr_modifier_drop_transfers_the_dragged_tile_without_a_native_start() -> eyre::Result<()> {
        let socket = std::env::temp_dir().join(format!("aether-{}.sock", uuid::Uuid::new_v4()));
        let mut wm = WindowManager::new(crossbeam_channel::unbounded().1, Some(socket.clone()))?;
        for id in 1..=2 {
            wm.monitors_mut().push_back(Monitor::new(
                id, Rect::default(), Rect::default(), id.to_string(), String::new(), String::new(), None,
            ));
        }
        let dragged = Window::from(101);
        let unrelated = Window::from(102);
        wm.focused_workspace_mut()?.new_container_for_window(dragged);
        wm.focused_workspace_mut()?.new_container_for_window(unrelated);
        wm.known_hwnds.insert(dragged.hwnd, (0, 0));
        wm.focus_monitor(1)?;

        let origin = wm.cross_monitor_drag_origin(None, dragged.hwnd, 1);
        if let Some(origin) = origin {
            wm.transfer_window(origin, (1, 0, 0))?;
        }
        wm.focus_monitor(0)?;
        let stayed = wm.focused_workspace()?.contains_managed_window(unrelated.hwnd);
        let left_origin = !wm.focused_workspace()?.contains_window(dragged.hwnd);
        wm.focus_monitor(1)?;
        let landed_tiled = wm.focused_workspace()?.contains_managed_window(dragged.hwnd);
        drop(wm);
        let _ = std::fs::remove_file(socket);
        assert!(stayed && left_origin && landed_tiled, "modifier drop left the dragged tile on its original monitor");
        Ok(())
    }
}
