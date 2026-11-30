import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { test } from 'node:test';

const root = process.env.AETHER_LAUNCHER_TREE ?? fileURLToPath(new URL('../../', import.meta.url));
const source = path => readFileSync(resolve(root, path), 'utf8');
const shell = source('engine/src/windows/system/temporary_app_launch.cpp');
const wm = source('aetherwm/komorebi/src/hypr/launch_workspace.rs');

test('early abrupt exit: no suspended CreateProcess before the independent job witness', () => {
  assert.match(shell, /JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE/);
  assert.match(shell, /PROC_THREAD_ATTRIBUTE_JOB_LIST[\s\S]*?CreateProcessW\([\s\S]*?CREATE_SUSPENDED \| EXTENDED_STARTUPINFO_PRESENT/);
  assert.doesNotMatch(shell, /\bAssignProcessToJobObject\s*\(/);
  assert.match(shell, /observed != "observed\\n"[\s\S]*?creation\.create\(/);
  assert.match(wm, /CreationCustody::adopt\([\s\S]*?reply\(pipe, "observed\\n"\)/);
});

test('crash or disconnect during CreateProcess cannot make the custodian drop its armed job early', () => {
  assert.match(wm, /impl Drop for CreationCustody[\s\S]*?WaitForMultipleObjects\(&\[raw\(&self\.done\), raw\(&self\.peer\)\], false, NEVER\)/);
  assert.match(shell, /CreateProcessW\([\s\S]*?\n\t\tsettle\(\);\s*return created/);
  assert.match(shell, /~CreationFence\(\) \{ settle\(\); \}/);
  assert.match(shell, /job\.close\(\) && done\.value != nullptr\) settled = SetEvent\(done\.value\)/);
});

test('positive release: only AetherWM disarms and resumes after placement and final shell release', () => {
  assert.doesNotMatch(shell, /\bResumeThread\s*\(/);
  assert.match(shell, /commit != "commit\\n"[\s\S]*?sameMonitor\(monitor\)[\s\S]*?send\(handoff, "release\\n"\)/);
  assert.match(wm, /ACTIVE\.lock\(\)\.push\(Running[\s\S]*?reply\(pipe, "commit\\n"\)[\s\S]*?receive_line\(pipe, deadline\)[\s\S]*?Some\("release\\n"\)[\s\S]*?child\.release\(/);
  assert.match(wm, /fn release\([\s\S]*?set_job_kill\([^\n]+false\)[\s\S]*?ResumeThread\(/);
  assert.doesNotMatch(wm, /\b(?:CreateProcess\w*|ShellExecute\w*)\s*\(/);
});

test('custody is local to the paired install and validates child/job/thread rather than a wire command', () => {
  assert.match(wm, /fn paired_shell[\s\S]*?QueryFullProcessImageNameW\([\s\S]*?\["qs.exe", "qsw.exe"\]/);
  assert.match(wm, /GetNamedPipeClientProcessId\([\s\S]*?peer_session != own_session[\s\S]*?paired_shell\(&handle\)/);
  assert.match(wm, /same_local_user\(&handle\)\?;\s+paired_shell\(&handle\)\?;/);
  assert.match(wm, /TokenUser,[\s\S]*?EqualSid\(own\.user\.User\.Sid, client\.user\.User\.Sid\)/);
  assert.match(wm, /fn from_peer[\s\S]*?DUPLICATE_SAME_ACCESS/);
  assert.match(wm, /fn duplicate_child[\s\S]*?IsProcessInJob\([\s\S]*?is_armed_job\(&custody.job, 1\)[\s\S]*?GetProcessIdOfThread\([\s\S]*?child_of\(pid, parent\)/);
  assert.match(shell, /IsProcessInJob\(GetCurrentProcess\(\), nullptr, &inJob\) \|\| inJob\) return/);
});
