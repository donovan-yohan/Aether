"""Run active CCD identity discovery, retry/publication and the JS appearance join on host."""
import json
from pathlib import Path
import subprocess
import tempfile

repo = Path(__file__).resolve().parents[2]
root = repo / 'engine/src/windows/system'
cpp = (root / 'displays.cpp').read_text()
hpp = (root / 'displays.hpp').read_text()


def span(text, start, end):
    left = text.index(start)
    return text[left:text.index(end, left)]


setup = span(cpp, 'this->refreshTimer.setSingleShot', 'this->countdownTimer.setInterval')
message = span(cpp, 'if (!self || !self->mLoaded)', '\n\t});')
methods = span(cpp, 'void Displays::refresh()', 'const Displays::Entry* Displays::find')
# Keep the actual CCD name queries, active-path filter, duplicate path, completeness
# decisions, emitted maps and publication. Omit unrelated mode/settings construction.
load = span(cpp, 'void Displays::load(bool notify)', '\n\tDisplayTopology all;')
load += span(cpp, 'std::vector<Entry> entries;', '\n\t\tconst auto sourceIndex')
load += '\n\t\tentries.push_back(std::move(entry));\n\t}\n'
load += span(cpp[cpp.index('this->mPrimaryName = primary;'):], 'this->mLoaded = true;', 'if (notify && changed)') + '}\n'
source = r'''#include <algorithm>
#include <cassert>
#include <functional>
#include <iostream>
#include <map>
#include <string>
#include <utility>
#include <vector>
#define emit
#define qCWarning(...) std::cerr
#define QStringLiteral(x) x
int GetLastError() { return 0; }
struct QString: std::string {
    using std::string::string;
    bool isEmpty() const { return empty(); }
    static QString fromWCharArray(const wchar_t* s){ std::wstring w(s); return {w.begin(),w.end()}; }
};
using QVariantMap = std::map<std::string,QString>;
struct QVariantList: std::vector<QVariantMap> {
    using vector::vector; bool isEmpty() const { return empty(); }
    void append(QVariantMap row){ push_back(std::move(row)); }
};
struct QTimer {
    std::function<void()> callback; int delay=-1; bool single=false;
    bool isActive() const { return delay>=0; }
    void start(int ms){ delay=ms; } void stop(){ delay=-1; }
    void setSingleShot(bool value){ single=value; } void timeout(){}
    void fire(){ assert(isActive() && single && callback); stop(); callback(); }
};
struct QObject { template<typename T> static void connect(QTimer* t,void(QTimer::*)(),T*,std::function<void()> f){ t->callback=f; } };
enum {ERROR_SUCCESS, QDC_ONLY_ACTIVE_PATHS, DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
      DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_PREFERRED_MODE};
constexpr int DISPLAYCONFIG_OUTPUT_TECHNOLOGY_OTHER=0, DISPLAYCONFIG_PATH_ACTIVE=1;
struct Header { int type,id; };
struct DISPLAYCONFIG_SOURCE_DEVICE_NAME { Header header; const wchar_t* viewGdiDeviceName=L""; };
struct DISPLAYCONFIG_TARGET_DEVICE_NAME { Header header; const wchar_t *monitorFriendlyDeviceName=L"", *monitorDevicePath=L""; int outputTechnology=0; };
struct DISPLAYCONFIG_TARGET_PREFERRED_MODE { Header header; int width,height; };
template<class T> void initHeader(T& t,int type,int,int id){ t.header={type,id}; }
struct Endpoint { int adapterId=0,id=0; };
struct Path { int flags; Endpoint sourceInfo,targetInfo; };
struct DisplayTopology { std::vector<Path> paths; };
int sourceKey(int,int id){return id;} int targetKey(int,int id){return id;}
QString connectorCode(int){return {};}
struct Entry {
    int id,sourceKey,adapterId,targetId,sourceId,preferredWidth=0,preferredHeight=0;
    QString name,monitorPath,connector,gdiName; bool active=false,builtIn=false;
};
// Synthetic CCD inputs; no dependency on installed displays. Preferred mode and
// friendly name are deliberately unavailable even when both join keys are valid.
std::string fault;
bool replacement=false;
int DisplayConfigGetDeviceInfo(Header* h){
    if(h->type==DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME){
        if(h->id==1 && fault=="source-name") return -1;
        reinterpret_cast<DISPLAYCONFIG_SOURCE_DEVICE_NAME*>(h)->viewGdiDeviceName =
            h->id==1 ? LR"(\\.\DISPLAY1)" : LR"(\\.\DISPLAY2)";
        return ERROR_SUCCESS;
    }
    if(h->type==DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME){
        if(h->id==1 && fault=="target-error") return -1;
        reinterpret_cast<DISPLAYCONFIG_TARGET_DEVICE_NAME*>(h)->monitorDevicePath = h->id==2 ?
            LR"(\\?\DISPLAY#PEER#B#{guid})" : fault=="empty-path" ? L"" : fault=="unsupported" ?
            L"not-pnp" : replacement ? LR"(\\?\DISPLAY#PANEL#A#{guid})" : LR"(\\?\DISPLAY#OLD#X#{guid})";
        return ERROR_SUCCESS;
    }
    assert(h->type==DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_PREFERRED_MODE); return -1;
}
struct Displays {
    bool mLoaded=false; int notifications=0; QVariantList mAppearanceTargets; QTimer refreshTimer;
    // Incomplete target comes first, followed by a healthy peer. Completeness must accumulate.
    DisplayTopology input{{{1,{0,1},{0,1}}, {1,{0,2},{0,2}}}};
    bool queryTopology(int,DisplayTopology& out){out=input; return fault!="topology";}
    void appearanceTargetsChanged(){++notifications;}
    void load(bool notify); void refresh();
    DECLS
    Displays(){ SETUP }
    void displayChange(){ auto* self=this; MESSAGE }
};
METHODS
LOAD
void snapshot(const char* phase,const Displays& d){
    std::cout << phase << '\n';
    for(auto& row:d.mAppearanceTargets) std::cout << '\t' << row.at("name") << '\t' << row.at("path") << '\n';
}
int main(int, char** argv){
    const std::string failure=argv[1]; Displays d;
    d.load(false); const auto initial=d.mAppearanceTargets; assert(initial.size()==2);
    fault=failure; d.displayChange(); assert(d.mAppearanceTargets.empty() && d.notifications==1);
    d.refreshTimer.fire(); // debounced event; only the retry clock can now recover
    snapshot("partial",d);
    assert(d.mAppearanceTargets.empty() && d.refreshTimer.delay==250);
    replacement=true; fault.clear(); d.refreshTimer.fire(); snapshot("recovered",d);
    const auto current=d.mAppearanceTargets;
    assert(current!=initial && d.notifications==2 && !d.refreshTimer.isActive());
    fault=failure; d.refresh(); assert(d.mAppearanceTargets.empty() && d.notifications==3);
    for(int ms : {250,500,1000}) { assert(d.refreshTimer.delay==ms); d.refreshTimer.fire(); }
    assert(!d.refreshTimer.isActive() && d.mAppearanceTargets.empty() && d.notifications==3);
    Displays cold; cold.load(false); assert(cold.mLoaded && cold.mAppearanceTargets.empty() && cold.notifications==0);
    fault.clear(); cold.refreshTimer.fire(); assert(cold.mAppearanceTargets==current && cold.notifications==1);
    fault=failure; d.displayChange(); d.refreshTimer.fire(); assert(d.refreshTimer.delay==250);
    fault.clear(); d.refresh(); assert(!d.refreshTimer.isActive() && d.mAppearanceTargets==current);
    d.scheduleRefresh(400); d.refresh(); assert(d.refreshTimer.delay==400); d.refreshTimer.fire();
    // A nonempty but unsupported identity is policy's decision, not a missing CCD read.
    fault="unsupported"; d.refresh(); snapshot("unsupported",d); assert(!d.refreshTimer.isActive());
    fault="empty-path"; d.input.paths[0].flags=0; d.refresh(); snapshot("inactive",d); assert(!d.refreshTimer.isActive());
    fault.clear(); d.input.paths[0].flags=1; d.input.paths.push_back(d.input.paths[0]);
    d.refresh(); snapshot("duplicate",d); assert(!d.refreshTimer.isActive());
}
'''
decls = span(hpp, 'void scheduleRefresh(', '[[nodiscard]] const Entry* find')
decls += '\n'.join(line for line in hpp.splitlines() if 'int mAppearanceRetry' in line)
source = (source.replace('DECLS', decls).replace('SETUP', setup).replace('MESSAGE', message)
          .replace('METHODS', methods).replace('LOAD', load))

