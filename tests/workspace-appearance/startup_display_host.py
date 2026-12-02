"""Run startup observation and attachment with synthetic Win32 enumeration results."""
from pathlib import Path
import subprocess
import tempfile

src = Path(__file__).resolve().parents[2] / 'aetherwm/komorebi/src'


def span(path, start, end):
    text = (src / path).read_text()
    left = text.index(start)
    return text[left:text.index(end, left)]


api = span('windows_api.rs', '    pub(crate) fn monitor_device_ids(', '    pub fn enum_windows(')
record = span('monitor_reconciliator/mod.rs', 'pub(crate) fn record_duplicate_serials(', 'fn observed_displays(')
stable = span('hypr/display_layout.rs', 'pub(crate) fn stable_id(', 'impl Selector')
# The production methods run unchanged. Only enumeration, monitor construction,
# the ring container and preference storage use host leaves.
source = r'''#![allow(dead_code)]
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{Mutex, MutexGuard};
mod eyre { pub type Result<T> = std::result::Result<T, ()>; }
struct Lock<T>(Mutex<T>);
impl<T> Lock<T> {
    fn lock(&self) -> MutexGuard<'_, T> { self.0.lock().unwrap() }
    fn read(&self) -> MutexGuard<'_, T> { self.lock() }
    fn write(&self) -> MutexGuard<'_, T> { self.lock() }
}
static DUPLICATE_MONITOR_SERIAL_IDS: Lock<Vec<String>> = Lock(Mutex::new(vec![]));
static DISPLAY_INDEX_PREFERENCES: Lock<BTreeMap<usize,String>> = Lock(Mutex::new(BTreeMap::new()));
static MONITOR_INDEX_PREFERENCES: Lock<BTreeMap<usize,u32>> = Lock(Mutex::new(BTreeMap::new()));
static INPUT: Mutex<Vec<Result<win32_display_data::Device,()>>> = Mutex::new(vec![]);
mod win32_display_data {
    pub struct Device { pub device_path:String, pub hmonitor:isize, pub device_name:String,
        pub serial_number_id:Option<String>, pub size:u32, pub work_area_size:u32 }
    pub fn connected_displays_all() -> impl Iterator<Item=Result<Device,()>> {
        std::mem::take(&mut *super::INPUT.lock().unwrap()).into_iter()
    }
}
mod hypr { pub mod display_layout { STABLE
    pub struct Identity {pub handle:isize,pub device:String,pub serial:Option<String>}
} }
mod monitor_reconciliator {use super::*; RECORD }
struct Monitor { id:isize, size:u32, name:String, device_id:String, serial_number_id:Option<String> }
impl Monitor { fn placeholder() -> Monitor { unreachable!("no preferred slots") } }
mod monitor { use super::*;
    pub fn new(id:isize,size:u32,_:u32,name:String,_:String,device_id:String,serial_number_id:Option<String>)->Monitor {
        Monitor{id,size,name,device_id,serial_number_id}
    }
}
#[derive(Default)] struct Ring(VecDeque<Monitor>);
impl Ring { fn elements(&self)->&VecDeque<Monitor>{&self.0} fn elements_mut(&mut self)->&mut VecDeque<Monitor>{&mut self.0} }
#[derive(Default)] struct WindowManager { monitors:Ring, display_layout_inventory:Vec<hypr::display_layout::Identity>,
    monitor_usr_idx_map: HashMap<usize,usize> }
struct WindowsApi;
impl WindowsApi { API }
fn device(id:isize,path:&str)->Result<win32_display_data::Device,()> {
    Ok(win32_display_data::Device{hmonitor:id,device_name:format!("D{id}"),device_path:path.into(),
        serial_number_id:Some("S".into()),size:1,work_area_size:1})
}
fn observe(rows:Vec<Result<win32_display_data::Device,()>>)->WindowManager {
    *INPUT.lock().unwrap()=rows;
    let mut wm=WindowManager::default(); WindowsApi::load_monitor_information(&mut wm).unwrap(); wm
}
#[test] fn incomplete_sample_cannot_poison_later_serials() {
    let (a,b)=("#A#1#end", "#B#2#end");
    let wm=observe(vec![device(1,a),device(2,b),Err(())]);
    assert_eq!(wm.monitors.0.len(),2); assert!(wm.display_layout_inventory.is_empty());
    assert!(DUPLICATE_MONITOR_SERIAL_IDS.read().is_empty(), "partial sample recorded a permanent collision");
    let wm=observe(vec![device(1,a),device(1,b),device(2,b)]);
    assert!(DUPLICATE_MONITOR_SERIAL_IDS.read().is_empty()); assert_eq!(wm.display_layout_inventory.len(),3);
    let wm=observe(vec![device(1,a)]); assert_eq!(wm.monitors.0[0].serial_number_id.as_deref(), Some("S"));
    let wm=observe(vec![device(1,a),device(2,b)]);
    assert_eq!(*DUPLICATE_MONITOR_SERIAL_IDS.read(), ["S"]); assert!(wm.monitors.0.iter().all(|m|m.serial_number_id.is_none()));
}
#[test] fn unknown_ids_only_deduplicate_by_handle() {
    let wm=observe(vec![device(1,""),device(2,""),device(2,""),device(3,"#P#3#end"),device(4,"#P#3#end")]);
    assert_eq!(wm.monitors.0.iter().map(|m|m.id).collect::<Vec<_>>(), [1,2,3]);
    assert_eq!(wm.display_layout_inventory.len(),5);
}
'''.replace('STABLE', stable).replace('RECORD', record).replace('API', api)
with tempfile.TemporaryDirectory() as tmp:
    path = Path(tmp) / 'startup.rs'
    path.write_text(source)
    binary = path.with_suffix('')
    subprocess.run(['rustc', '+stable', '--edition=2024', '--test', path, '-o', binary], check=True)
    subprocess.run([binary, '--test-threads=1'], check=True)
