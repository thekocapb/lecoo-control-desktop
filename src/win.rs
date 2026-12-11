//! The few Win32 calls the program needs, each behind a small safe function.

use std::io;
use std::mem;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{
    CloseHandle, FILETIME, GetLastError, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM, LRESULT,
    SYSTEMTIME, WAIT_OBJECT_0, WPARAM,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, GetCurrentProcess,
    GetProcessTimes, OpenEventW, OpenMutexW, ReleaseMutex, ResetEvent, SetEvent,
    WaitForMultipleObjects,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, MSG,
    PostMessageW, PostQuitMessage, RegisterClassExW, TranslateMessage, WM_CLOSE, WNDCLASSEXW,
};

/// `ERROR_ALREADY_EXISTS`: the object was made by someone else and is only opened now.
const ERROR_ALREADY_EXISTS: u32 = 183;
/// `SYNCHRONIZE` access right: lets the caller wait for the object.
const SYNCHRONIZE: u32 = 0x0010_0000;

/// Starts a console program without opening a console window for it.
pub const HIDDEN_PROCESS: u32 = CREATE_NO_WINDOW;
/// `CREATE_NEW_CONSOLE` (`0x10`): starts a console program in a console window of its own.
pub const OWN_CONSOLE: u32 = 0x0000_0010;

/// A kernel object the program holds a handle to (a mutex or an event).
/// The handle closes when the value is dropped.
#[derive(Debug)]
pub struct KernelObject(usize);

impl KernelObject {
    /// Wraps the handle a Win32 call returned, or `None` when the call failed.
    fn new(handle: HANDLE) -> Option<Self> {
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            None
        } else {
            Some(Self(handle as usize))
        }
    }

    fn raw(&self) -> HANDLE {
        self.0 as HANDLE
    }

    /// The handle as a plain number, for code that cannot own the object (a window procedure).
    pub fn address(&self) -> usize {
        self.0
    }
}

impl Drop for KernelObject {
    fn drop(&mut self) {
        // SAFETY: the handle is owned by this value and has not been closed anywhere else.
        unsafe { CloseHandle(self.raw()) };
    }
}

/// Why a mutex could not be taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MutexError {
    /// Another process already made and holds the mutex.
    AlreadyExists,
    /// Windows refused for the stated reason (`GetLastError` code).
    Failed(u32),
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn last_error() -> io::Error {
    // SAFETY: GetLastError has no preconditions.
    io::Error::from_raw_os_error(unsafe { GetLastError() } as i32)
}

/// Makes the named mutex and takes ownership of it, so only one program can hold it at a time.
pub fn create_mutex(name: &str) -> Result<KernelObject, MutexError> {
    let name = wide(name);
    // SAFETY: the arguments are a null security descriptor (allowed), two flags and a valid
    // null-terminated name.
    let handle = unsafe { CreateMutexW(null(), 1, name.as_ptr()) };
    // SAFETY: called straight after CreateMutexW, before any other Win32 call.
    let error = unsafe { GetLastError() };
    match KernelObject::new(handle) {
        // The handle is dropped here, which closes it.
        Some(_) if error == ERROR_ALREADY_EXISTS => Err(MutexError::AlreadyExists),
        Some(mutex) => Ok(mutex),
        None => Err(MutexError::Failed(error)),
    }
}

/// True when a process holds the named mutex right now.
pub fn mutex_exists(name: &str) -> bool {
    let name = wide(name);
    // SAFETY: asks for the wait right only, no inheritance, and passes a valid name.
    let handle = unsafe { OpenMutexW(SYNCHRONIZE, 0, name.as_ptr()) };
    KernelObject::new(handle).is_some()
}

/// The named manual-reset event, made on first use. It starts unsignaled.
pub fn open_event(name: &str) -> Option<KernelObject> {
    let name = wide(name);
    // SAFETY: asks for the right to signal the event, no inheritance, and passes a valid name.
    let handle = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr()) };
    KernelObject::new(handle)
}

