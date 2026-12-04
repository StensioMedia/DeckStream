//! Windows-sessionens instansskydd och systemfält.
mod brain_ssh;
mod codex_review;
mod processes;
mod task;
use super::wide;
pub use brain_ssh::BrainSetupWindow;
pub use codex_review::open_codex_review;
pub use processes::elgato_running;
use std::io;
use std::ptr::{null, null_mut};
pub use task::{install, install_with_data_dir, uninstall};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows_sys::Win32::System::Threading::{CreateMutexW, GetCurrentThreadId};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, MB_ICONINFORMATION, MB_OK, MSG, MessageBoxW, PM_NOREMOVE,
    PeekMessageW, PostThreadMessageW, TranslateMessage, WM_QUIT,
};

pub struct Desktop {
    mutex: HANDLE,
    thread: u32,
}

#[derive(Clone, Copy)]
pub struct DesktopExit(u32);

impl DesktopExit {
    pub fn request_quit(self) -> io::Result<()> {
        // SAFETY: Tråd-id avser meddelandekön skapad i acquire; Windows kontrollerar dess livstid.
        if unsafe { PostThreadMessageW(self.0, WM_QUIT, 0, 0) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

impl Desktop {
    pub fn acquire() -> io::Result<Self> {
        Self::acquire_named(r"Local\DeckStream.Instance")
    }

    fn acquire_named(name: &str) -> io::Result<Self> {
        let name = wide(name);
        // SAFETY: Namnet är NUL-avslutat. Windows äger objektet tills sista handtaget stängs.
        let mutex = unsafe { CreateMutexW(null(), 0, name.as_ptr()) };
        // SAFETY: Felkoden läses direkt efter CreateMutexW på samma tråd.
        let error = unsafe { GetLastError() };
        if mutex.is_null() {
            return Err(io::Error::from_raw_os_error(error as i32));
        }
        // SAFETY: Inga pekarparametrar; returnerar den aktiva trådens id.
        let instance = Self {
            mutex,
            thread: unsafe { GetCurrentThreadId() },
        };
        if error == ERROR_ALREADY_EXISTS {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "DeckStream körs redan.",
            ));
        }
        let mut msg = MSG::default();
        // SAFETY: MSG är giltig, null HWND väljer trådens kö; PeekMessage skapar den vid behov.
        unsafe {
            PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
        }
        Ok(instance)
    }

    pub fn exit_handle(&self) -> DesktopExit {
        DesktopExit(self.thread)
    }

    pub fn run(self, open_editor: impl Fn(), quit: impl Fn()) -> io::Result<()> {
        let menu = Menu::new();
        let open = MenuItem::new("Öppna redigeraren", true, None);
        let exit = MenuItem::new("Avsluta DeckStream", true, None);
        menu.append_items(&[&open, &exit]).map_err(desktop_error)?;
        let _tray = TrayIconBuilder::new()
            .with_tooltip("DeckStream")
            .with_menu(Box::new(menu))
            .with_icon(deck_icon()?)
            .with_menu_on_left_click(true)
            .build()
            .map_err(desktop_error)?;
        // Menyåtgärder räcker. Rörelsehändelser ska inte växa i standardkön.
        TrayIconEvent::set_event_handler(Some(|_| {}));
        let result = dispatch_menu(&open, &exit, open_editor);
        quit();
        result
    }
}

fn dispatch_menu(open: &MenuItem, exit: &MenuItem, open_editor: impl Fn()) -> io::Result<()> {
    let mut msg = MSG::default();
    loop {
        // SAFETY: Lokal MSG lever under alla tre anrop. Null HWND väljer den ägande trådens kö.
        let result = unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) };
        if result == -1 {
            return Err(io::Error::last_os_error());
        }
        if result == 0 {
            return Ok(());
        }
        // SAFETY: GetMessageW har fyllt msg med ett meddelande som tillhör den aktuella tråden.
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            if event.id == *exit.id() {
                return Ok(());
            }
            if event.id == *open.id() {
                open_editor();
            }
        }
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        // SAFETY: acquire äger exakt en referens till mutexen.
        unsafe {
            CloseHandle(self.mutex);
        }
    }
}

pub fn notice(message: &str) {
    // SAFETY: Temporära UTF-16-strängar lever under det synkrona MessageBoxW-anropet.
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(message).as_ptr(),
            wide("DeckStream").as_ptr(),
            MB_ICONINFORMATION | MB_OK,
        );
    }
}

fn desktop_error(error: impl std::fmt::Display) -> io::Error {
    io::Error::other(error.to_string())
}

fn deck_icon() -> io::Result<Icon> {
    let mut pixels = Vec::with_capacity(32 * 32 * 4);
    for y in 0..32 {
        for x in 0..32 {
            let visible = (1..31).contains(&x) && (6..26).contains(&y);
            let key =
                (4..28).contains(&x) && (9..23).contains(&y) && (x - 4) % 6 < 4 && (y - 9) % 5 < 3;
            let color = if key {
                [96, 165, 250, 255]
            } else if visible {
                [26, 36, 51, 255]
            } else {
                [0, 0, 0, 0]
            };
            pixels.extend(color);
        }
    }
    Icon::from_rgba(pixels, 32, 32).map_err(desktop_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_name_is_taken_until_original_instance_closes() {
        let name = format!("Local\\DeckStream.Test.{}", std::process::id());
        let guard = Desktop::acquire_named(&name).unwrap();
        assert_eq!(
            Desktop::acquire_named(&name).err().unwrap().kind(),
            io::ErrorKind::AlreadyExists
        );
        drop(guard);
        assert!(Desktop::acquire_named(&name).is_ok());
    }
}
