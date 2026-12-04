use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows_sys::{
    Wdk::System::Threading::{NtQueryInformationProcess, ProcessCommandLineInformation},
    Win32::{
        Foundation::{LocalFree, UNICODE_STRING},
        System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
        UI::Shell::CommandLineToArgvW,
    },
};

/// Split-pane teammates are separate Claude processes. In-process agents share
/// their lead's process and are identified by agent_id on individual events.
pub fn teammate(session_id: &str) -> Option<bool> {
    let pid = std::env::var("CLAUDE_PID").ok()?.parse::<u32>().ok()?;
    let argv = command_line(pid)?;
    classify(&split_arguments(&argv)?, session_id)
}

fn command_line(pid: u32) -> Option<Vec<u16>> {
    // SAFETY: PROCESS_QUERY_LIMITED_INFORMATION asks for read-only process metadata.
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if raw.is_null() {
        return None;
    }
    // SAFETY: OpenProcess returned a new handle; OwnedHandle closes it on every path.
    let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
    // A command line is bounded by the 16-bit UNICODE_STRING length. Store it
    // in pointer-aligned memory to read the returned UNICODE_STRING header.
    let mut buffer =
        vec![0usize; (65536 + size_of::<UNICODE_STRING>()).div_ceil(size_of::<usize>())];
    let mut written = 0;
    // SAFETY: buffer is writable and aligned. The handle is live throughout the call.
    let status = unsafe {
        NtQueryInformationProcess(
            handle.as_raw_handle(),
            ProcessCommandLineInformation,
            buffer.as_mut_ptr().cast(),
            size_of_val(buffer.as_slice()) as u32,
            &mut written,
        )
    };
    let written = written as usize;
    if status < 0
        || !(size_of::<UNICODE_STRING>()..=size_of_val(buffer.as_slice())).contains(&written)
    {
        return None;
    }
    // SAFETY: the successful call supplied a complete, aligned header.
    let info = unsafe { &*buffer.as_ptr().cast::<UNICODE_STRING>() };
    let start = info.Buffer.addr().checked_sub(buffer.as_ptr().addr())?;
    let len = usize::from(info.Length);
    if start < size_of::<UNICODE_STRING>()
        || !start.is_multiple_of(2)
        || !len.is_multiple_of(2)
        || start.checked_add(len)? > written
    {
        return None;
    }
    // SAFETY: both bounds and UTF-16 alignment were checked relative to buffer.
    let words = unsafe {
        std::slice::from_raw_parts(buffer.as_ptr().cast::<u16>().add(start / 2), len / 2)
    };
    let mut line = words.to_vec();
    line.push(0);
    Some(line)
}

fn split_arguments(line: &[u16]) -> Option<Vec<String>> {
    if line.first() == Some(&0) || line.last() != Some(&0) {
        return None;
    }
    let mut count = 0;
    // SAFETY: line is a terminated UTF-16 string and count is writable.
    let raw = unsafe { CommandLineToArgvW(line.as_ptr(), &mut count) };
    if raw.is_null() {
        return None;
    }
    // SAFETY: the API returns count pointers to terminated strings in one allocation.
    let args = unsafe { std::slice::from_raw_parts(raw, count as usize) }
        .iter()
        .map(|&arg| {
            let mut len = 0;
            // SAFETY: CommandLineToArgvW terminated each string with a zero.
            unsafe {
                while *arg.add(len) != 0 {
                    len += 1;
                }
                String::from_utf16_lossy(std::slice::from_raw_parts(arg, len))
            }
        })
        .collect();
    // SAFETY: the argument array is no longer used and was allocated by shell32.
    unsafe {
        LocalFree(raw.cast());
    }
    Some(args)
}

fn classify(args: &[String], session_id: &str) -> Option<bool> {
    let exe = std::path::Path::new(args.first()?).file_name()?.to_str()?;
    if !exe.eq_ignore_ascii_case("claude.exe") && !exe.eq_ignore_ascii_case("claude") {
        return None;
    }
    let mut args = args[1..]
        .iter()
        .map(String::as_str)
        .take_while(|s| *s != "--")
        .peekable();
    let (mut id, mut name, mut team, mut parent) = (None, None, None, None);
    while let Some(arg) = args.next() {
        let (key, inline) = arg
            .split_once('=')
            .map_or((arg, None), |(k, v)| (k, Some(v)));
        let dest = match key {
            "--agent-id" => &mut id,
            "--agent-name" => &mut name,
            "--team-name" => &mut team,
            "--parent-session-id" => &mut parent,
            _ => continue,
        };
        *dest = inline
            .or_else(|| args.next_if(|s| !s.starts_with('-')))
            .filter(|s| !s.is_empty());
    }
    Some(id.is_some() && name.is_some() && team.is_some() && parent != Some(session_id))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn role(args: &str) -> Option<bool> {
        let line: Vec<_> = args.encode_utf16().chain([0]).collect();
        classify(&split_arguments(&line).unwrap(), "lead")
    }

    #[test]
    fn split_teammates_have_three_launch_flags_with_separate_or_inline_values() {
        assert_eq!(
            role(
                r#""H:\bin path\claude.exe" --agent-id "review@team" --team-name=team --agent-name=review --parent-session-id top"#
            ),
            Some(true)
        );
        assert_eq!(
            role("claude --agent-id=id --agent-name a --team-name t --parent-session-id=lead"),
            Some(false)
        );
        assert_eq!(
            role(r#"claude "--agent-id a --agent-name b --team-name c""#),
            Some(false)
        );
        assert_eq!(
            role("claude -- --agent-id a --agent-name b --team-name c"),
            Some(false)
        );
        assert_eq!(role("claude --agent review"), Some(false));
        assert_eq!(role("claude --team-name t"), Some(false));
        assert_eq!(
            role("other.exe --agent-id a --agent-name b --team-name t"),
            None
        );
    }

    #[test]
    fn reads_the_current_process_command_line() {
        let args = split_arguments(&command_line(std::process::id()).unwrap()).unwrap();
        assert!(args.first().is_some_and(|s| s.ends_with(".exe")));
    }
}
