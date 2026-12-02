#pragma once

namespace qs::windows::sys::launcherOpen {
enum class Capability { Unknown, IndependentWindow, SingleInstance };
enum class Action { NewHere, NewNormal, DuplicateHere, Visit, FocusOnlyHere, Stay, Refuse };

constexpr Action decide(Capability capability, bool running, bool here, bool closedHere,
                        bool multiNewHere, bool singleVisit) {
    // An unclassified cold executable can itself be a broker for another image.
    // Never make that activation as the explicit, location-preserving action.
    if (!running && here && capability == Capability::Unknown) return Action::Refuse;
    if (!running) return here || closedHere ? Action::NewHere : Action::NewNormal;
    if (capability == Capability::IndependentWindow)
        return here || multiNewHere ? Action::DuplicateHere : Action::Visit;
    if (here) return Action::FocusOnlyHere;
    if (capability == Capability::SingleInstance && !singleVisit) return Action::Stay;
    // Unknown has no duplicate verb. Open can visit a proven running window,
    // independently of the single-instance preference. Never guess a launch.
    return Action::Visit;
}
} // namespace qs::windows::sys::launcherOpen