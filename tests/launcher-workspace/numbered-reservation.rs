mod numbered_schedule {
    use super::*;

    fn ten_then_one() -> WindowManager {
        let mut wm = schedule::setup();
        wm.focus_workspace(9).unwrap();
        wm.focus_workspace(0).unwrap();
        assert_eq!(wm.monitors()[0].last_focused_workspace, Some(9));
        wm
    }

    #[test]
    fn fresh_launcher_workspace_uses_target_monitor_constructor() {
        let mut wm = schedule::setup();
        wm.monitors_mut()[0].scoped_layout = Some("rows");
        wm.monitors_mut()[1].scoped_layout = Some("scrolling");
        let lease = prod::try_reserve(&mut wm, 1).expect("launcher rejected ample space");
        assert_eq!(wm.monitors()[0].workspaces().len(), 1);
        assert_eq!(wm.monitors()[1].workspaces()[1].scoped_layout, Some("scrolling"));
        assert!(prod::decide_release(&Shared(RefCell::new(wm)), lease));
    }

    #[test]
    fn launcher_reuses_an_interior_hole_without_renumbering_or_stealing_previous() {
        let mut wm = ten_then_one();
        CONFIGURED.set(Some(workspace_id(0, 1)));
        wm.monitors_mut()[0].workspaces_mut()[3].name = Some("keep".into());
        let legacy_hole = wm.monitors_mut()[0].workspaces_mut()[2].launch_identity.capture().unwrap();
        let lease = prod::try_reserve(&mut wm, 0).expect("launcher rejected an available numbered hole");
        assert_ne!(lease.temporary.workspace, legacy_hole.get());
        assert_eq!(wm.monitors()[0].focused_workspace_idx(), 2);
        assert_eq!(wm.monitors()[0].workspaces().len(), 10);
        assert_eq!(wm.monitors()[0].workspaces()[0].tiles[0].0[0].hwnd, 11);
        assert_eq!(wm.monitors()[0].workspaces()[3].name.as_deref(), Some("keep"));
        assert!(prod::decide_release(&Shared(RefCell::new(wm)), lease));
    }

    #[test]
    fn a_previous_only_hole_does_not_get_stolen() {
        let mut wm = ten_then_one();
        for workspace in &mut wm.monitors_mut()[0].workspaces_mut().make_contiguous()[1..9] {
            workspace.name = Some("existing".into());
        }
        assert!(prod::try_reserve(&mut wm, 0).is_none());
        assert_eq!(wm.monitors()[0].last_focused_workspace, Some(9));
        wm.focus_workspace(wm.monitors()[0].last_focused_workspace.unwrap()).unwrap();
        assert_eq!(wm.monitors()[0].focused_workspace_idx(), 9);
    }
}
