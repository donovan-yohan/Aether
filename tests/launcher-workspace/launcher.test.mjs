import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { test } from 'node:test';
import { runInNewContext } from 'node:vm';

const root = fileURLToPath(new URL('../../', import.meta.url));
function source(file) {
  if (process.env.AETHER_LAUNCHER_TREE) return readFileSync(resolve(process.env.AETHER_LAUNCHER_TREE, file), 'utf8');
  if (process.env.AETHER_LAUNCHER_BASE) {
    return execFileSync('git', ['show', `${process.env.AETHER_LAUNCHER_BASE}:${file}`], { cwd: root, encoding: 'utf8' });
  }
  return readFileSync(new URL(`../../${file}`, import.meta.url), 'utf8');
}
const launcher = 'shell/modules/launcher/';
function method(file, name) {
  // Top-level QML JavaScript methods have a four-space closing brace. Drop only the QML type annotations.
  const sourceText = source(launcher + file);
  const sig = new RegExp(`^    function ${name}\\(([^)]*)\\)(?:: \\w+)? \\{$`, 'm').exec(sourceText);
  assert.ok(sig, `missing ${name} in ${file}`);
  const parameters = sig[1].replace(/: \w+/g, '');
  const bodyStart = sig.index + sig[0].length;
  const bodyEnd = sourceText.indexOf('\n    }', bodyStart);
  assert.notEqual(bodyEnd, -1);
  return `function ${name}(${parameters}) {${sourceText.slice(bodyStart, bodyEnd)}\n}`;
}
function scenario({ opted = [], available = true } = {}) {
  const calls = [];
  const screen = { name: 'Dell secondary display' };
  const screenState = { launcher: true };
  const config = { launcher: { temporaryWorkspaceApps: opted, favouriteApps: [] }, general: { apps: { terminal: ['term'] } } };
  const entry = { id: 'known.direct-app', name: 'Example', runInTerminal: false, execute: () => calls.push(['ordinary', screenState.launcher]) };
  const environment = {
    screen, screenState, GlobalConfig: config,
    useCandidate: available, openPending: '', openApp: (entry, here) => calls.push(['open', entry.id, screen, here, screenState.launcher]),
    Quickshell: { env: () => '', shellDir: '/shell', execDetached: opts => calls.push(['terminal', opts.command]) },
    Win: { AppActions: {
      launcherBusy: () => false,
      launchInTemporaryWorkspace: (id, target) => { calls.push(['temporary', id, target, screenState.launcher]); return available; },
      temporaryWorkspaceCandidate: () => available,
      info: () => ({}),
    } },
    root: { openApp: (entry, here) => calls.push(['result-open', entry.id, here]) },
    Qt: { Key_Return: 'return' }, Strings: { testRegexList: () => false }, Toaster: { toast: (_title, text) => calls.push(['notice', text]) },
    appDb: { incrementFrequency: id => calls.push(['frequency', id]) },
    choice: (label, _icon, _key, invoke) => ({ label, invoke }), filePath: () => '',
  };
  const api = runInNewContext(`
    ${['usesTemporaryWorkspace','launch','temporaryWorkspaceNotice'].map(name => method('services/Apps.qml', name)).join('\n')}
    const Apps = { launch, usesTemporaryWorkspace };
    ${method('Content.qml', 'launchApp')}
    ${method('ResultActions.qml', 'appActions')}
    ({ usesTemporaryWorkspace, launchApp, appActions });
  `, environment);
  return { ...api, screen, screenState, config, entry, calls };
}

test('explicit Run normally still calls DesktopEntry.execute with the launcher open', () => {
  const s = scenario();
  s.launchApp(s.entry, true);
  assert.deepEqual(s.calls, [['frequency', s.entry.id], ['ordinary', true]]);
  assert.equal(s.screenState.launcher, false);
  assert.match(source('shell/plugin/src/Caelestia/Config/launcherconfig.hpp'), /CONFIG_GLOBAL_PROPERTY\(QStringList, temporaryWorkspaceApps, \{\}\)/);
});

