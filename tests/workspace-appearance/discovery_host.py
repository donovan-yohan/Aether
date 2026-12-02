"""Exercise the engine display-change callback, retry timer and publication on host."""
from pathlib import Path
import subprocess
import tempfile

root = Path(__file__).resolve().parents[2] / 'engine/src/windows/system'
cpp = (root / 'displays.cpp').read_text()
hpp = (root / 'displays.hpp').read_text()


def span(text, start, end):
    left = text.index(start)
    return text[left:text.index(end, left)]


# Replace CCD/property-list construction with controllable rows. Preserve the
# two actual failure branches, callback, timer binding and publication paths.
setup = span(cpp, 'this->refreshTimer.setSingleShot', 'this->countdownTimer.setInterval')
message = span(cpp, 'if (!self || !self->mLoaded)', '\n\t});')
methods = span(cpp, 'void Displays::refresh()', 'const Displays::Entry* Displays::find')
load = span(cpp, 'void Displays::load(bool notify)', '\n\tDisplayTopology all;')
load += 'QVariantList appearanceTargets{newRow}; bool validSources = sourceOK;\n'
load += cpp[cpp.index('this->mLoaded = true;', cpp.index('this->mPrimaryName = primary;')):cpp.index('if (notify && changed)')] + '}\n'
source = r'''#include <cassert>
#include <functional>
#include <iostream>
#include <utility>
#include <vector>
#define emit
#define qCWarning(...) std::cerr
int GetLastError() { return 0; }
struct QVariantList: std::vector<int> { using vector::vector; bool isEmpty() const { return empty(); } };
struct QTimer {
    std::function<void()> callback; int delay=-1; bool single=false;
    bool isActive() const { return delay>=0; }
    void start(int ms){ delay=ms; } void stop(){ delay=-1; }
    void setSingleShot(bool value){ single=value; } void timeout(){}
    void fire(){ assert(isActive() && single && callback); stop(); callback(); }
};
struct QObject { template<typename T> static void connect(QTimer* t,void(QTimer::*)(),T*,std::function<void()> f){ t->callback=f; } };
struct DisplayTopology{}; enum {QDC_ONLY_ACTIVE_PATHS};
struct Displays {
    bool topologyOK=true, sourceOK=true, mLoaded=false; int newRow=11, notifications=0;
    QVariantList mAppearanceTargets; QTimer refreshTimer;
    bool queryTopology(int,DisplayTopology&){return topologyOK;}
    void appearanceTargetsChanged(){++notifications;}
    void load(bool notify); void refresh();
    DECLS
    Displays(){ SETUP }
    void displayChange(){ auto* self=this; MESSAGE }
};
METHODS
LOAD
int main(int, char** argv){
    Displays d; auto& healthy = std::string(argv[1])=="topology" ? d.topologyOK : d.sourceOK;
    d.load(false); assert(d.mAppearanceTargets == QVariantList{11});
    healthy=false; d.displayChange(); assert(d.mAppearanceTargets.empty() && d.notifications==1);
    d.refreshTimer.fire(); // debounced display event sees an incomplete topology
    assert(d.mAppearanceTargets.empty() && d.refreshTimer.isActive());
    d.newRow=22; healthy=true; d.refreshTimer.fire();
    assert(d.mAppearanceTargets == QVariantList{22} && d.notifications==2 && !d.refreshTimer.isActive());
    healthy=false; d.refresh(); assert(d.mAppearanceTargets.empty() && d.notifications==3);
    for(int ms : {250,500,1000}) { assert(d.refreshTimer.delay==ms); d.refreshTimer.fire(); }
    assert(!d.refreshTimer.isActive() && d.mAppearanceTargets.empty() && d.notifications==3);
    // Initial failed discovery must recover even if no display event has ever fired.
    Displays cold; cold.topologyOK=d.topologyOK; cold.sourceOK=d.sourceOK;
    cold.load(false); assert(cold.mLoaded && cold.mAppearanceTargets.empty() && cold.notifications==0);
    cold.topologyOK=cold.sourceOK=true; cold.refreshTimer.fire();
    assert(cold.mAppearanceTargets==QVariantList{11} && cold.notifications==1);
    // A new event gets a fresh budget; an explicit successful refresh cancels a pending retry.
    d.displayChange(); d.refreshTimer.fire(); assert(d.refreshTimer.delay==250);
    healthy=true; d.refresh(); assert(!d.refreshTimer.isActive() && d.mAppearanceTargets==QVariantList{22});
    // An ordinary scheduled display-settle refresh is not canceled by a successful read.
    d.scheduleRefresh(400); d.refresh(); assert(d.refreshTimer.delay==400);
    std::cout << argv[1] << ": recovery, cap, reset, no stale rows passed\n";
}
'''
decls = span(hpp, 'void scheduleRefresh(', '[[nodiscard]] const Entry* find')
# Keep the production retry state initializer when present; the predecessor
# has neither a retry field nor helper declarations.
decls += '\n'.join(line for line in hpp.splitlines() if 'int mAppearanceRetry' in line)
source = (source.replace('DECLS', decls).replace('SETUP', setup).replace('MESSAGE', message)
          .replace('METHODS', methods).replace('LOAD', load))
with tempfile.TemporaryDirectory() as tmp:
    file = Path(tmp) / 'discovery.cpp'
    file.write_text(source)
    binary = file.with_suffix('')
    subprocess.run(['clang++', '-std=c++20', file, '-o', binary], check=True)
    results = [subprocess.run([binary, case]).returncode for case in ('topology', 'source-name')]
    assert results == [0, 0], results
