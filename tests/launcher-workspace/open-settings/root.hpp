#pragma once
#include "settings/rootnode.hpp"
#include "launcherconfig.hpp"
namespace caelestia::shell::config {
// The real global root also hosts unrelated panels and toaster dependencies.
class FixtureRoot : public settings::RootNode {
    CONFIG_NODE_NO_CTOR(FixtureRoot, settings::RootNode)
    CONFIG_SUBOBJECT(LauncherConfig, launcher)
public:
    explicit FixtureRoot(const QString& file): RootNode(false, file, nullptr) {}
};
}