# Feed the published maps (including duplicates), not a hand-written copy of them,
# to the same assignment() that WorkspaceProfiles.route calls.
consumer = r'''
const fs=require('node:fs'), vm=require('node:vm'), assert=require('node:assert/strict');
const policy=vm.createContext({});
vm.runInContext(fs.readFileSync(process.argv[1],'utf8').replace(/^\.pragma library\s*/,''),policy);
const states=JSON.parse(fs.readFileSync(0,'utf8'));
const screens=[String.raw`\\.\DISPLAY1`, String.raw`\\.\DISPLAY2`];
const ids=['PANEL-A','PEER-B'];
const wm=ids.map((deviceId,i)=>({name:`DISPLAY${i+1}`,aetherAppearance:{version:1,deviceId,slot:i+3}}));
for(const [phase,expected] of Object.entries({partial:[null,null], recovered:[3,4],
        unsupported:[null,4], inactive:[null,4], duplicate:[null,4]})) {
    const actual=screens.map(s=>policy.assignment(s,screens,states[phase],wm)?.slot ?? null);
    assert.deepEqual(actual,expected,phase);
}
'''
with tempfile.TemporaryDirectory() as tmp:
    file = Path(tmp) / 'discovery.cpp'
    file.write_text(source)
    binary = file.with_suffix('')
    subprocess.run(['clang++', '-std=c++20', file, '-o', binary], check=True)
    failures = []
    for case in ('topology', 'source-name', 'target-error', 'empty-path'):
        result = subprocess.run([binary, case], stdout=subprocess.PIPE, text=True)
        if result.returncode:
            failures.append((case, result.returncode))
            continue
        states = {}
        rows = None
        for line in result.stdout.splitlines():
            if line.startswith('\t'):
                assert rows is not None
                _, name, path = line.split('\t')
                rows.append({'name': name, 'path': path})
            else:
                rows = states[line] = []
        subprocess.run(['node', '-e', consumer, repo / 'shell/services/workspaceAppearancePolicy.js'],
                       input=json.dumps(states), text=True, check=True)
        print(f'{case}: recovery, cap, reset and assignment passed', flush=True)
    if failures:
        raise SystemExit(f'Failed discovery cases: {failures}')
