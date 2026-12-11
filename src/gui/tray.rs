//! Native notification-area menu; all shell objects belong to its own message thread.

use std::{cell::RefCell, io, mem::size_of, ptr, sync::mpsc, thread};

use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    UI::{
        Shell::{
            NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
        },
        WindowsAndMessaging::*,
    },
};

use crate::win::{self, MessageWindow};

const CALLBACK: u32 = WM_APP + 1;
const ICO: &[u8] = include_bytes!("../../artwork/ring-laptop.ico");

#[derive(Clone, Copy)]
pub(super) enum Action {
    Open,
    Profile(&'static str, &'static str),
    Exit,
}

const MENU: [(&str, Action); 5] = [
    ("Открыть панель", Action::Open),
    ("Профиль: Silent", Action::Profile("silent", "Silent")),
    ("Профиль: Default", Action::Profile("default", "Default")),
    (
        "Профиль: Performance",
        Action::Profile("perf", "Performance"),
    ),
    ("Выход", Action::Exit),
];

struct Callback {
    actions: mpsc::Sender<Action>,
    context: egui::Context,
    icon: NOTIFYICONDATAW,
    taskbar_created: u32,
}

thread_local! {
    static CALLBACK_STATE: RefCell<Option<Callback>> = const { RefCell::new(None) };
}

pub(super) struct Tray {
    window: usize,
    pub(super) actions: mpsc::Receiver<Action>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Tray {
    pub(super) fn start(context: egui::Context) -> io::Result<Self> {
        let (send, actions) = mpsc::channel();
        let (ready, window) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("lecoo-tray".into())
            .spawn(move || {
                match install(context, send) {
                    Ok(window) => {
                        if ready.send(Ok(window.id())).is_ok() {
                            window.run_message_loop();
                        }
                        CALLBACK_STATE.with_borrow_mut(|state| {
                            if let Some(state) = state.take() {
                                // SAFETY: this thread owns the registered shell icon and its handle.
                                unsafe {
                                    Shell_NotifyIconW(NIM_DELETE, &state.icon);
                                    DestroyIcon(state.icon.hIcon);
                                }
                            }
                        });
                    }
                    Err(error) => {
                        let _ = ready.send(Err(error));
                    }
                }
            })?;
        let window = window.recv().map_err(io::Error::other)??;
        Ok(Self {
            window,
            actions,
            worker: Some(worker),
        })
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        win::post_close_to(self.window);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn install(context: egui::Context, actions: mpsc::Sender<Action>) -> io::Result<MessageWindow> {
    let window = MessageWindow::new("LecooControlTray", "Lecoo Control tray", procedure)?;
    let image = icon_image(ICO)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid tray icon"))?;
    // Copy into DWORD-aligned storage as required by CreateIconFromResourceEx.
    let mut buffer = vec![0_u32; image.len().div_ceil(4)];
    // SAFETY: buffer is aligned and has enough writable bytes, and source does not overlap.
    unsafe { ptr::copy_nonoverlapping(image.as_ptr(), buffer.as_mut_ptr().cast(), image.len()) };
    // SAFETY: this is a validated PNG icon resource with a live aligned buffer.
    let handle = unsafe {
        CreateIconFromResourceEx(
            buffer.as_ptr().cast(),
            image.len() as u32,
            1,
            0x30000,
            0,
            0,
            LR_DEFAULTSIZE,
        )
    };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: zero is valid for this Win32 structure before filling the requested fields.
    let mut icon: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    icon.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    icon.hWnd = window.id() as HWND;
    icon.uID = 1;
    icon.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    icon.uCallbackMessage = CALLBACK;
    icon.hIcon = handle;
    for (out, unit) in icon
        .szTip
        .iter_mut()
        .zip("Lecoo Control Desktop".encode_utf16())
    {
        *out = unit;
    }
    // SAFETY: icon references the live owner window and icon handle; the string is NUL terminated.
    let taskbar_created = unsafe {
        if Shell_NotifyIconW(NIM_ADD, &icon) == 0 {
            DestroyIcon(handle);
            return Err(io::Error::other("Windows did not register the tray icon"));
        }
        RegisterWindowMessageW(windows_sys::core::w!("TaskbarCreated"))
    };
    CALLBACK_STATE.with_borrow_mut(|state| {
        *state = Some(Callback {
            actions,
            context,
            icon,
            taskbar_created,
        })
    });
    Ok(window)
}

fn icon_image(bytes: &[u8]) -> Option<&[u8]> {
    if bytes.get(..4)? != [0, 0, 1, 0] {
        return None;
    }
    let count = u16::from_le_bytes(bytes.get(4..6)?.try_into().ok()?);
    for entry in bytes
        .get(6..6 + 16 * usize::from(count))?
        .as_chunks::<16>()
        .0
    {
        if entry[..2] == [32, 32] {
            let len = u32::from_le_bytes(entry[8..12].try_into().ok()?) as usize;
            let start = u32::from_le_bytes(entry[12..16].try_into().ok()?) as usize;
            return bytes
                .get(start..start.checked_add(len)?)
                .filter(|image| image.starts_with(b"\x89PNG\r\n\x1a\n"));
        }
    }
    None
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_CLOSE {
        win::quit_message_loop();
        return 0;
    }
    if message == CALLBACK {
        let action = match lparam as u32 {
            WM_LBUTTONDBLCLK => Some(Action::Open),
            WM_RBUTTONUP | WM_CONTEXTMENU => popup(window),
            _ => None,
        };
        if let Some(action) = action {
            CALLBACK_STATE.with_borrow(|state| {
                if let Some(state) = state.as_ref() {
                    let _ = state.actions.send(action);
                    state.context.request_repaint();
                }
            });
        }
        return 0;
    }
    CALLBACK_STATE.with_borrow(|state| {
        if let Some(state) = state
            .as_ref()
            .filter(|state| message == state.taskbar_created && message != 0)
        {
            // SAFETY: the owner window and icon are still live when Explorer restarts.
            unsafe { Shell_NotifyIconW(NIM_ADD, &state.icon) };
        }
    });
    win::default_window_procedure(window, message, wparam, lparam)
}

fn popup(owner: HWND) -> Option<Action> {
    // SAFETY: owner is the live callback window on this thread. The popup is destroyed once.
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return None;
        }
        let mut valid = true;
        for (index, (label, _)) in MENU.iter().enumerate() {
            let label: Vec<u16> = label.encode_utf16().chain([0]).collect();
            valid &= AppendMenuW(menu, MF_STRING, index + 1, label.as_ptr()) != 0;
        }
        let mut point = POINT { x: 0, y: 0 };
        let chosen = if valid && GetCursorPos(&mut point) != 0 {
            SetForegroundWindow(owner);
            let id = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                point.x,
                point.y,
                0,
                owner,
                ptr::null(),
            );
            PostMessageW(owner, WM_NULL, 0, 0);
            id
        } else {
            0
        };
        DestroyMenu(menu);
        usize::try_from(chosen)
            .ok()
            .and_then(|id| id.checked_sub(1))
            .and_then(|index| MENU.get(index))
            .map(|(_, action)| *action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_icon_has_a_valid_32px_png_entry() {
        let bytes = icon_image(ICO).expect("32px PNG inside the bundled ICO");
        assert_eq!(&bytes[16..24], &[0, 0, 0, 32, 0, 0, 0, 32]);
        assert!(icon_image(&ICO[..16]).is_none());
    }
}
