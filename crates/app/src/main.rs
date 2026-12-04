#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let result = deckstream::run(Some(deckstream_adapters::xl::driver));
    if let Err(error) = &result {
        let interactive = std::env::args().skip(1).all(|arg| {
            !matches!(
                arg.as_str(),
                "--headless"
                    | "--mcp"
                    | "--supervise"
                    | "--supervised-child"
                    | "--session-start"
                    | "--claude-hook"
                    | "--probe-session-start"
                    | "--install"
                    | "--uninstall"
                    | "--uninstall-hooks"
            )
        });
        if interactive {
            deckstream_adapters::windows::desktop::notice(&error.to_string());
        }
    }
    result
}
