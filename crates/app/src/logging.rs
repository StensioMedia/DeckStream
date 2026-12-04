use std::{io, path::Path};
use tracing_subscriber::{
    filter::{LevelFilter, Targets},
    prelude::*,
};

fn application_targets() -> Targets {
    // Dependency diagnostics can include raw MCP/SSE payloads. Keep only our
    // reviewed diagnostics; audit.log uses its separate application writer.
    Targets::new()
        .with_default(LevelFilter::OFF)
        .with_target("deckstream", LevelFilter::INFO)
        .with_target("deckstream_adapters", LevelFilter::INFO)
        .with_target("deckstream_server", LevelFilter::INFO)
        .with_target("rmcp", LevelFilter::OFF)
}

pub(crate) fn setup_logging(
    root: &Path,
) -> io::Result<tracing_appender::non_blocking::WorkerGuard> {
    std::fs::create_dir_all(root.join("logs"))?;
    let rolling = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("deckstream")
        .max_log_files(7)
        .build(root.join("logs"))
        .map_err(io::Error::other)?;
    let (writer, guard) = tracing_appender::non_blocking(rolling);
    let layer = tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .with_writer(writer)
        .with_filter(application_targets());
    let _ = tracing_subscriber::registry().with(layer).try_init();
    if !cfg!(test) {
        install_panic_handler(root);
    }
    Ok(guard)
}

pub(crate) fn install_panic_handler(root: &Path) {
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
                crate::wall_time::timestamp(),
                std::backtrace::Backtrace::force_capture()
            );
            let _ = f.sync_all();
        }
        std::process::exit(101);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Sink(Arc<Mutex<Vec<u8>>>);

    impl io::Write for Sink {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn sdk_payloads_are_excluded_but_application_diagnostics_are_kept() {
        let sink = Sink::default();
        let capture = sink.clone();
        let layer = tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .without_time()
            .with_writer(move || capture.clone())
            .with_filter(application_targets());
        let subscriber = tracing_subscriber::registry().with(layer);
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(target: "rmcp::service", notification = "fake-notification-secret", "received notification");
            tracing::warn!(target: "rmcp", reason = "fake-cancellation-secret", "cancelled");
            tracing::error!(target: "rmcp::transport::streamable_http_client", error = "fake-transport-secret", "transport failed");
            tracing::warn!(target: "sse_stream::stream", line = "fake-parser-secret", "invalid line, missing `:`");
            tracing::warn!(target: "reqwest::connect", error = "fake-http-secret", "request failed");
            tracing::warn!(target: "deckstream::http_host", "MCP är otillgängligt: Windows Credential Manager kunde inte läsas.");
            tracing::info!(target: "deckstream::mcp", "MCP-anropet misslyckades; innehållet utelämnas.");
            tracing::warn!(target: "deckstream_adapters::device", "adapterdiagnostic");
            tracing::info!(target: "deckstream_server::routes", "serverdiagnostic");
        });
        let log = String::from_utf8(sink.0.lock().unwrap().clone()).unwrap();
        assert!(!log.contains("fake-") && !log.contains("rmcp"));
        assert!(log.contains("MCP är otillgängligt") && log.contains("MCP-anropet misslyckades"));
        assert!(log.contains("adapterdiagnostic") && log.contains("serverdiagnostic"));
    }
}
