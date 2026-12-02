"""Run startup observation and attachment with synthetic Win32 enumeration results."""
from pathlib import Path
import os
import subprocess
import tempfile

src = Path(os.environ.get('AETHER_PROBE_SOURCE', Path(__file__).resolve().parents[2])) / 'aetherwm/komorebi/src'


def span(path, start, end):
    text = (src / path).read_text()
    left = text.index(start)
    return text[left:text.index(end, left)]


has_inventory = (src / 'hypr/display_layout.rs').exists()
api = span('windows_api.rs', '    pub(crate) fn monitor_device_ids(' if has_inventory else '    pub fn load_monitor_information(', '    pub fn enum_windows(')
record = span('monitor_reconciliator/mod.rs', 'pub(crate) fn record_duplicate_serials(', 'fn observed_displays(') if has_inventory else ''
stable = span('hypr/display_layout.rs', 'pub(crate) fn stable_id(', 'impl Selector') if has_inventory else ''
has_hint = 'pub(crate) enum DisplayPreferenceMatch' in (src / 'monitor.rs').read_text()
preference = span('monitor.rs', '#[derive(Clone, Copy)]\npub(crate) enum DisplayPreferenceMatch', 'impl Monitor {\n    pub fn new(') if has_hint else ''
reconciler = (src / 'monitor_reconciliator/mod.rs').read_text()
cache_insert = reconciler.split('pub fn insert_in_monitor_cache(', 1)[1].split('\n}\n', 1)[0]
cache_insert = 'pub fn insert_in_monitor_cache(' + cache_insert + '\n}'
has_cache = 'struct MonitorCache {' in reconciler
cache_types = span('monitor_reconciliator/mod.rs', 'type WindowOwners =', 'static MONITOR_CACHE:') if has_cache else ''
# Both actual config-selection/application loops, including cache publication.
static_config = (src / 'static_config.rs').read_text()
def config_loop(method):
    text = static_config.split(f'    pub fn {method}(', 1)[1]
    return text[text.index('        let configs_with_preference'):text.index('        wm.enforce_workspace_rules()?;')]