test('Primary keeps the launcher present while the native owner captures the selected workspace', () => {
  const s = scenario();
  s.launchApp(s.entry, false);
  assert.deepEqual(s.calls, [['open', s.entry.id, s.screen, 'default', true]]);
  assert.equal(s.screenState.launcher, true);
});

test('explicit Open here captures its own window, does not rerun while pending, and cancels on dismissal', () => {
  const calls = [];
  const ctx = { openPending: '', screenState: {launcher:true}, screen: {id:2}, root:{Window:{window:{id:21}}},
    GlobalConfig:{launcher:{closedAction:'open',multiWindowAction:'here',singleInstanceAction:'visit'}},
    Win:{AppActions:{openLauncherApp(...args){calls.push(args);return true;},cancelLauncherOpen(id){calls.push(['cancel',id]);}}},
    Apps:{openNotice(...args){calls.push(args);}}, Qt:{Key_Return:1,Key_Enter:2} };
  const api=runInNewContext(`${['openApp','cancelOpen','handleSearchShortcut'].map(n=>method('Content.qml',n)).join('\n')}; ({openApp,cancelOpen,handleSearchShortcut})`,ctx);
  const entry={id:'direct'};
  const menu=scenario();
  menu.appActions(entry,()=>assert.fail('ordinary activation'),()=>assert.fail('normal launch')).find(r=>r.label==='Open here').invoke();
  assert.deepEqual(menu.calls,[['result-open','direct','here']]);
  api.openApp(entry,'here'); api.openApp(entry,'here');
  assert.deepEqual(calls, [['direct',ctx.screen,ctx.root.Window.window,'here','open','here','visit']]);
  api.cancelOpen(); ctx.screenState.launcher=false; api.openApp(entry,'here');
  assert.deepEqual(calls[1],['cancel','direct']); assert.equal(calls.length,2);
  for(const key of [1,2]) {const event={key,isAutoRepeat:true}; assert.equal(api.handleSearchShortcut(event),true); assert.equal(event.accepted,true);}
  assert.match(source(launcher+'ResultActions.qml'), /"Open here"[^\n]+root\.openApp\(entry, "here"\)/);
  assert.match(source(launcher+'ResultMenu.qml'), /case Qt.Key_Enter:\s+if \(event.isAutoRepeat\) break;/);
});

test('classification is requested once; QML never unconditionally retries an unregistered nonterminal entry', () => {
  const s=scenario({available:false}); s.launchApp(s.entry,false);
  assert.deepEqual(s.calls,[['open',s.entry.id,s.screen,'default',true]]);
});

test('opt-in is exact DesktopEntry ID and forwards the selected screen after closing', () => {
  const s = scenario({ opted: ['known.*', 'EXAMPLE'] });
  assert.equal(s.usesTemporaryWorkspace(s.entry), false);
  s.config.launcher.temporaryWorkspaceApps = [s.entry.id];
  s.launchApp(s.entry, false);
  assert.deepEqual(s.calls, [['temporary', s.entry.id, s.screen, false]]);
  assert.equal(s.screenState.launcher, false);
});

test('preference row toggles only this ID; explicit Run normally bypasses it', () => {
  const s = scenario({ opted: ['other'] });
  const rows = () => s.appActions(s.entry, () => s.launchApp(s.entry, false), entry => s.launchApp(entry, true));
  rows().find(row => row.label === 'Prefer temporary workspace').invoke();
  assert.equal(Array.from(s.config.launcher.temporaryWorkspaceApps).join(':'), `other:${s.entry.id}`);
  const opted = rows();
  assert.equal(opted[0].label, 'Run in temporary workspace');
  opted.find(row => row.label === 'Run normally').invoke();
  assert.deepEqual(s.calls, [['frequency', s.entry.id], ['ordinary', true]]);
  opted.find(row => row.label === 'Turn off temporary workspace').invoke();
  assert.equal(Array.from(s.config.launcher.temporaryWorkspaceApps).join(':'), 'other');
});

test('native refusal never silently falls back or makes up a target screen', () => {
  const s = scenario({ opted: ['known.direct-app'], available: false });
  s.launchApp(s.entry, false);
  assert.deepEqual(s.calls[0], ['temporary', s.entry.id, s.screen, false]);
  assert.equal(s.calls.length, 2);
  assert.equal(s.calls[1][0], 'notice');
  assert.match(s.calls[1][1], /Run normally/);
});