/// Checks a live named event without creating or changing it.
#[cfg(feature = "gui")]
pub fn named_event_is_signaled(name: &str) -> bool {
    let name = wide(name);
    // SAFETY: name is NUL-terminated, and only the right to wait is requested.
    let handle = unsafe { OpenEventW(SYNCHRONIZE, 0, name.as_ptr()) };
    KernelObject::new(handle).is_some_and(|event| wait_any(&[&event], 0) == Some(0))
}

/// Makes the named event, unsignaled; an empty name makes a private event nobody else can open.
pub fn create_event(name: &str) -> Option<KernelObject> {
    let name = wide(name);
    let name_pointer = if name.len() == 1 {
        null()
    } else {
        name.as_ptr()
    };
    // SAFETY: null security attributes and either a null or a valid null-terminated name are allowed.
    let handle = unsafe { CreateEventW(null(), 1, 0, name_pointer) };
    KernelObject::new(handle)
}

/// Signals the event. Every waiter wakes and the event stays signaled until [`reset_event`].
pub fn set_event(event: &KernelObject) -> bool {
    // SAFETY: the handle is a live event owned by `event`.
    let signaled = unsafe { SetEvent(event.raw()) };
    signaled != 0
}

/// Clears the event.
pub fn reset_event(event: &KernelObject) -> bool {
    // SAFETY: the handle is a live event owned by `event`.
    let cleared = unsafe { ResetEvent(event.raw()) };
    cleared != 0
}

/// Gives the mutex up.
pub fn release_mutex(mutex: &KernelObject) -> bool {
    // SAFETY: the handle is a live mutex owned by `mutex`.
    let released = unsafe { ReleaseMutex(mutex.raw()) };
    released != 0
}

/// Waits until any of the objects is signaled or `timeout_ms` has passed.
/// Returns the index of the object that was signaled, or `None` on a timeout.
pub fn wait_any(objects: &[&KernelObject], timeout_ms: u32) -> Option<usize> {
    let mut handles: Vec<HANDLE> = objects.iter().map(|object| object.raw()).collect();
    // SAFETY: the slice holds exactly `handles.len()` live handles owned by the callers.
    let result = unsafe {
        WaitForMultipleObjects(handles.len() as u32, handles.as_mut_ptr(), 0, timeout_ms)
    };
    if (WAIT_OBJECT_0..WAIT_OBJECT_0 + handles.len() as u32).contains(&result) {
        Some((result - WAIT_OBJECT_0) as usize)
    } else {
        None
    }
}

/// A date and time as the local clock shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalDateTime {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
}

impl std::fmt::Display for LocalDateTime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}

/// The current local date and time.
pub fn local_date_time() -> LocalDateTime {
    // SAFETY: SYSTEMTIME is a plain struct of integers, so all-zero bytes are a valid value.
    let mut time: SYSTEMTIME = unsafe { std::mem::zeroed() };
    // SAFETY: passes a pointer to writable memory of the size GetLocalTime expects.
    unsafe { GetLocalTime(&mut time) };
    LocalDateTime {
        year: time.wYear,
        month: time.wMonth,
        day: time.wDay,
        hour: time.wHour,
        minute: time.wMinute,
        second: time.wSecond,
    }
}

/// How much of the computer this process uses right now.
#[derive(Debug, Clone, Copy)]
pub struct ProcessLoad {
    /// Memory of this process that is in physical RAM, in bytes.
    pub working_set: u64,
    /// Memory that belongs to this process alone, in bytes.
    pub private: u64,
    /// Processor time used since the process started, in seconds.
    pub cpu_seconds: f64,
}

/// A FILETIME counted in units of 100 nanoseconds, as seconds.
fn seconds(time: FILETIME) -> f64 {
    (f64::from(time.dwHighDateTime) * 4294967296.0 + f64::from(time.dwLowDateTime)) / 10_000_000.0
}

