//! In-memory button-up authority; independent of workspace slot numbers and launcher leases.

use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU64, Ordering};

pub(crate) type Point = (i32, i32);

#[derive(Debug, Default)]
pub(crate) struct WorkspaceRouteIdentity(Option<NonZeroU64>);

impl Clone for WorkspaceRouteIdentity {
    fn clone(&self) -> Self {
        // Monitor reconciliation reinstalls cloned cached workspaces. Copies are not
        // live incarnations, even when the OS reuses the HMONITOR and the slot.
        Self::default()
    }
}

impl PartialEq for WorkspaceRouteIdentity {
    fn eq(&self, _other: &Self) -> bool {
        // Routing metadata is not workspace contents or notification state.
        true
    }
}

impl WorkspaceRouteIdentity {
    pub(crate) fn capture(&mut self) -> Option<NonZeroU64> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        if self.0.is_none() {
            // Fail closed on exhaustion rather than ever reusing an incarnation.
            let mut next = NEXT.load(Ordering::Relaxed);
            loop {
                match NEXT.compare_exchange(
                    next,
                    next.checked_add(1)?,
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                ) {
                    Ok(id) => {
                        self.0 = NonZeroU64::new(id);
                        break;
                    }
                    Err(current) => next = current,
                }
            }
        }
        self.0
    }

    pub(crate) fn get(&self) -> Option<NonZeroU64> {
        self.0
    }
}

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub struct ModifierRelease {
    pub(crate) point: Point,
    target: Option<(isize, NonZeroU64)>,
}

impl ModifierRelease {
    pub(crate) const fn cancelled(point: Point) -> Self {
        Self {
            point,
            target: None,
        }
    }

    pub(crate) fn capture(
        point: Point,
        monitor: isize,
        workspace: &mut WorkspaceRouteIdentity,
    ) -> Self {
        Self {
            point,
            target: workspace.capture().map(|id| (monitor, id)),
        }
    }

    pub(crate) fn has_target(self) -> bool {
        self.target.is_some()
    }

    pub(crate) fn matches(self, monitor: isize, workspace: &WorkspaceRouteIdentity) -> bool {
        // A -> B -> A is allowed only when A is the same live incarnation on
        // the same monitor. A new reservation or a reused slot is not A.
        workspace
            .get()
            .is_some_and(|id| self.target == Some((monitor, id)))
    }
}

pub(crate) fn unique_monitor_index(
    ids: impl Iterator<Item = isize>,
    wanted: isize,
) -> Option<usize> {
    if wanted == 0 {
        return None;
    }
    let mut matches = ids.enumerate().filter(|&(_, id)| id == wanted);
    let (idx, _) = matches.next()?;
    matches.next().is_none().then_some(idx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifier_route_requires_the_exact_monitor_and_visible_workspace() {
        let mut workspaces = [
            WorkspaceRouteIdentity::default(),
            WorkspaceRouteIdentity::default(),
        ];
        let release = ModifierRelease::capture((-30, 10), 5, &mut workspaces[0]);
        // Also stamp B so this rejects the wrong incarnation, not only missing metadata.
        assert!(ModifierRelease::capture((5, 10), 5, &mut workspaces[1]).has_target());
        assert!(release.matches(5, &workspaces[0]));
        assert!(!release.matches(4, &workspaces[0]));
        assert!(!release.matches(5, &workspaces[1]));
        // Revisit the actual A, now at a different slot.
        workspaces.swap(0, 1);
        assert!(release.matches(5, &workspaces[1]));
        assert!(!ModifierRelease::cancelled(release.point).matches(5, &workspaces[1]));
    }

    #[test]
    fn modifier_route_rejects_a_reused_slot_and_a_cached_workspace_clone() {
        let mut slot = WorkspaceRouteIdentity::default();
        let old = ModifierRelease::capture((2, 1), 7, &mut slot);
        let mut cache = slot.clone();
        assert!(cache.get().is_none());
        assert!(!old.matches(7, &cache));
        assert_ne!(ModifierRelease::capture((2, 1), 7, &mut cache), old);
        slot = WorkspaceRouteIdentity::default();
        assert_ne!(ModifierRelease::capture((2, 1), 7, &mut slot), old);
        assert!(!old.matches(7, &slot));
    }

    #[test]
    fn modifier_route_resolves_a_unique_monitor_not_its_old_index() {
        assert_eq!(unique_monitor_index([5, 4].into_iter(), 5), Some(0));
        assert_eq!(unique_monitor_index([4, 5].into_iter(), 5), Some(1));
        assert_eq!(unique_monitor_index([5, 4, 5].into_iter(), 5), None);
        assert_eq!(unique_monitor_index([4, 1].into_iter(), 5), None);
        assert_eq!(unique_monitor_index([0, 1].into_iter(), 0), None);
    }
}
