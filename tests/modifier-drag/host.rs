// Compile with: rustc --edition=2024 --test tests/modifier-drag/host.rs -o <private-output>
#[path = "../../aetherwm/komorebi/src/hypr/binds/drag_motion.rs"]
mod drag_motion;
#[path = "../../aetherwm/komorebi/src/modifier_drag_route.rs"]
mod modifier_drag_route;

#[path = "../../aetherwm/komorebi/src/placement_lane.rs"]
mod placement_lane;
