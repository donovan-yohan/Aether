'''Exercise the actual Rust IPC model on a non-Windows host without a WM or Win32.'''
import argparse
from pathlib import Path
import subprocess

repo = Path(__file__).resolve().parents[2]
parser = argparse.ArgumentParser()
parser.add_argument('output', type=Path)
parser.add_argument('--predecessor-control', action='store_true')
args = parser.parse_args()
out = args.output.resolve()
(out / 'src').mkdir(parents=True)
path = 'aetherwm/komorebi/src/hypr/ipc.rs'
current = (repo / path).read_text()
source = subprocess.check_output(['git', 'show', '8ee7f3463f51f33c0b6e85ee3ae85b221783a1e3:' + path], cwd=repo, text=True) if args.predecessor_control else current
model = source[source.index('/// one workspace id block'):source.index('// -------------------------------------------------------------------------------------------- sockets')]
start = model.index('    fn from_wm_state(')
end = model.index('    pub fn ws_name', start)
model = model[:start] + model[end:]
tests = current[current.index('#[cfg(test)]\nmod tests {'):current.index('    #[test]\n    fn requests_without_wm()')] + '}\n'
(out / 'Cargo.toml').write_text('[package]\nname = "workspace-appearance-wm-host"\nversion = "0.1.0"\nedition = "2024"\n[dependencies]\nserde_json = "1"\n')
(out / 'src' / 'lib.rs').write_text('''#![allow(dead_code)]
use serde_json::{Value, json};
mod special {
    pub fn canvas_snapshot() -> (Vec<isize>, Option<(usize, usize)>) { (vec![], None) }
    pub fn workspaces() -> Vec<(i64, String, usize, usize)> { vec![] }
    pub fn shown_on(_: usize) -> Option<(i64, String)> { None }
}
mod extra {
    pub fn pinned_list() -> Vec<isize> { vec![] }
    pub fn is_pinned(_: isize) -> bool { false }
    pub fn tags(_: isize) -> Vec<String> { vec![] }
}
mod actions {
    pub fn is_pseudo(_: isize) -> bool { false }
    pub fn swallowing(_: isize) -> Option<isize> { None }
}
mod monitors {
    pub fn refresh_rate(_: &str) -> u32 { 60 }
    pub fn mode_strings(_: &str) -> Vec<String> { vec![] }
}
mod windows_api {
    #[derive(Default)]
    pub struct Rect { pub left: i32, pub top: i32, pub right: i32, pub bottom: i32 }
    pub struct WindowsApi;
    impl WindowsApi {
        pub fn is_window(_: isize) -> bool { false }
        pub fn window_rect(_: isize) -> Result<Rect, ()> { Err(()) }
        pub fn window_text_w(_: isize) -> Result<String, ()> { Err(()) }
        pub fn foreground_window() -> Result<isize, ()> { Err(()) }
        pub fn window_thread_process_id(_: isize) -> (u32, u32) { (0, 0) }
    }
}
pub struct Window;
impl Window {
    fn from(_: isize) -> Self { Self }
    fn exe(&self) -> Result<String, ()> { Err(()) }
}
mod ipc {
    use super::{Value, json};
''' + model + tests + '}\n')
subprocess.run(['cargo', '+stable', 'test', '--offline', '--quiet'], cwd=out, check=True)