test('terminal entries and unregistered candidates cannot opt in from app actions', () => {
  const s = scenario({ opted: ['known.direct-app'], available: false });
  s.entry.runInTerminal = true;
  s.entry.command = ['exe'];
  assert.equal(s.usesTemporaryWorkspace(s.entry), false);
  assert.equal(s.appActions(s.entry, () => {}, () => {}).some(row => /temporary workspace/i.test(row.label)), false);
  s.launchApp(s.entry, false);
  assert.equal(s.calls[1][0], 'terminal');
  assert.equal(Array.from(s.calls[1][1]).join(':'), 'term:/shell/assets/wrap_term_launch.sh:exe');
  s.entry.runInTerminal = false;
  s.config.launcher.temporaryWorkspaceApps = [];
  assert.equal(s.appActions(s.entry, () => {}, () => {}).some(row => /temporary workspace/i.test(row.label)), false);
});

test('mounted source routes keyboard, AppItem click, and explicit normal row through Content', () => {
  assert.match(source(launcher + 'Wrapper.qml'), /sourceComponent: Content \{\s+screen: root\.screen/);
  assert.match(source(launcher + 'Content.qml'), /onAccepted: root\.activateResult\(list\.currentList\?\.currentItem\)/);
  assert.match(source(launcher + 'Content.qml'), /actions\.forItem\(resultKind, item, \(\) => root\.activateResult\(item\), entry => root\.launchApp\(entry, true\)\)/);
  assert.match(source(launcher + 'ContentList.qml'), /activateApp: entry => root\.content\.launchApp\(entry, false\)/);
  assert.match(source(launcher + 'AppList.qml'), /AppItem \{\s+activateApp: root\.activateApp/);
  assert.match(source(launcher + 'items/AppItem.qml'), /onClicked: root\.activateApp\(root\.modelData\)/);
});

test('selected Qt screen uses its exact native handle and retires on removal', () => {
  const broker = source('engine/src/windows/system/temporary_app_launch.cpp');
  const selection = broker.slice(broker.indexOf('Monitor selectedMonitor('), broker.indexOf('bool candidate('));
  assert.match(selection, /QNativeInterface::QWindowsScreen/);
  assert.match(selection, /screenRemoved/);
  assert.doesNotMatch(selection, /->name\(|MONITOR_DEFAULTTO(?:NEAREST|PRIMARY)/);
  assert.match(broker, /monitorDevice\(reinterpret_cast<HMONITOR>\(monitor.handle\)\) == monitor.device/);
  const wm = source('aetherwm/komorebi/src/hypr/launch_workspace.rs');
  assert.match(wm, /native_device\(id\)\?\.eq_ignore_ascii_case\(device\)/);
  assert.match(wm, /m.id == id && m.device_id.eq_ignore_ascii_case/);
});

test('native launch is gated by installed pipe identity and a separate workspace commit', () => {
  const broker = source('engine/src/windows/system/temporary_app_launch.cpp');
  const launch = broker.slice(broker.indexOf('QString launch('));
  assert.match(broker, /GetNamedPipeServerProcessId\(/);
  assert.match(broker, /GetNamedPipeServerSessionId\(/);
  assert.match(broker, /EqualSid\(/);
  assert.match(broker, /SHGetKnownFolderPath\(FOLDERID_LocalAppData/);
  assert.match(broker, /SECURITY_SQOS_PRESENT \| SECURITY_IDENTIFICATION/);
  assert.match(launch, /openRequest[\s\S]*?trustedServer[\s\S]*?aether-launch-v4/);
  assert.match(launch, /server->stillOn\(handoff\)[\s\S]*?creation\.create\(/);
});

test('WM installs placement before final release and observes application startup independent of the pipe', () => {
  const broker = source('engine/src/windows/system/temporary_app_launch.cpp');
  const launch = broker.slice(broker.indexOf('QString launch('));
  const wm = source('aetherwm/komorebi/src/hypr/launch_workspace.rs');
  assert.match(launch, /creation\.create\([\s\S]*?"commit\\n"[\s\S]*?"release\\n"/);
  assert.match(launch, /commit != "commit\\n"\) return[\s\S]*?preparation.elapsed\(\) >= 1750\) return[\s\S]*?"release\\n"/);
  assert.match(wm, /Instant::now\(\) >= deadline[\s\S]*?ACTIVE.lock\(\).push\(Running[\s\S]*?reply\(pipe, "commit\\n"\)/);
  const startup = wm.slice(wm.indexOf('let deadline = Instant::now() + SHOW_DEADLINE;'));
  assert.match(startup, /if witness\.sample\(window, Instant::now\(\)\)[\s\S]*?watch_exit\(/);
  assert.doesNotMatch(startup, /receive_line\(|\b(?:ResumeThread|TerminateProcess|CreateProcess)\w*\(/);
});

test('exit waiters enqueue one restore through the event owner, which samples actual native focus', () => {
  const wm = source('aetherwm/komorebi/src/hypr/launch_workspace.rs');
  const events = source('aetherwm/komorebi/src/process_event.rs');
  assert.match(events, /Select::new_biased\(\);\s*select\.recv\(&receiver\);\s*let wake = select\.recv\(&reopened\);\s*let retire = select\.recv\(retirement_rx\);\s*let ready = select\.ready\(\);/);
  assert.match(events, /let retirement_rx = if crate::quit::requested\(\) \|\| deferred.is_some\(\) \{\s*&suspended\s*\} else \{\s*&retirements/);
  assert.match(wm, /GetForegroundWindow\(\)/);
  assert.match(wm, /let origin = retirement_destination\(wm, &message\)[\s\S]*?wm\.focus_workspace\(origin\)/);
  assert.match(wm, /fn retirement_destination\([\s\S]*?native_restore_allowed\(lease\.temporary\.monitor, actual, owner\)\.then_some\(origin\)/);
  assert.match(wm, /retirement_sender\(\)\.send/);
});

test('native command identity and only initial placement remain on their actual source seams', () => {
  const broker = source('engine/src/windows/system/temporary_app_launch.cpp');
  const wm = source('aetherwm/komorebi/src/hypr/launch_workspace.rs');
  const events = source('aetherwm/komorebi/src/process_event.rs');
  assert.match(broker, /if \(!isExpectedImage\(child\.process\.value, app\.image\)/);
  assert.match(broker, /send\(handoff, "prepared " \+ wireHandle\(child\.process\) \+ ' ' \+ wireHandle\(child\.thread\) \+ '\\n'\)/);
  assert.doesNotMatch(broker, /\bShellExecute\w*\(/);
  assert.match(wm, /GetNamedPipeClientProcessId\(pipe, &mut pid\)/);
  assert.match(wm, /child_of\(pid, parent\)/);
  assert.match(wm, /if witness\.sample\(window, Instant::now\(\)\)/);
  assert.match(wm, /lease\.may_restore\(/);
  assert.match(wm, /lease\.may_remove\(/);
  assert.match(wm, /WaitForSingleObject\(raw\(&process\), NEVER\) \} == WAIT_OBJECT_0/);
  assert.match(events, /matches!\(\s*event,\s*WindowManagerEvent::FocusChange\(\.\.\) \| WindowManagerEvent::Show\(\.\.\)\s*\)\s*&& crate::hypr::launch_workspace::owns_initial_placement/);
  assert.match(wm, /initial_placement_may_route\(wm\.known_hwnds\.get\(&hwnd\)\.copied\(\), \(index, slot\)\)/);
});
test('Open and Go to existing keep their meaning even with temporary override', () => {
  for (const opted of [[], ['known.direct-app']]) {
    const s=scenario({opted}); const menu=s.appActions(s.entry,()=>assert.fail('default activation'),e=>s.launchApp(e,true));
    menu.find(r=>r.label==='Go to existing').invoke();
    menu.find(r=>r.label==='Open').invoke();
    assert.deepEqual(s.calls,[['result-open',s.entry.id,'visit'],['frequency',s.entry.id],['ordinary',true]]);
  }
});
