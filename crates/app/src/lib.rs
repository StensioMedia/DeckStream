mod actions;
mod audit;
mod claude_hook;
#[cfg(test)]
mod crash_tests;
mod editor;
mod files;
mod hooks;
mod http_host;
#[cfg(test)]
mod integration;
mod live;
mod mcp;
mod panel_gates;
mod screen;
mod secrets;
mod service;
mod supervisor;
mod wall_time;
mod watch;

use deckstream_adapters::{
    device::{DeckEvent, DeckFrame},
    windows::desktop::{self, Desktop},
};
use std::{
    env, io,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{Mutex, mpsc, watch as signal};

pub type Driver = fn(
    signal::Receiver<DeckFrame>,
    mpsc::UnboundedSender<DeckEvent>,
) -> std::thread::JoinHandle<()>;
type Error = Box<dyn std::error::Error>;

pub fn run(driver: Option<Driver>) -> Result<(), Error> {
    let args: Vec<_> = env::args().skip(1).collect();
    if cli(&args)? {
        return Ok(());
    }
    validate_run_args(&args)?;
    let mode = args.iter().any(|a| a == "--virtual");
    if !mode && driver.is_none() {
        return Err(
            "Denna byggnad har virtuell deck. Starta med --virtual eller välj USB-utgåvan.".into(),
        );
    }
    let root = data_dir(&args)?;
    let Some(desktop) = acquire_desktop(&args)? else {
        return Ok(());
    };
    if args.iter().any(|a| a == "--supervised-child") {
        supervisor::follow_parent(desktop.exit_handle())?;
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let (svc, channel, guard, watcher, logs) = runtime.block_on(start(
        root,
        mode,
        args.iter().any(|a| a == "--live-io"),
        None,
    ))?;
    let (frames, events) = channel;
    let device = if mode {
        Some(deckstream_adapters::device::virtual_driver(frames, events))
    } else {
        driver.map(|d| d(frames, events))
    };
    wait_for_exit(desktop, &runtime, &args, &svc)?;
    drop(watcher);
    guard.abort();
    runtime.block_on(async {
        let _ = tokio::time::timeout(Duration::from_secs(2), svc.mcp_clients.clear()).await;
    });
    runtime.shutdown_timeout(Duration::from_secs(1));
    if let Some(thread) = device {
        let _ = thread.join();
    }
    drop(logs);
    Ok(())
}
fn acquire_desktop(args: &[String]) -> Result<Option<Desktop>, Error> {
    match Desktop::acquire() {
        Ok(desktop) => Ok(Some(desktop)),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            if args.iter().any(|a| a == "--supervised-child") {
                return Ok(None);
            }
            if args.iter().any(|a| a == "--headless") {
                return Err(error.into());
            }
            let message = if args.iter().any(|a| a == "--open") {
                "DeckStream körs redan. Öppna menyn på DeckStreams ikon vid klockan och välj Öppna redigeraren.".into()
            } else {
                error.to_string()
            };
            desktop::notice(&message);
            Ok(None)
        }
        Err(error) => Err(error.into()),
    }
}

fn wait_for_exit(
    desktop: Desktop,
    runtime: &tokio::runtime::Runtime,
    args: &[String],
    svc: &service::Service,
) -> Result<(), Error> {
    if !args.iter().any(|a| a == "--headless") {
        let handle = desktop.exit_handle();
        runtime.spawn(async move {
            if tokio::signal::ctrl_c().await.is_ok() {
                let _ = handle.request_quit();
            }
        });
        if args.iter().any(|a| a == "--open") {
            svc.open_editor(false)?
        }
        desktop.run(
            || {
                let _ = svc.open_editor(false);
            },
            || {},
        )?;
    } else if let Some(ms) = arg_value(args, "--run-ms") {
        let delay = Duration::from_millis(ms.parse()?);
        runtime.block_on(async { tokio::time::sleep(delay).await });
    } else {
        runtime.block_on(tokio::signal::ctrl_c())?;
    }
    Ok(())
}
fn arg_value<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.windows(2)
        .find(|p| p[0] == name)
        .map(|p| p[1].as_str())
}
fn validate_run_args(args: &[String]) -> Result<(), Error> {
    let mut iter = args.iter();
    while let Some(flag) = iter.next() {
        match flag.as_str() {
            "--virtual" | "--open" | "--headless" | "--live-io" | "--supervised-child" => {}
            "--data-dir" | "--run-ms" => {
                let value = iter
                    .next()
                    .filter(|s| !s.is_empty() && !s.starts_with("--"))
                    .ok_or_else(|| format!("Ett värde saknas för {flag}"))?;
                if flag == "--run-ms" {
                    value.parse::<u64>()?;
                }
            }
            _ => return Err(format!("Okänt argument: {flag}. Se --help.").into()),
        }
    }
    Ok(())
}
fn data_dir(args: &[String]) -> Result<PathBuf, Error> {
    if let Some(path) = arg_value(args, "--data-dir") {
        return Ok(PathBuf::from(path));
    }
    Ok(PathBuf::from(env::var_os("APPDATA").ok_or("APPDATA saknas")?).join("DeckStream"))
}
fn cli(args: &[String]) -> Result<bool, Error> {
    match args {
        [c] if c == "--help" => {
            println!(
                "DeckStream  --virtual  --open  --data-dir KATALOG  --install  --uninstall  --mcp"
            )
        }
        [c] if c == "--mcp" => mcp::bridge(data_dir(args)?)?,
        [c, d, _] if c == "--mcp" && d == "--data-dir" => mcp::bridge(data_dir(args)?)?,
        [c] if c == "--install" => desktop::install(&env::current_exe()?)?,
        [c, d, p] if c == "--install" && d == "--data-dir" => {
            desktop::install_with_data_dir(&env::current_exe()?, Some(std::path::Path::new(p)))?
        }
        [c] if c == "--uninstall" => desktop::uninstall()?,
        [c] if c == "--supervise" => std::process::exit(supervisor::run(data_dir(args)?)?),
        [c, d, _] if c == "--supervise" && d == "--data-dir" => {
            validate_run_args(&args[1..])?;
            std::process::exit(supervisor::run(data_dir(args)?)?)
        }
        [c, p] if c == "--probe-session-start" => forward(p, "TMUX_PANE")?,
        [c, p, e] if c == "--session-start" => claude_hook::forward(p, e, "SessionStart")?,
        [c, p, e, event] if c == "--claude-hook" => claude_hook::forward(p, e, event)?,
        _ => return Ok(false),
    }
    Ok(true)
}
fn forward(port: &str, pane_env: &str) -> Result<(), Error> {
    deckstream_adapters::hook_probe::send_session_start(
        port.parse()?,
        &env::var("DECKSTREAM_TOKEN")?,
        &env::var(pane_env).unwrap_or_default(),
        io::stdin().lock(),
    )?;
    Ok(())
}
type Startup = (
    service::Service,
    (
        signal::Receiver<DeckFrame>,
        mpsc::UnboundedSender<DeckEvent>,
    ),
    tokio::task::JoinHandle<()>,
    notify::RecommendedWatcher,
    tracing_appender::non_blocking::WorkerGuard,
);

