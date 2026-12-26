#![warn(clippy::all)]
#![allow(
    clippy::missing_errors_doc,
    clippy::redundant_pub_crate,
    clippy::significant_drop_tightening,
    clippy::significant_drop_in_scrutinee,
    clippy::doc_markdown
)]

use std::env::temp_dir;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
#[cfg(feature = "deadlock_detection")]
use std::time::Duration;

use clap::Parser;
use clap::ValueEnum;
use color_eyre::eyre;
use color_eyre::eyre::bail;
use komorebi::replace_env_in_path;
use parking_lot::Mutex;
#[cfg(feature = "deadlock_detection")]
use parking_lot::deadlock;
use serde::Deserialize;
use sysinfo::Process;
use sysinfo::ProcessesToUpdate;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;

use komorebi::CUSTOM_FFM;
use komorebi::DATA_DIR;
use komorebi::HOME_DIR;
use komorebi::INITIAL_CONFIGURATION_LOADED;
use komorebi::SESSION_ID;
use komorebi::border_manager;
use komorebi::focus_manager;
use komorebi::load_configuration;
use komorebi::monitor_reconciliator;
use komorebi::process_command::listen_for_commands;
use komorebi::process_command::listen_for_commands_tcp;
use komorebi::process_command::listen_for_configuration;
use komorebi::process_event::listen_for_events;
use komorebi::process_movement::listen_for_movements;
use komorebi::quit;
use komorebi::reaper;
use komorebi::stackbar_manager;
use komorebi::static_config::StaticConfig;
use komorebi::theme_manager;
use komorebi::transparency_manager;
use komorebi::window_manager::WindowManager;
use komorebi::windows_api::WindowsApi;
use komorebi::winevent_listener;

fn setup(log_level: LogLevel) -> eyre::Result<(WorkerGuard, WorkerGuard)> {
    if std::env::var("RUST_LIB_BACKTRACE").is_err() {
        unsafe {
            std::env::set_var("RUST_LIB_BACKTRACE", "1");
        }
    }

    color_eyre::install()?;

    if std::env::var("RUST_LOG").is_err() {
        unsafe {
            std::env::set_var(
                "RUST_LOG",
                match log_level {
                    LogLevel::Error => "error",
                    LogLevel::Warn => "warn",
                    LogLevel::Info => "info",
                    LogLevel::Debug => "debug",
                    LogLevel::Trace => "trace",
                },
            );
        }
    }

    let appender = tracing_appender::rolling::daily(std::env::temp_dir(), "komorebi_plaintext.log");
    let color_appender = tracing_appender::rolling::daily(std::env::temp_dir(), "komorebi.log");
    let (non_blocking, guard) = tracing_appender::non_blocking(appender);
    let (color_non_blocking, color_guard) = tracing_appender::non_blocking(color_appender);

    tracing::subscriber::set_global_default(
        tracing_subscriber::fmt::Subscriber::builder()
            .with_env_filter(EnvFilter::from_default_env())
            .finish()
            .with(
                tracing_subscriber::fmt::Layer::default()
                    .with_writer(non_blocking)
                    .with_ansi(false),
            )
            .with(
                tracing_subscriber::fmt::Layer::default()
                    .with_writer(color_non_blocking)
                    .with_ansi(true),
            ),
    )?;

    // https://github.com/tokio-rs/tracing/blob/master/examples/examples/panic_hook.rs
    // Set a panic hook that records the panic as a `tracing` event at the
    // `ERROR` verbosity level.
    //
    // If we are currently in a span when the panic occurred, the logged event
    // will include the current span, allowing the context in which the panic
    // occurred to be recorded.
    std::panic::set_hook(Box::new(|panic| {
        // If the panic has a source location, record it as structured fields.
        panic.location().map_or_else(
            || {
                tracing::error!(message = %panic);
            },
            |location| {
                // On nightly Rust, where the `PanicInfo` type also exposes a
                // `message()` method returning just the message, we could record
                // just the message instead of the entire `fmt::Display`
                // implementation, avoiding the duplciated location
                tracing::error!(
                    message = %panic,
                    panic.file = location.file(),
                    panic.line = location.line(),
                    panic.column = location.column(),
                );
            },
        );
    }));

    Ok((guard, color_guard))
}

