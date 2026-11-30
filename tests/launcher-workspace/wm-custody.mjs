// Executes shipping WM release/drop bodies against a recording kernel facade, not Win32.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const prod = readFileSync(new URL('../../aetherwm/komorebi/src/hypr/launch_workspace.rs', import.meta.url), 'utf8');
const section = (a, b) => {
  const from = prod.indexOf(a), to = prod.indexOf(b, from + 1);
  assert.ok(from >= 0 && to > from, `missing shipping code: ${a}`);
  return prod.slice(from, to);
};
const facade = `
#![allow(non_snake_case, unused_macros)]
extern crate self as tracing;
macro_rules! warn_stub { ($($_:tt)*) => {} }
macro_rules! error_stub { ($($_:tt)*) => {} }
pub(crate) use warn_stub as warn;
pub(crate) use error_stub as error;
use std::cell::RefCell;
#[path = ${JSON.stringify(fileURLToPath(new URL('../../aetherwm/komorebi/src/hypr/launch_workspace_policy.rs', import.meta.url)))}]
mod policy;
const NEVER: u32 = u32::MAX;
const WAIT_FAILED: u32 = u32::MAX;
const WAIT_OBJECT_0: u32 = 0;
const ERROR_CANCELLED: (u32,) = (1223,);
struct OwnedHandle(u32);
impl Drop for OwnedHandle { fn drop(&mut self) { note(100 + self.0); } }
fn raw(h: &OwnedHandle) -> u32 { h.0 }
#[derive(Default)]
struct State { calls: Vec<u32>, wait: u32, resume: u32, refuse_disarm: bool, refuse_kill: bool }
thread_local! { static STATE: RefCell<State> = RefCell::new(State::default()); }
fn note(n: u32) { STATE.with_borrow_mut(|s| s.calls.push(n)); }
fn set_job_kill(job: &OwnedHandle, armed: bool) -> bool {
    assert_eq!(job.0, 1);
    note(if armed { 10 } else { 11 });
    armed || !STATE.with_borrow(|s| s.refuse_disarm)
}
unsafe fn WaitForMultipleObjects(handles: &[u32], all: bool, timeout: u32) -> u32 {
    assert_eq!(handles, [4, 5]); assert!(!all); assert_eq!(timeout, NEVER);
    note(12); STATE.with_borrow(|s| s.wait)
}
unsafe fn WaitForSingleObject(h: u32, timeout: u32) -> u32 {
    match (h, timeout) {
        (5, NEVER) => { note(13); WAIT_OBJECT_0 }
        (2, 0) => { note(14); 258 }
        _ => panic!("unexpected wait: {h}, {timeout}"),
    }
}
unsafe fn ResumeThread(h: u32) -> u32 { assert_eq!(h, 3); note(15); STATE.with_borrow(|s| s.resume) }
unsafe fn TerminateProcess(h: u32, code: u32) -> Result<(), ()> {
    assert_eq!((h, code), (2, 1223)); note(16);
    if STATE.with_borrow(|s| s.refuse_kill) { Err(()) } else { Ok(()) }
}
`;
const tests = `
fn child() -> PreparedChild { PreparedChild { process: OwnedHandle(2), thread: OwnedHandle(3) } }
static ADMITTED: policy::CreationAdmissions = policy::CreationAdmissions::new();
fn custody() -> CreationCustody {
    CreationCustody { job: OwnedHandle(1), done: OwnedHandle(4), peer: OwnedHandle(5),
                      observed: true, _admission: ADMITTED.enter(|| false).unwrap() }
}
#[test] fn ungranted_refusal_never_waits_on_shell_creation() {
    let mut owner = custody();
    owner.observed = false;
    drop(owner);
    assert_eq!(calls(), [101, 104, 105]);
}
fn calls() -> Vec<u32> { STATE.with_borrow(|s| s.calls.clone()) }
#[test] fn early_disconnect_waits_for_fence_before_armed_job_closes() {
    drop(custody());
    assert_eq!(calls(), [12, 101, 104, 105]);
}
#[test] fn abrupt_death_is_the_alternative_to_creation_completion() {
    STATE.with_borrow_mut(|s| s.wait = WAIT_OBJECT_0 + 1);
    drop(custody());
    assert_eq!(calls(), [12, 101, 104, 105]);
}
#[test] fn failed_multiwait_falls_back_to_exact_shell_not_a_deadline() {
    STATE.with_borrow_mut(|s| s.wait = WAIT_FAILED);
    drop(custody());
    assert_eq!(calls(), [12, 13, 101, 104, 105]);
}
#[test] fn disarm_refusal_never_calls_resume_or_drops_armed_job_early() {
    STATE.with_borrow_mut(|s| s.refuse_disarm = true);
    let owner = custody();
    assert!(!child().release(&owner.job));
    drop(owner);
    assert_eq!(calls(), [11, 102, 103, 12, 101, 104, 105]);
}
#[test] fn released_and_already_running_never_cancel() {
    for previous in [0, 1] {
        STATE.with_borrow_mut(|s| { s.resume = previous; s.calls.clear(); });
        let owner = custody();
        assert!(child().release(&owner.job));
        drop(owner);
        assert_eq!(calls(), [11, 15, 102, 103, 12, 101, 104, 105]);
    }
}
#[test] fn resume_failure_only_cancels_exact_unreleased_child() {
    for previous in [2, u32::MAX] {
        STATE.with_borrow_mut(|s| { s.resume = previous; s.calls.clear(); });
        let owner = custody();
        assert!(!child().release(&owner.job));
        drop(owner);
        assert_eq!(calls(), [11, 15, 16, 102, 103, 12, 101, 104, 105]);
    }
}
#[test] fn failed_exact_termination_rearms_before_last_close() {
    STATE.with_borrow_mut(|s| { s.resume = u32::MAX; s.refuse_kill = true; });
    let owner = custody();
    assert!(!child().release(&owner.job));
    drop(owner);
    assert_eq!(calls(), [11, 15, 16, 14, 10, 102, 103, 12, 101, 104, 105]);
}
`;
const run = mkdtempSync(join(resolve(process.argv[2]), 'aether-wm-custody-'));
const file = join(run, 'custody.rs');
const binary = join(run, 'custody');
writeFileSync(file, facade + section('struct CreationCustody {', 'impl CreationCustody {')
  + section('impl Drop for CreationCustody {', 'fn duplicate_child(') + tests);
execFileSync(process.env.RUSTC || 'rustc', ['--edition=2024', '--test', file, '-o', binary], { stdio: 'inherit' });
execFileSync(binary, ['--skip', 'policy::tests::'], { stdio: 'inherit' });