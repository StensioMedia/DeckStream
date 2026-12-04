use std::{
    collections::VecDeque,
    fs::{self, File},
    io::{self, BufRead, BufReader, Write},
    path::Path,
    sync::Mutex,
};
use tokio::sync::mpsc;
pub struct Audit {
    lines: Mutex<VecDeque<String>>,
    writer: Option<mpsc::UnboundedSender<String>>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Audit {
    pub fn open(root: &Path) -> io::Result<Self> {
        let path = root.join("audit.log");
        let mut lines = VecDeque::new();
        if let Ok(file) = File::open(&path) {
            for line in BufReader::new(file).lines().map_while(Result::ok) {
                push(&mut lines, line)
            }
        }
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        let (writer, mut receiver) = mpsc::unbounded_channel::<String>();
        let thread = std::thread::Builder::new()
            .name("audit".into())
            .spawn(move || {
                while let Some(line) = receiver.blocking_recv() {
                    if let Err(e) = writeln!(file, "{line}") {
                        tracing::error!("audit.log: {e}")
                    }
                }
            })?;
        Ok(Self {
            lines: Mutex::new(lines),
            writer: Some(writer),
            thread: Some(thread),
        })
    }
    pub fn record(&self, key: Option<u8>, action: &str, result: &str) {
        let line = format!(
            "{} | {} | {} | {}",
            crate::wall_time::timestamp(),
            key.map_or_else(|| "system".into(), |k| k.to_string()),
            action,
            result.replace(['\r', '\n'], " ")
        );
        if let Ok(mut lines) = self.lines.lock() {
            push(&mut lines, line.clone())
        }
        if let Some(writer) = &self.writer {
            let _ = writer.send(line);
        }
    }
    pub fn tail(&self) -> Vec<String> {
        self.lines
            .lock()
            .map(|l| l.iter().cloned().collect())
            .unwrap_or_default()
    }
}
impl Drop for Audit {
    fn drop(&mut self) {
        self.writer.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
fn push(lines: &mut VecDeque<String>, line: String) {
    if lines.len() == 100 {
        lines.pop_front();
    }
    lines.push_back(line);
}
