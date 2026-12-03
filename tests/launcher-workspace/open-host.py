#!/usr/bin/env python3
"""Run the shipping Qt transmitter against the shipping Rust receiver on private pipes (macOS)."""
import json
import os
from pathlib import Path
import subprocess as sp
import tempfile

root = Path(__file__).resolve().parents[2]
fixtures = Path(__file__).resolve().parent
source = Path(os.environ.get('AETHER_PROBE_SOURCE', root))
engine = source / 'engine/src/windows/system'
wm = source / 'aetherwm/komorebi/src'
qt = Path(os.environ['QT_ROOT']).resolve()
lib = qt / 'lib'

def region(s, start, end):
    i = s.index(start)
    return s[i:s.index(end, i)]

with tempfile.TemporaryDirectory(prefix='open-wire-') as private:
    out = Path(private)
    src = (engine / 'temporary_app_launch.cpp').read_text()
    client = (fixtures / 'open-client.cpp').read_text().replace('\n// ADAPTER\n', '\n'+region(src, 'using launcherOpen::Action;', '// Retain query')+'\n').replace('\n// TRANSMITTER\n', '\n'+region(src, 'QString launch(', '\n} // namespace')+'\n')
    gui = (engine/'app_actions.cpp').read_text()
    client = client.replace('// GUI_COMPLETION', region(gui,'auto outcome = result;', 'emit self->launcherOpenFinished'))
    client = client.replace('// CURRENT', region(src,'bool ordinaryStillCurrent(', 'bool candidate('))
    (out/'client.cpp').write_text(client)
    sp.run(['c++','-std=c++20',f'-F{lib}',f'-I{lib}/QtCore.framework/Headers',f'-I{engine}',str(out/'client.cpp'),'-framework','QtCore',f'-Wl,-rpath,{lib}','-o',str(out/'client')],check=True)
    server = (fixtures/'open-server.rs').read_text()
    for key, file in [('POLICY','hypr/launch_workspace_policy.rs'),('IDENTITY','modifier_drag_route.rs'),('LANE','placement_lane.rs'),('OPEN_MODULE','hypr/launcher_open.rs')]:
        server = server.replace(json.dumps(key), json.dumps(str(wm/file),ensure_ascii=False))
    server = server.replace('// WINDOW_MATCHES_SLOT', region((wm/'hypr/launch_workspace.rs').read_text(),
                            'fn window_matches_slot(', '\nfn finish('))
    process = (wm/'process_event.rs').read_text()
    server = server.replace('// LAUNCHER_OBSERVATION', region(process,
                            '    fn reconcile_first_launcher_foreground(', '    pub(crate) fn modifier_release_for_monitor('))
    server = server.replace('// LAUNCHER_FOCUS_BRANCH', region(process,
                            '                // Do not use whichever workspace took focus in the meantime.',
                            '                // Hyprland mode: a focused window'))
    callbacks = (wm/'windows_callbacks.rs').read_text()
    server = server.replace('// TOP_LEVEL_RECEIPT', callbacks[callbacks.index('pub(crate) fn observe_top_level('):])
    reveal = (wm/'desktop_reveal.rs').read_text()
    server = server.replace('// FOREGROUND_LEDGER', '\n'.join(line for line in reveal[:reveal.index('pub(crate) struct NativeForegroundScope')].splitlines() if not line.startswith('//!')))
    api = (wm/'windows_api.rs').read_text()
    first = '    /// Stage the exact child and only the existing peer rectangles'
    native = region(api, '    pub(crate) fn launcher_position(', first if first in api else '    fn position_window_now(')
    native += region(api, '    fn position_window_now(', '    pub fn bring_window_to_top(')
    server = server.replace('// NATIVE_POSITION', native)
    # Exercise the actual workspace writer selection, not an owner-aware substitute.
    tiles = region((wm/'workspace.rs').read_text(), 'for (window, rect, top) in &moves {', '\n            }')
    server = server.replace('// TILE_WRITES', tiles)
    tile = region((wm/'workspace.rs').read_text(), "struct LauncherTile<'a>", '#[allow(clippy::struct_field_names)]')
    # Transfer tests use no first tile; satisfy only the opaque staged-tree type.
    if 'crate::dwindle_tree::PreparedSplit' in tile:
        server += '\nmod dwindle_tree { pub struct PreparedSplit; }\n'
    server = server.replace('// LAUNCHER_TILE', '#[derive(Clone, Copy)]\n'+tile)
    server = server.replace('// FIRST_PLAN_FIELD', 'first_plan: None,' if 'first_plan:' in tile else '')
    server = server.replace('// NATIVE_CROSS', region((wm/'window.rs').read_text(),
                            '    pub(crate) fn launcher_cross_display(', '    pub fn move_to_area('))
    (out/'server.rs').write_text(server)
    sp.run(['rustc','--edition=2024',str(out/'server.rs'),'-o',str(out/'server')],check=True)
    cases = {
        # client result, creates, releases, WM resumes, reconciliations, destination
        **{name: ('ordinary',0,0,0,0,'None') for name in ['multi-normal-offline-unreadable','multi-onlycold-onlymulti-offline-unreadable','single-onlycold-onlysingle-offline-unreadable','cold-onlycold-offline','multi-onlymulti-offline','single-onlysingle-offline']},
        **{name: ('unavailable',0,0,0,0,'None') for name in ['cold-onlymulti-offline','single-onlycold-offline','multi-here-normal-offline']},
        **{f'single-here-cross-{kind}-{case}': (result,0,1,0,0,'None')
           for kind in ['tile','float'] for case,result in [('xfer-recover','visited'),('refused','unconfirmed'),('superseded','changed'),('writerstale','changed'),('shadowinput','changed')]},
        'single-here-cross-tile-xfer-no-second-write': ('visited',0,1,0,0,'None'),
        'single-here-tile-xfer-inplacewriter': ('unconfirmed',0,1,0,0,'None'),
        'single-here-cross-tile-xfer-projectiondrift': ('unconfirmed',0,1,0,0,'None'),
        'single-visit-inputturn': ('changed',0,1,0,0,'None'),
        'single-visit-owner': ('unsupported',0,0,0,0,'None'),
        'single-visit-ledgerturn': ('changed',0,1,0,0,'None'),
        **{f'single-here-cross-{kind}-busy': ('unconfirmed',0,1,0,0,'None') for kind in ['float','tile']},
        **{f'single-here-cross-tile-xfer-{why}': ('unconfirmed',0,1,0,0,'None') for why in ['layoutstale','sourceerror','desterror']},
        'cold': ('launched',1,1,1,0,'Some((1, 1))'),
        **{f'unknown-{v}': ('ordinary',0,0,0,0,'None') for v in ['cancelled','entrychanged','sourcechanged','lostmonitor','expired']},
        'cold-normal': ('ordinary',0,0,0,0,'None'),
        'cold-here-normal': ('launched',1,1,1,0,'Some((1, 1))'),
        'multi': ('launched',1,1,1,0,'Some((1, 1))'),
        'multi-visit': ('visited',0,1,0,1,'None'),
        'multi-here-visit': ('launched',1,1,1,0,'Some((1, 1))'),
        'multi-cross-aftergrant-focus': ('launched',1,1,1,0,'Some((1, 1))'),
        'multi-cross-aftergrant-focus-showthenfg': ('launched',1,1,1,0,'Some((1, 1))'),
        'multi-cross-aftergrant-focus-showthenfg-changedfg': ('launched',1,1,1,0,'Some((1, 1))'),
        'multi-cross-aftergrant-focus-showthenfg-oldroute': ('launched',1,1,1,0,'Some((1, 1))'),
        'multi-cross-aftergrant-focus-showthenfg-oldowner': ('launched',1,1,1,0,'Some((1, 1))'),
        'multi-cross-aftergrant-focus-afteruncloak-locked': ('unconfirmed',1,1,1,0,'Some((0, 0))'),
        'multi-cross-aftergrant-focus-afteruncloak': ('launched',1,1,1,0,'Some((1, 1))'),
        'multi-cross-aftergrant-focus-firstactivate': ('launched',1,1,1,0,'Some((1, 1))'),
        'multi-cross-aftergrant-focus-failedtile': ('unconfirmed',1,1,1,0,'Some((1, 1))'),
        'multi-cross-aftergrant-retire': ('unconfirmed',1,1,1,0,'Some((0, 0))'),
        'multi-cross-aftergrant-broker': ('unconfirmed',1,1,1,0,'None'),
        'multi-cross-aftergrant-focus-wronggeometry-secondroot': ('unconfirmed',1,1,1,0,'Some((1, 1))'),
        **{name: ('unsupported',0,0,0,0,'None') for name in ['single-tray-here','single-here-secondpid','single-here-owner']},
        'single': ('visited',0,1,0,1,'None'),
        **{name: ('ordinary',0,0,0,0,'None') for name in ['multi-normal','single-normal','cold-unknown','unknown-default']},
        **{name: ('visited',0,1,0,0,'None') for name in ['single-here-xfer','single-bring-xfer','single-cross-here-xfer','single-cross-deferred-here-xfer','single-cross-float-here-xfer']},
        **{f'single-here-cross-{kind}-{mode}': ('unconfirmed',0,1,0,0,'None') for kind in ['tile','float'] for mode in ['bounce-sourceerror','bounce','dstbounce','bounce-freshclick','bounce-reused-xfer','bounce-additional-xfer','bounce-oldslot-xfer','bounce-newslot-xfer','bounce-thirdscreen-xfer']},
        **{f'single-here-cross-{kind}-bounce-freshlaunch-xfer': ('visited',0,1,0,0,'None') for kind in ['tile','float']},
        'single-here-xfer-loss': ('unconfirmed',0,1,0,0,'None'),
        'single-here-xfer-lateclick': ('unconfirmed',0,1,0,0,'None'),
        **{name: ('unconfirmed',0,1,0,0,'None') for name in ['single-cross-here-xfer-unsettled','single-cross-deferred-newinput-here-xfer']},
        'single-here-xfer-denied': ('unconfirmed',0,1,0,0,'None'),
        **{f'single-here-{why}': ('unsupported',0,1,0,0,'None') for why in ['stack','rule','unownedhide']},
        **{f'single-here-{why}': ('changed',0,1,0,0,'None') for why in ['foreground','navigate','unplug','retire','replace','ambiguous','canvas']},
        'single-namedvisit': ('visited',0,1,0,1,'None'),
        'cold-namedvisit': ('unsupported',0,0,0,0,'None'),
        'single-alreadyhere': ('visited',0,1,0,0,'None'),
        'single-alreadyhere-ambiguous': ('changed',0,1,0,0,'None'),
        'unknown-alreadyhere': ('visited',0,1,0,0,'None'),
        'cold-unreadable': ('unsupported',0,0,0,0,'None'),
        'unknown-here': ('unsupported',0,0,0,0,'None'),
        'cold-unknown-here': ('unsupported',0,0,0,0,'None'),
        'cold-race': ('changed',1,0,0,0,'None'),
        'multi-rule': ('unconfirmed',1,1,1,0,'Some((0, 0))'),
        'multi-loss': ('unconfirmed',1,1,1,0,'Some((1, 1))'),
        'multi-visit-replace': ('changed',0,1,0,0,'None'),
        'multi-canvas': ('unconfirmed',1,1,0,0,'None'),
        **{f'multi-{change}': ('changed',1,1,0,0,'None') for change in ['navigate','retire','unplug','foreground']},
    }
    if selected := os.environ.get('OPEN_CASE'):
        cases = {selected: cases[selected]}
    for case,(result,creates,grants,resumes,visits,dest) in cases.items():
        rr,rw = os.pipe()
        with os.fdopen(rr,'rb') as incoming, os.fdopen(rw,'wb') as outgoing:
            client = sp.Popen([out/'client',case], stdin=incoming,stdout=sp.PIPE,stderr=sp.PIPE)
            server = sp.Popen([out/'server',case],stdin=client.stdout,stdout=outgoing,stderr=sp.PIPE)
        client.stdout.close()
        try:
            client.wait(timeout=5); server.wait(timeout=5)
        finally:
            for p in (client,server):
                if p.poll() is None: p.kill(); p.wait()
        c,s=client.stderr.read().decode(),server.stderr.read().decode()
        assert client.returncode==server.returncode==0,(case,c,s)
        assert f'result={result} creates={creates} released={grants}' in c,(case,c,s)
        if result=="ordinary": assert "pipe-attempt" not in c,(case,c,s)
        invalid = any(v in case for v in ['cancelled','entrychanged','sourcechanged','lostmonitor','expired'])
        ordinary = int(result=='ordinary' and not invalid)
        outcome = ('started' if ordinary else 'changed') if result=='ordinary' else result
        assert f'outcome={outcome} ordinary={ordinary}' in c,(case,c,s)
        assert f'starts={resumes} visits={visits}' in s and f'child={dest}' in s,(case,c,s)
        if case=='multi-canvas': assert 'current=0:1' in s, (case,c,s)
        if 'aftergrant-focus' in case:
            if 'showthenfg' in case:
                selected = 1 if case.endswith('showthenfg') else 0
                assert f'current={selected}:1' in s,(case,c,s)
            else:
                assert 'current=0:1' in s and 'foreground=99' in s,(case,c,s)
        if 'aftergrant' in case: assert 'target=Some((0, 0))' in s and 'physical=1 writes=0' in s,(case,c,s)
        if result=='launched': assert 'child_display=2' in s,(case,c,s)
        if 'wronggeometry' in case: assert 'child_display=1' in s,(case,c,s)
        if 'failedtile' in case: assert 'child_display=2' in s,(case,c,s)
        if visits: assert 'current=1:0' in s and 'foreground=11' in s,(case,c,s)
        if 'xfer' in case and (result=='visited' or 'loss' in case): assert 'current=1:1' in s and 'foreground=11' in s,(case,c,s)
        if 'lateclick' in case: assert 'foreground=99' in s,(case,c,s)
        if any(v in case for v in ['denied','unsettled','newinput']): assert 'foreground=21' in s,(case,c,s)
        if 'alreadyhere' in case and result=='visited': assert 'current=1:1' in s and 'foreground=11' in s,(case,c,s)
        if 'ambiguous' in case: assert 'current=0:1' in s and 'foreground=21' in s,(case,c,s)
        if result=='launched' and 'unknown' not in case: assert ' -multiInst -nosession' in c,(case,c)
        if 'unknown' in case or case=='cold-normal': assert '-multiInst' not in c,(case,c)
        print(case, result, s.strip())