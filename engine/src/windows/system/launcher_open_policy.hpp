#pragma once
#include <QString>

namespace qs::windows::sys::launcherOpen {
enum class Capability { Unknown, IndependentWindow, SingleInstance };
enum class Action { Ordinary, NewHere, DuplicateHere, Visit, Bring, FocusOnlyHere, Refuse };

inline Action decide(Capability capability, bool running, const QString& mode, const QString& closed,
                     const QString& multi, const QString& single) {
    const bool primary = mode == "default";
    if (primary && capability == Capability::Unknown) return Action::Ordinary;
    const auto choice = primary ? (!running ? closed : capability == Capability::IndependentWindow ? multi : single) : mode;
    if (choice == "open") return Action::Ordinary;
    if (choice == "visit") return running ? Action::Visit : Action::Refuse;
    if (choice != "here") return Action::Refuse;
    if (!running) return capability == Capability::Unknown ? Action::Refuse : Action::NewHere;
    if (capability == Capability::IndependentWindow) return Action::DuplicateHere;
    if (capability == Capability::SingleInstance) return Action::Bring;
    return Action::FocusOnlyHere;
}
} // namespace qs::windows::sys::launcherOpen
