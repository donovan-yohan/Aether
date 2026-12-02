//! Model transfer under the WM lock. Unlike transfer_window (a drag), this
//! never uses focused-container membership or assumes a float was already dragged.
use super::*;

pub(super) fn transfer(
    wm: &mut WindowManager,
    e: &Existing,
    here: (usize, usize),
    consent: impl Fn() -> bool,
) -> &'static str {
    let from = e.pair;
    let hwnd = e.window.hwnd;
    let offset = wm.work_area_offset;
    wm.monitors_mut()[here.0].update_workspace_globals(here.1, offset);
    let source = &wm.monitors()[from.0];
    let dest = &wm.monitors()[here.0];
    let src = &source.workspaces()[from.1];
    let dst = &dest.workspaces()[here.1];
    if [source, dest].iter().any(|m| m.desktop_reveal.is_active())
        || [src, dst].iter().any(|ws| {
            !ws.tile
                || ws.monocle_container.is_some()
                || ws.maximized_window.is_some()
                || ws.preselected_container_idx.is_some()
                || ws.containers().iter().any(|c| c.locked)
        })
        || wm
            .desktop_presentation_owners
            .as_ref()
            .and_then(|owners| owners.get(&hwnd))
            != Some(&e.owner)
        || !super::super::super::rules::launcher_allows_transfer(e.window)
    {
        return "unsupported\n";
    }
    let tile = src.container_idx_for_window(hwnd);
    let float = src.floating_windows().iter().position(|w| w.hwnd == hwnd);
    if !matches!((tile, float), (Some(_), None) | (None, Some(_)))
        || tile.is_some_and(|i| src.containers()[i].windows().len() != 1)
        || wm
            .monitors()
            .iter()
            .flat_map(|m| m.workspaces().iter())
            .flat_map(|ws| ws.member_windows())
            .filter(|w| w.hwnd == hwnd)
            .count()
            != 1
    {
        return "unsupported\n";
    }
    let source_visible = source.focused_workspace_idx() == from.1;
    if (source_visible
        && (e.window.visible_workspace_owner() != Some(e.owner)
            || exact_window_monitor(hwnd) != source.id))
        || (!source_visible && !e.window.launcher_owns_hidden_window(e.owner))
    {
        return "unsupported\n";
    }
    let areas = (source.work_area_size, dest.work_area_size);
    let displays = (source.id, dest.id);
    let staged = if let Some(i) = tile.filter(|_| from.0 != here.0) {
        let Some(rect) = dst.project_launcher_tile(&src.containers()[i]) else {
            return "unsupported\n";
        };
        Some(rect)
    } else {
        None
    };
    let committed = super::super::super::special::with_canvas_selection(|canvas| {
        if canvas.is_some_and(|(i, _)| i == from.0 || i == here.0)
            || !consent()
            || crate::quit::requested()
            || WindowsApi::window_thread_process_id(hwnd) != e.owner
        {
            return Err("changed\n");
        }
        if from.0 != here.0 {
            // Keep the exact source membership until native geometry agrees. At
            // most one corrective geometry turn, never a launch/focus replay.
            // Both turns are inline-or-refused; no delayed writer can survive
            // a refusal. Workspace identities remain pinned by this WM lock.
            for _ in 0..2 {
                if !consent()
                    || crate::quit::requested()
                    || WindowsApi::window_thread_process_id(hwnd) != e.owner
                    || exact_window_monitor(hwnd) != displays.0
                {
                    return Err("changed\n");
                }
                let _ = e
                    .window
                    .launcher_cross_display(e.owner, &areas.0, &areas.1, staged, &consent);
                if WindowsApi::window_thread_process_id(hwnd) != e.owner {
                    return Err("changed\n");
                }
                if exact_window_monitor(hwnd) == displays.1 {
                    break;
                }
            }
            if exact_window_monitor(hwnd) != displays.1 {
                return Err("unconfirmed\n");
            }
        }
        if let Some(i) = tile {
            let src = &mut wm.monitors_mut()[from.0].workspaces_mut()[from.1];
            let focus = src.focused_container_idx();
            let container = src
                .remove_container_by_idx(i)
                .expect("validated under WM lock");
            src.focus_container(focus.saturating_sub(usize::from(i <= focus)));
            let dst = &mut wm.monitors_mut()[here.0].workspaces_mut()[here.1];
            dst.insert_container_at_idx(dst.containers().len(), container);
            dst.layer = crate::workspace::WorkspaceLayer::Tiling;
        } else {
            let src = &mut wm.monitors_mut()[from.0].workspaces_mut()[from.1];
            let window = src
                .floating_windows_mut()
                .remove(float.unwrap())
                .expect("validated under WM lock");
            let dst = &mut wm.monitors_mut()[here.0].workspaces_mut()[here.1];
            dst.floating_windows_mut().push_back(window);
            dst.layer = crate::workspace::WorkspaceLayer::Floating;
        }
        Ok(())
    });
    if let Err(outcome) = committed {
        return outcome;
    }
    wm.update_known_hwnds();
    if wm.known_hwnds.get(&hwnd) != Some(&here)
        || WindowsApi::window_thread_process_id(hwnd) != e.owner
    {
        return "unconfirmed\n";
    }
    if !source_visible {
        e.window.restore_for_workspace_owner(e.owner);
    }
    // Peer layout failure does not revoke the target's observed display.
    let source_settled =
        !source_visible || wm.update_focused_workspace_by_monitor_idx(from.0).is_ok();
    let monitor = &mut wm.monitors_mut()[here.0];
    // Present this transfer directly, not via a deferred workspace animation.
    if monitor.workspaces_mut()[here.1]
        .update_launcher_tiles(hwnd, e.owner, &consent, staged)
        .is_err()
        || !source_settled
    {
        return "unconfirmed\n";
    }
    "placed\n"
}