#[cfg(feature = "deadlock_detection")]
#[tracing::instrument]
fn detect_deadlocks() {
    // Create a background thread which checks for deadlocks every 10s
    std::thread::spawn(move || {
        loop {
            tracing::info!("running deadlock detector");
            std::thread::sleep(Duration::from_secs(5));
            let deadlocks = deadlock::check_deadlock();
            if deadlocks.is_empty() {
                continue;
            }

            tracing::error!("{} deadlocks detected", deadlocks.len());
            for (i, threads) in deadlocks.iter().enumerate() {
                tracing::error!("deadlock #{}", i);
                for t in threads {
                    tracing::error!("thread id: {:#?}", t.thread_id());
                    tracing::error!("{:#?}", t.backtrace());
                }
            }
        }
    });
}

#[derive(Default, Deserialize, ValueEnum, Clone)]
#[serde(rename_all = "snake_case")]
enum LogLevel {
    Error,
    Warn,
    #[default]
    Info,
    Debug,
    Trace,
}

#[derive(Parser)]
#[clap(name = "aetherwm", author, about = "AetherWM, Aether's window manager (based on komorebi by LGUG2Z)", version = komorebi::build::CLAP_LONG_VERSION)]
struct Opts {
    /// Allow the use of komorebi's custom focus-follows-mouse implementation
    #[clap(short, long = "ffm")]
    focus_follows_mouse: bool,
    /// Wait for `komorebic complete-configuration` to be sent before processing events
    #[clap(short, long)]
    await_configuration: bool,
    /// Start a TCP server on the given port to allow the direct sending of SocketMessages
    #[clap(short, long)]
    tcp_port: Option<usize>,
    /// Path to a static configuration JSON file
    #[clap(short, long)]
    #[clap(value_parser = replace_env_in_path)]
    config: Option<PathBuf>,
    /// Do not attempt to auto-apply a dumped state temp file from a previously running instance of komorebi
    #[clap(long)]
    clean_state: bool,
    /// Hyprland mode: read ~/.config/hypr/hyprland.conf, handle its keybinds (no whkd) and apply it
    #[clap(long)]
    hyprland: bool,
    /// With --hyprland: every SUPER bind also works with ALT (SUPER keeps working)
    #[clap(long)]
    hyprland_alt: bool,
    /// Aether: niri mode - read ~/.config/niri/config.kdl (scrollable columns), written with defaults when missing
    #[clap(long)]
    niri: bool,
    /// Internal: pair this child with the packaged shell's provisional startup.
    #[clap(long, hide = true, requires = "hyprland")]
    early_shell: Option<String>,
    /// Level of log output verbosity
    #[clap(long, value_enum, default_value_t=LogLevel::Info)]
    log_level: LogLevel,
}

fn main() -> eyre::Result<()> {
    let opts: Opts = Opts::parse();
    // The shell starts us without a console, so an error from before the log opens is lost.
    // The guards flush the log when they drop: startup errors have to return through here.
    let (_guard, _color_guard) = setup(opts.log_level.clone())?;
    run(opts).inspect_err(|error| tracing::error!("AetherWM could not start: {error:#}"))
}