async fn start(
    root: PathBuf,
    virtual_mode: bool,
    live_io: bool,
    socket: Option<tokio::net::TcpListener>,
) -> Result<Startup, Error> {
    let files = Arc::new(files::Files::new(root)?);
    let settings = files.load()?;
    let logs = setup_logging(&files.root)?;
    let listener = match socket {
        Some(listener) => listener,
        None => {
            tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, settings.config.port))
                .await?
        }
    };
    let port = listener.local_addr()?.port();
    let store = Arc::new(secrets::Secrets::new(virtual_mode));
    let hook = store.hook_token()?;
    let (host, changes) = http_host::HttpHost::new(port, hook)?;
    let service = service::Service {
        http: Arc::new(host),
        live: Arc::new(Mutex::new(live::Live::new(settings))),
        repaint: Arc::new(tokio::sync::Notify::new()),
        audit: Arc::new(audit::Audit::open(&files.root)?),
        secrets: store,
        files,
        disk: Arc::new(Mutex::new(())),
        brain_setup: Arc::new(Mutex::new(())),
        mcp_clients: Arc::new(deckstream_adapters::mcp::McpClients::default()),
        panel_gates: Arc::new(panel_gates::PanelGates::default()),
        virtual_mode,
        live_io,
        epoch: Instant::now(),
    };
    let server = http_host::run(service.clone(), listener, changes);
    let (frames, rx) = signal::channel(DeckFrame::default());
    let (tx, events) = mpsc::unbounded_channel();
    tokio::spawn(screen::inputs(service.clone(), events));
    tokio::spawn(screen::tick(service.clone(), frames));
    let watcher = watch::watch(service.clone())?;
    Ok((service, (rx, tx), server, watcher, logs))
}
fn setup_logging(
    root: &std::path::Path,
) -> io::Result<tracing_appender::non_blocking::WorkerGuard> {
    std::fs::create_dir_all(root.join("logs"))?;
    let rolling = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("deckstream")
        .max_log_files(7)
        .build(root.join("logs"))
        .map_err(io::Error::other)?;
    let (writer, guard) = tracing_appender::non_blocking(rolling);
    let _ = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(writer)
        .try_init();
    if !cfg!(test) {
        install_panic_handler(root);
    }
    Ok(guard)
}
fn install_panic_handler(root: &std::path::Path) {
    let crash = root.join("panic.log");
    std::panic::set_hook(Box::new(move |info| {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&crash)
        {
            let _ = writeln!(
                f,
                "{} {info}\n{}",
                wall_time::timestamp(),
                std::backtrace::Backtrace::force_capture()
            );
            let _ = f.sync_all();
        }
        std::process::exit(101);
    }));
}