# The production methods run unchanged. Only enumeration, monitor construction,
# the ring container and preference storage use host leaves.
source = r'''#![allow(dead_code)]
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{Mutex, MutexGuard};
mod eyre { pub type Result<T> = std::result::Result<T, ()>; }
struct Lock<T>(Mutex<T>);
impl<T> Lock<T> {
    fn new(value:T)->Self { Self(Mutex::new(value)) }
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
mod monitor_reconciliator {use super::*; RECORD
    use super::Lock as Mutex;
    pub(super) static MONITOR_CACHE: std::sync::OnceLock<Mutex<HashMap<String,Monitor>>> = std::sync::OnceLock::new();
    INSERT_CACHE
}
fn cache() -> &'static Lock<HashMap<String,Monitor>> {
    monitor_reconciliator::MONITOR_CACHE.get_or_init(|| Lock::new(HashMap::new()))
}
static WORKSPACE_MATCHING_RULES: Lock<Vec<WorkspaceMatchingRule>> = Lock(Mutex::new(vec![]));
struct WorkspaceMatchingRule { monitor_index:usize, workspace_index:usize, matching_rule:(), initial_only:bool }
type Rect=u32;
#[derive(Clone,Copy)] enum DefaultLayout { Scrolling, Columns }
#[derive(Default,Clone)] struct WorkspaceConfig { layout:Option<DefaultLayout>, workspace_rules:Option<Vec<()>>, initial_workspace_rules:Option<Vec<()>> }
#[derive(Default,Clone)] struct Workspace;
impl Workspace { fn load_static_config(&mut self,_:&WorkspaceConfig,_:Option<&()>)->eyre::Result<()>{Ok(())} }
#[derive(Default)] struct Config { monitors: Option<Vec<MonitorConfig>>, layout_defaults:Option<()> }
#[derive(Default)] struct MonitorConfig { workspaces:Vec<WorkspaceConfig>, work_area_offset:Option<Rect>,window_based_work_area_offset:Option<Rect>,window_based_work_area_offset_limit:Option<isize>,container_padding:Option<i32>,workspace_padding:Option<i32>,wallpaper:Option<()>,floating_layer_behaviour:Option<()> }
mod tracing { macro_rules! ignored { ($($t:tt)*) => {} } pub(crate) use ignored as warn; }
#[derive(Clone,Default)]
struct Monitor { id:isize, size:u32, name:String, device_id:String, serial_number_id:Option<String>, startup_preference_serial:Option<String>, workspaces:Vec<Workspace>, work_area_offset:Option<Rect>,window_based_work_area_offset:Option<Rect>,window_based_work_area_offset_limit:isize,container_padding:Option<i32>,workspace_padding:Option<i32>,wallpaper:Option<()>,floating_layer_behaviour:Option<()> }
impl Monitor {
    fn ensure_workspace_count(&mut self,n:usize) { self.workspaces.resize(n,Workspace); }
    fn update_workspaces_globals(&mut self,_:Option<Rect>) {}
    fn workspaces_mut(&mut self)->&mut Vec<Workspace>{&mut self.workspaces}
    fn placeholder() -> Monitor { unreachable!("no preferred slots") } }
mod monitor { use super::*; PREFERENCE
    pub fn new(id:isize,size:u32,_:u32,name:String,_:String,device_id:String,serial_number_id:Option<String>)->Monitor {
        Monitor{id,size,name,device_id,serial_number_id,..Monitor::default()}
    }
}
#[derive(Default)] struct Ring(VecDeque<Monitor>);
impl Ring { fn elements(&self)->&VecDeque<Monitor>{&self.0} fn elements_mut(&mut self)->&mut VecDeque<Monitor>{&mut self.0} }
#[derive(Default)] struct WindowManager { monitors:Ring, display_layout_inventory:Vec<hypr::display_layout::Identity>,
    monitor_usr_idx_map: HashMap<usize,usize>, work_area_offset:Option<Rect> }
impl WindowManager { fn monitors(&self)->&VecDeque<Monitor>{&self.monitors.0} fn monitors_mut(&mut self)->&mut VecDeque<Monitor>{&mut self.monitors.0} }
fn postload(wm:&mut WindowManager, mut value:Config)->eyre::Result<()> { POSTLOAD Ok(()) }
fn reload(wm:&mut WindowManager, value:Config)->eyre::Result<()> { RELOAD Ok(()) }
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
#[test] fn unique_partial_serial_keeps_startup_monitor_index_preference() {
    DISPLAY_INDEX_PREFERENCES.write().insert(0,"B-serial".into());
    let first=device(1,"#A#1#end");
    let mut second=device(2,"#B#2#end").unwrap(); second.serial_number_id=Some("B-serial".into());
    let wm=observe(vec![first,Ok(second),Err(())]);
    let id=wm.monitors.0[wm.monitor_usr_idx_map[&0]].id;
    eprintln!("ring order: {:?}; index 0 handle: {id}",wm.monitors.0.iter().map(|m|m.id).collect::<Vec<_>>());
    assert_eq!(id,2,"configured monitor index 0 now resolves to the wrong display");
    assert_eq!(wm.monitors.0[0].id,2,"startup workspace order drifted");
}
fn check_static_config(apply:fn(&mut WindowManager,Config)->eyre::Result<()>) {
    // Preference appears after startup: slot 0 is physically A. The actual
    // selector (not ring order) must give B config 0 and A the fallback 1.
    DISPLAY_INDEX_PREFERENCES.write().clear(); DUPLICATE_MONITOR_SERIAL_IDS.write().clear(); cache().lock().clear();
    let a=device(1,"#A#1#end"); let mut b=device(2,"#B#2#end").unwrap(); b.serial_number_id=Some("B-serial".into());
    let mut wm=observe(vec![a,Ok(b),Err(())]);
    DISPLAY_INDEX_PREFERENCES.write().insert(0,"B-serial".into());
    let configs=|n| MonitorConfig {container_padding:Some(n),workspaces:vec![WorkspaceConfig::default()],..Default::default()};
    apply(&mut wm,Config{monitors:Some(vec![configs(50),configs(19)]),..Default::default()}).unwrap();
    assert_eq!(wm.monitors().iter().map(|m|(m.id,m.container_padding)).collect::<Vec<_>>(),[(1,Some(19)),(2,Some(50))]);
    #[cfg(preference_hint)] {
        assert!(cache().lock().is_empty(), "provisional match published cache authority");
        // A path match can still cache, but cannot retain a startup selector.
        DISPLAY_INDEX_PREFERENCES.write().insert(0,"B-2".into());
        apply(&mut wm,Config{monitors:Some(vec![configs(77),configs(21)]),..Default::default()}).unwrap();
        let entries = cache().lock();
        let captured = &entries["B-2"];
        assert_eq!((captured.id,captured.container_padding), (2,Some(77)));
        assert!(captured.serial_number_id.is_none() && captured.startup_preference_serial.is_none());
    }
    DISPLAY_INDEX_PREFERENCES.write().clear();
}
#[test] fn postload_selects_partial_serial_config(){ check_static_config(postload); }
#[test] fn reload_selects_partial_serial_config(){ check_static_config(reload); }
#[cfg(inventory)] #[test] fn incomplete_sample_cannot_poison_later_serials() {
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
#[cfg(preference_hint)] #[test] fn partial_collisions_and_aliased_handles_cannot_select_a_serial_preference() {
    const SERIAL: &str = "B-serial";
    let b = |id,path| { let mut d=device(id,path).unwrap(); d.serial_number_id=Some(SERIAL.into()); Ok(d) };
    DISPLAY_INDEX_PREFERENCES.write().insert(0,SERIAL.into());
    for rows in [vec![device(1,"#A#1#end"),b(2,"#B#2#end"),b(3,"#C#3#end"),Err(())],
                 vec![device(1,"#A#1#end"),b(2,"#B#2#end"),device(2,"#C#3#end"),Err(())]] {
        let wm=observe(rows);
        assert_eq!(wm.monitors()[wm.monitor_usr_idx_map[&0]].id,1);
        assert!(!DUPLICATE_MONITOR_SERIAL_IDS.read().iter().any(|s| s==SERIAL));
    }
    observe(vec![b(2,"#B#2#end"),b(3,"#C#3#end")]);
    assert!(DUPLICATE_MONITOR_SERIAL_IDS.read().iter().any(|s| s==SERIAL));
    let wm=observe(vec![device(1,"#A#1#end"),b(2,"#B#2#end"),Err(())]);
    assert_eq!(wm.monitors()[wm.monitor_usr_idx_map[&0]].id,1);
    DISPLAY_INDEX_PREFERENCES.write().clear(); DUPLICATE_MONITOR_SERIAL_IDS.write().clear();
}
#[cfg(inventory)] #[test] fn unknown_ids_only_deduplicate_by_handle() {
    let wm=observe(vec![device(1,""),device(2,""),device(2,""),device(3,"#P#3#end"),device(4,"#P#3#end")]);
    assert_eq!(wm.monitors.0.iter().map(|m|m.id).collect::<Vec<_>>(), [1,2,3]);
    assert_eq!(wm.display_layout_inventory.len(),5);
}
'''.replace('STABLE', stable).replace('RECORD', record).replace('INSERT_CACHE', cache_insert).replace('API', api).replace(' PREFERENCE', ' '+preference).replace('POSTLOAD', config_loop('postload')).replace('RELOAD', config_loop('reload'))
if has_cache:
    source = source.replace('mod monitor_reconciliator {', cache_types + '\nmod monitor_reconciliator {')
    source = source.replace('HashMap<String,Monitor>', 'MonitorCache').replace('Lock::new(HashMap::new())', 'Lock::new(MonitorCache::default())')
    source = source.replace('cache().lock().clear()', 'cache().lock().entries.clear()').replace('cache().lock().is_empty()', 'cache().lock().entries.is_empty()').replace('&entries["B-2"]', '&entries.entries["B-2"].monitor')
with tempfile.TemporaryDirectory() as tmp:
    path = Path(tmp) / 'startup.rs'
    path.write_text(source)
    binary = path.with_suffix('')
    subprocess.run(['rustc', '+stable', '--edition=2024', '--test', *(['--cfg','inventory'] if has_inventory else []), *(['--cfg','preference_hint'] if has_hint else []), path, '-o', binary], check=True)
    subprocess.run([binary, '--test-threads=1'], check=True)