/// Memory and processor time of this program itself; `None` when Windows does not tell.
pub fn process_load() -> Option<ProcessLoad> {
    // SAFETY: the struct is made of integers only, so all-zero bytes are a valid value.
    let mut memory: PROCESS_MEMORY_COUNTERS_EX = unsafe { mem::zeroed() };
    memory.cb = mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    // SAFETY: the current process is always a valid handle, and the pointer leads to a writable
    // struct of the size `cb` announces.
    let counted = unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut memory as *mut PROCESS_MEMORY_COUNTERS_EX as *mut PROCESS_MEMORY_COUNTERS,
            memory.cb,
        )
    };
    // SAFETY: as above, with four writable FILETIMEs.
    let (mut created, mut exited, mut kernel, mut user): (FILETIME, FILETIME, FILETIME, FILETIME) =
        unsafe { mem::zeroed() };
    // SAFETY: the current process is always a valid handle, and the pointers lead to writable
    // FILETIMEs.
    let timed = unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    };
    if counted == 0 || timed == 0 {
        return None;
    }
    Some(ProcessLoad {
        working_set: memory.WorkingSetSize as u64,
        private: memory.PrivateUsage as u64,
        cpu_seconds: seconds(kernel) + seconds(user),
    })
}

/// A window procedure: handles one message sent to the window.
pub type WindowProcedure = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

/// The default handling for a message the program does not care about.
pub fn default_window_procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: the arguments are passed on exactly as the window procedure received them.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// Ends the message loop of the thread that calls it.
pub fn quit_message_loop() {
    // SAFETY: PostQuitMessage has no preconditions.
    unsafe { PostQuitMessage(0) };
}

/// A window that is never shown. It only exists so that Windows can deliver broadcast
/// messages (such as the power notifications) to the program.
pub struct MessageWindow {
    window: usize,
}

impl MessageWindow {
    /// Makes the window on the calling thread, which must then run [`Self::run_message_loop`].
    pub fn new(class_name: &str, title: &str, procedure: WindowProcedure) -> io::Result<Self> {
        let class = wide(class_name);
        let title = wide(title);
        // SAFETY: a null module name means the program itself.
        let instance = unsafe { GetModuleHandleW(null()) };
        // SAFETY: WNDCLASSEXW is a plain struct of integers and pointers; zero is a valid value
        // for every field that is not set below.
        let mut class_settings: WNDCLASSEXW = unsafe { std::mem::zeroed() };
        class_settings.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
        class_settings.lpfnWndProc = Some(procedure);
        class_settings.hInstance = instance;
        class_settings.lpszClassName = class.as_ptr();
        // SAFETY: the struct is completely filled in and the strings live until the call returns.
        if unsafe { RegisterClassExW(&class_settings) } == 0 {
            return Err(last_error());
        }
        // SAFETY: the class was just registered; an overlapped window of zero size with no
        // parent, menu or parameters is allowed.
        let window = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                title.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                null(),
            )
        };
        if window.is_null() {
            Err(last_error())
        } else {
            Ok(Self {
                window: window as usize,
            })
        }
    }

    fn raw(&self) -> HWND {
        self.window as HWND
    }

    /// The window as a plain number, for the thread that asks the message loop to end.
    pub fn id(&self) -> usize {
        self.window
    }

    /// Handles messages until [`quit_message_loop`] is called.
    /// Returns `false` when Windows reported an error while waiting for a message.
    pub fn run_message_loop(&self) -> bool {
        loop {
            // SAFETY: MSG is a plain struct of integers and pointers; GetMessageW fills it in.
            let mut message: MSG = unsafe { std::mem::zeroed() };
            // SAFETY: passes a valid pointer; the other arguments mean "any window, any message".
            let received = unsafe { GetMessageW(&mut message, null_mut(), 0, 0) };
            if received == 0 {
                return true;
            }
            if received == -1 {
                return false;
            }
            // SAFETY: `message` was just filled in by GetMessageW.
            unsafe {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            };
        }
    }
}

impl Drop for MessageWindow {
    fn drop(&mut self) {
        // SAFETY: the window belongs to this thread and is destroyed exactly once, here.
        unsafe { DestroyWindow(self.raw()) };
    }
}

/// Asks the message loop of the window with this [`MessageWindow::id`] to end; does nothing for 0.
pub fn post_close_to(window: usize) {
    if window == 0 {
        return;
    }
    // SAFETY: the number is the window that `MessageWindow::id` reported. If that window is
    // already gone, Windows rejects the message and nothing happens.
    unsafe { PostMessageW(window as HWND, WM_CLOSE, 0, 0) };
}