#[allow(clippy::cognitive_complexity)]
fn run(opts: Opts) -> eyre::Result<()> {
    let early = opts.early_shell.as_deref().map(komorebi::early_shell::EarlyShell::open).transpose()?;
    let _provisional_lifetime = early.as_ref().map(komorebi::early_shell::EarlyShell::process_marker);
    // Legacy startup scripts have no deferred-delivery contract. A normal
    // settings-driven launch will run them in the usual order instead.
    if early.is_some() && (opts.await_configuration || opts.config.is_some() || opts.niri
        || ["komorebi.json", "komorebi.ps1", "komorebi.ahk"].iter().any(|name| HOME_DIR.join(name).exists()))
    {
        return Ok(());
    }
    CUSTOM_FFM.store(opts.focus_follows_mouse, Ordering::SeqCst);

    // Windows refuses this while another app owns the foreground, which is ordinary at sign-in.
    // Every focus request unlocks the foreground for itself, so carry on without it.
    if let Err(error) = WindowsApi::allow_set_foreground_window(WindowsApi::current_process_id()) {
        tracing::warn!("Windows refused foreground permission at startup: {error}");
    }

    WindowsApi::set_process_dpi_awareness_context()?;

    let session_id = WindowsApi::process_id_to_session_id()?;
    SESSION_ID.store(session_id, Ordering::SeqCst);

    let mut system = sysinfo::System::new();
    system.refresh_processes(ProcessesToUpdate::All, true);

    let matched_procs: Vec<&Process> = system.processes_by_name("aetherwm.exe".as_ref()).collect();

    if matched_procs.len() > 1 {
        let mut len = matched_procs.len();
        for proc in matched_procs {
            if let Some(executable_path) = proc.exe()
                && executable_path.to_string_lossy().contains("shims")
            {
                len -= 1;
            }
        }

        if len > 1 {
            bail!(
                "aetherwm.exe is already running, please exit the existing process before starting a new one"
            );
        }
    }

    // Aether: windows an earlier run left parked off-screen (it was killed) come back.
    // Only after the check above: the parked windows of a running WM are not ours.
    komorebi::park::restore_left_over();

    // Refused under the same conditions as the foreground permission above.
    if let Err(error) = WindowsApi::foreground_lock_timeout() {
        tracing::warn!("could not clear ForegroundLockTimeout: {error}");
    }

    winevent_listener::start();

    #[cfg(feature = "deadlock_detection")]
    detect_deadlocks();

    let static_config = opts.config.map_or_else(
        || {
            let komorebi_json = HOME_DIR.join("komorebi.json");
            if komorebi_json.is_file() {
                Option::from(komorebi_json)
            } else {
                None
            }
        },
        Option::from,
    );

    std::fs::create_dir_all(&*DATA_DIR)?;

    let wm = if let Some(config) = &static_config {
        tracing::info!(
            "creating window manager from static configuration file: {}",
            config.display()
        );

        Arc::new(Mutex::new(StaticConfig::preload(
            config,
            winevent_listener::event_rx(),
            None,
        )?))
    } else {
        Arc::new(Mutex::new(WindowManager::new(
            winevent_listener::event_rx(),
            None,
        )?))
    };

    wm.lock().init()?;

    if let Some(config) = &static_config {
        StaticConfig::postload(config, &wm)?;
    }

    if !opts.await_configuration && !INITIAL_CONFIGURATION_LOADED.load(Ordering::SeqCst) {
        INITIAL_CONFIGURATION_LOADED.store(true, Ordering::SeqCst);
    };

    let await_script = opts.await_configuration && static_config.is_none() && early.is_none();
    if static_config.is_none() && early.is_none() {
        let completion = await_script.then(|| listen_for_configuration(wm.clone()));
        std::thread::spawn(|| load_configuration().expect("could not load configuration"));

        if let Some(completion) = completion {
            completion.recv()??;
        }
    }

    let dumped_state = temp_dir().join("komorebi.state.json");

    if !opts.clean_state && dumped_state.is_file() {
        if let Ok(state) = serde_json::from_str(&std::fs::read_to_string(&dumped_state)?) {
            wm.lock().apply_state(state);
        } else {
            tracing::warn!(
                "cannot apply state from {}; state struct is not up to date",
                dumped_state.display()
            );
        }
    }

    wm.lock().retile_all(false)?;
    if opts.hyprland && !opts.niri {
        wm.lock().track_desktop_presentation_owners();
    }

    border_manager::listen_for_notifications(wm.clone());
    stackbar_manager::listen_for_notifications(wm.clone());
    transparency_manager::listen_for_notifications(wm.clone());
    monitor_reconciliator::listen_for_notifications(wm.clone())?;
    reaper::listen_for_notifications(wm.clone(), wm.lock().known_hwnds.clone());
    focus_manager::listen_for_notifications(wm.clone());
    theme_manager::listen_for_notifications();

    ctrlc::set_handler(|| quit::request(quit::Request::CtrlC))?;

    if opts.niri {
        komorebi::niri::set_mode(true);
    }
    let startup_commands = if opts.hyprland || opts.niri {
        komorebi::hypr::start_with_startup_commands(wm.clone(), opts.hyprland_alt, early.is_some())
    } else {
        listen_for_events(wm.clone());
        Vec::new()
    };

    if !await_script {
        listen_for_commands(wm.clone());
    }
    if let Some(port) = opts.tcp_port {
        listen_for_commands_tcp(wm.clone(), port);
    }

    if CUSTOM_FFM.load(Ordering::SeqCst) {
        listen_for_movements(wm.clone());
    }

    if let Some(early) = early {
        early.publish(startup_commands);
    }

    loop {
        let request = quit::wait();
        if WindowManager::finish_shutdown(&wm, request, &dumped_state) {
            komorebi::hypr::settle_launcher_creation_for_quit();
            std::process::exit(request.exit_code());
        }
    }
}
