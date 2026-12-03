#!/usr/bin/env python3
"""Run the real chooser claim and reservation clock guard, with a controlled rule turn."""
from pathlib import Path
import subprocess
import tempfile

root = Path(__file__).resolve().parents[2]
source = (root / 'aetherwm/komorebi/src/hypr/open_floating.rs').read_text()
claim = source[source.index('pub(crate) enum Claim'):source.index('#[cfg(test)]\nmod tests')]
live = source[source.index('    fn live(&self)'):source.index('    fn root(&self')]
fixture = r"""
use std::sync::{Mutex, atomic::{AtomicU64, Ordering::SeqCst}};
static NOW: AtomicU64 = AtomicU64::new(0);
static RULE_TICK: AtomicU64 = AtomicU64::new(0);
static SLOT: Mutex<Option<Reservation>> = Mutex::new(None);
struct Instant;
impl Instant { fn now() -> u64 { NOW.load(SeqCst) } }
fn alive(launcher: &bool) -> bool { *launcher }
struct Reservation { expires: u64, launcher: bool, phase: Phase }
enum Phase { Bound(()), Refused(Vec<()>), Admitted(Root, isize, usize) }
impl Reservation {
    /* LIVE */
    fn root(&self, _: WindowManagerEvent) -> Option<Root> { Some(Root { owner: (11,13) }) }
}
type Owner = (u32, u32);
struct Root { owner: Owner }
impl Root { fn still_owns(&self) -> bool { true } }
#[derive(Clone,Copy)]
struct WindowManagerEvent;
impl WindowManagerEvent { fn hwnd(self) -> isize { 17 } fn window(self) -> isize { 17 } }
struct Monitor { id: isize }
struct WindowManager(Monitor);
impl WindowManager { fn monitors(&self) -> &[Monitor] { std::slice::from_ref(&self.0) } }
fn eligible_wm(_: &WindowManager) -> bool { true }
fn observation_matches(_: WindowManagerEvent, owner: (u32,u32)) -> bool { owner == (11,13) }
fn physical_monitor(_: isize) -> isize { 2 }
mod rules {
    pub(super) fn open_floating_allows_window(window: isize) -> bool {
        assert_eq!(window, 17);
        super::NOW.store(super::RULE_TICK.load(super::SeqCst), super::SeqCst);
        true
    }
}
mod production { use super::*; /* CLAIM */ }
fn run(entry: u64, rule_tick: u64) -> (bool, bool, u64) {
    NOW.store(entry, SeqCst);
    RULE_TICK.store(rule_tick, SeqCst);
    *SLOT.lock().unwrap() = Some(Reservation { expires: 10, launcher: true, phase: Phase::Bound(()) });
    let event = WindowManagerEvent;
    let result = production::claim(&WindowManager(Monitor { id: 2 }), event, event, 0, 3, true);
    let slot = SLOT.lock().unwrap();
    let admitted = matches!(slot.as_ref().unwrap().phase, Phase::Admitted(_, 2, 3));
    (matches!(result, Some(production::Claim::Admitted((11,13)))), admitted, Instant::now())
}
#[test]
fn deadline_is_checked_at_admitted_commit() {
    assert_eq!(run(8, 9), (true, true, 9));
    assert_eq!(run(10, 11), (false, false, 10));
    assert_eq!(run(9, 10), (false, false, 10), "the rule turn crossed expiry before Admitted");
}
"""
with tempfile.TemporaryDirectory(prefix='aether-float-deadline-') as scratch:
    out = Path(scratch)
    src = out / 'fixture.rs'
    exe = out / 'fixture'
    src.write_text(fixture.replace('/* LIVE */', live).replace('/* CLAIM */', claim.replace('SLOT.lock()', 'SLOT.lock().unwrap()')))
    subprocess.run(['rustc', '--edition=2024', '--test', '-Awarnings', src, '-o', exe], check=True)
    subprocess.run([exe], check=True)
