#!/usr/bin/env python3
"""Run the shipping Qt transmitter against the shipping Rust receiver on private pipes (macOS)."""
import json
import os
from pathlib import Path
import subprocess as sp
import tempfile

root = Path(__file__).resolve().parents[2]
fixtures = Path(__file__).resolve().parent
engine = root / 'engine/src/windows/system'
wm = root / 'aetherwm/komorebi/src'
qt = Path(os.environ['QT_ROOT']).resolve()
lib = qt / 'lib'

def region(s, start, end):
    i = s.index(start)
    return s[i:s.index(end, i)]

with tempfile.TemporaryDirectory(prefix='open-wire-') as private:
    out = Path(private)
    src = (engine / 'temporary_app_launch.cpp').read_text()
    client = (fixtures / 'open-client.cpp').read_text().replace('\n// ADAPTER\n', '\n'+region(src, 'using launcherOpen::Action;', '// Retain query')+'\n').replace('\n// TRANSMITTER\n', '\n'+region(src, 'QString launch(', '\n} // namespace')+'\n')
    (out/'client.cpp').write_text(client)
    sp.run(['c++','-std=c++20',f'-F{lib}',f'-I{lib}/QtCore.framework/Headers',f'-I{engine}',str(out/'client.cpp'),'-framework','QtCore',f'-Wl,-rpath,{lib}','-o',str(out/'client')],check=True)
    server = (fixtures/'open-server.rs').read_text()
    for key, file in [('POLICY','hypr/launch_workspace_policy.rs'),('IDENTITY','modifier_drag_route.rs'),('OPEN_MODULE','hypr/launcher_open.rs')]:
        server = server.replace(json.dumps(key), json.dumps(str(wm/file),ensure_ascii=False))
    (out/'server.rs').write_text(server)
    sp.run(['rustc','--edition=2024',str(out/'server.rs'),'-o',str(out/'server')],check=True)
    cases = {
        # client result, creates, releases, WM resumes, reconciliations, destination
        'cold': ('launched',1,1,1,0,'Some((1, 1))'),
        'cold-normal': ('started',1,1,1,0,'Some((0, 0))'),
        'cold-here-normal': ('launched',1,1,1,0,'Some((1, 1))'),
        'multi': ('launched',1,1,1,0,'Some((1, 1))'),
        'multi-visit': ('visited',0,1,0,1,'None'),
        'multi-here-visit': ('launched',1,1,1,0,'Some((1, 1))'),
        'single': ('visited',0,1,0,1,'None'),
        'single-stay': ('stay',0,0,0,0,'None'),
        'single-here-stay': ('unsupported',0,0,0,0,'None'),
        'single-alreadyhere': ('visited',0,1,0,0,'None'),
        'single-alreadyhere-ambiguous': ('changed',0,1,0,0,'None'),
        'unknown-alreadyhere': ('visited',0,1,0,0,'None'),
        'cold-unreadable': ('unsupported',0,0,0,0,'None'),
        'unknown-stay': ('visited',0,1,0,1,'None'),
        'unknown-here': ('unsupported',0,0,0,0,'None'),
        'cold-unknown-here': ('unsupported',0,0,0,0,'None'),
        'cold-unknown': ('launched',1,1,1,0,'Some((1, 1))'),
        'cold-race': ('changed',1,0,0,0,'None'),
        'multi-rule': ('unconfirmed',1,1,1,0,'Some((0, 0))'),
        'multi-loss': ('unconfirmed',1,1,1,0,'Some((1, 1))'),
        'multi-visit-replace': ('changed',0,1,0,0,'None'),
        'multi-canvas': ('unconfirmed',1,1,0,0,'None'),
        **{f'multi-{change}': ('changed',1,1,0,0,'None') for change in ['navigate','retire','unplug','foreground']},
    }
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
        assert f'starts={resumes} visits={visits}' in s and f'child={dest}' in s,(case,c,s)
        if case=='multi-canvas': assert 'current=0:1' in s, (case,c,s)
        if visits: assert 'current=1:0' in s and 'foreground=11' in s,(case,c,s)
        if 'alreadyhere' in case and result=='visited': assert 'current=0:1' in s and 'foreground=11' in s,(case,c,s)
        if 'ambiguous' in case: assert 'current=0:1' in s and 'foreground=21' in s,(case,c,s)
        if result=='launched' and 'unknown' not in case: assert ' -multiInst -nosession' in c,(case,c)
        if 'unknown' in case or case=='cold-normal': assert '-multiInst' not in c,(case,c)
        print(case, result, s.strip())
