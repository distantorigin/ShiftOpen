//! A low-level keyboard hook catches Shift+Enter while the keyboard focus is in an Explorer
//! file view and hands it to a worker thread, which reads the selection and opens the
//! files. Every other key press goes through untouched.
//!
//! The installer starts ShiftOpen at sign-in and stops it with `--quit` before it replaces
//! or removes shiftopen.exe.

use std::{
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::Duration,
};

use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, WPARAM},
        System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RETURN, VK_RWIN,
                VK_SHIFT,
            },
            Shell::{
                NIF_ICON, NIF_INFO, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE, NIM_MODIFY,
                NOTIFYICONDATAW, Shell_NotifyIconW,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{Error, PCWSTR, w},
};

use crate::{Result, open, shell};

const CLASS: PCWSTR = w!("ShiftOpen.Listener");

/// A Shift+Enter to act on: the Explorer window it went to (as a number, because `HWND`
/// can't cross threads) and whether Ctrl was down, which means "choose the program again".
struct Request {
    window: isize,
    choose: bool,
}

static REQUESTS: OnceLock<Sender<Request>> = OnceLock::new();
/// Set while an Enter press is being swallowed, so its repeats and key-up are swallowed too.
static SWALLOWING: AtomicBool = AtomicBool::new(false);

/// Runs until `--quit` or sign-out. Unless `quiet`, it says that it has started, for
/// someone who started it by hand. The installer starts it with `--quiet`.
pub fn run(quiet: bool) -> Result {
    unsafe {
        let _instance = CreateMutexW(None, false, w!("Local\\shiftopen.single-instance"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            // The copy that's running shows the balloon, since it has a window for it.
            if !quiet && let Ok(running) = FindWindowExW(Some(HWND_MESSAGE), None, CLASS, None) {
                let _ = PostMessageW(Some(running), WM_ANNOUNCE, WPARAM(1), LPARAM(0));
            }
            return Ok(());
        }

        let (sender, requests) = mpsc::channel();
        let _ = REQUESTS.set(sender);
        thread::spawn(move || worker(requests));

        let module = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(listener_proc),
            hInstance: module.into(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(Error::from_thread().into());
        }
        // A message-only window, so `--quit` has something to close and the balloon has an
        // owner.
        let listener = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            CLASS,
            CLASS,
            WINDOW_STYLE::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(module.into()),
            None,
        )?;
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), Some(module.into()), 0)?;
        if !quiet {
            announce(listener, STARTED);
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            DispatchMessageW(&msg);
        }
        let _ = UnhookWindowsHookEx(hook);
        remove_tray_icon(listener);
    }
    Ok(())
}

/// Posted to the listener to show a balloon: WPARAM 0 for `STARTED`, 1 for `ALREADY_RUNNING`.
const WM_ANNOUNCE: u32 = WM_APP + 1;
const STARTED: &str = "ShiftOpen is running. Select a file in Explorer and press Shift+Enter \
                       to open it with a second program.";
const ALREADY_RUNNING: &str = "ShiftOpen is already running. Select a file in Explorer and \
                               press Shift+Enter to open it with a second program.";
/// How long the tray icon stays after a balloon, so the balloon has time to be seen.
const BALLOON_MS: u32 = 10_000;

/// Shows `text` in a balloon from a tray icon that's there only for the balloon. Windows
/// 10 and 11 show it as a notification. If that fails, a message box says it instead.
fn announce(listener: HWND, text: &str) {
    let mut data = tray_icon(listener);
    data.uFlags = NIF_ICON | NIF_TIP | NIF_INFO;
    data.hIcon = unsafe { LoadIconW(None, IDI_APPLICATION) }.unwrap_or_default();
    data.dwInfoFlags = NIIF_INFO;
    // Assigned whole: on x86 this struct is packed, so its fields can't be borrowed.
    data.szTip = wide("ShiftOpen");
    data.szInfoTitle = wide("ShiftOpen");
    data.szInfo = wide(text);
    let shown = unsafe {
        Shell_NotifyIconW(NIM_MODIFY, &data).as_bool()
            || Shell_NotifyIconW(NIM_ADD, &data).as_bool()
    };
    if shown {
        unsafe { SetTimer(Some(listener), 1, BALLOON_MS, None) };
    } else {
        let text = text.to_owned();
        // On its own thread, so Shift+Enter keeps working while the box is open.
        thread::spawn(move || crate::notice(&text));
    }
}

fn remove_tray_icon(listener: HWND) {
    unsafe {
        let _ = KillTimer(Some(listener), 1);
        let _ = Shell_NotifyIconW(NIM_DELETE, &tray_icon(listener));
    }
}

fn tray_icon(listener: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: listener,
        uID: 1,
        ..Default::default()
    }
}

/// `text` as a fixed-size, null-terminated UTF-16 field, cut short if needed.
fn wide<const N: usize>(text: &str) -> [u16; N] {
    let mut field = [0; N];
    for (slot, unit) in field.iter_mut().zip(text.encode_utf16().take(N - 1)) {
        *slot = unit;
    }
    field
}

/// Asks a running ShiftOpen to close and waits up to five seconds for it to go, so the
/// installer can replace shiftopen.exe right after.
pub fn quit_running() {
    let find = || unsafe { FindWindowExW(Some(HWND_MESSAGE), None, CLASS, None).ok() };
    let Some(window) = find() else { return };
    unsafe {
        let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
    for _ in 0..50 {
        if find().is_none() {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
}

unsafe extern "system" fn listener_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ANNOUNCE => {
            announce(
                hwnd,
                if wparam.0 == 1 {
                    ALREADY_RUNNING
                } else {
                    STARTED
                },
            );
            LRESULT(0)
        }
        WM_TIMER => {
            remove_tray_icon(hwnd);
            LRESULT(0)
        }
        WM_CLOSE => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Windows drops a low-level hook that's slow to answer, so this only decides and queues.
unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let key = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
    if code == HC_ACTION as i32 && key.vkCode == u32::from(VK_RETURN.0) {
        if matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
            if SWALLOWING.load(Relaxed) {
                return LRESULT(1); // auto-repeat
            }
            if let Some(request) = intercept()
                && let Some(requests) = REQUESTS.get()
                && requests.send(request).is_ok()
            {
                SWALLOWING.store(true, Relaxed);
                return LRESULT(1);
            }
        } else if SWALLOWING.swap(false, Relaxed) {
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn pressed(key: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(i32::from(key.0)) < 0 }
}

/// A request if this Enter comes with Shift (Ctrl optional) and goes to an Explorer file view.
fn intercept() -> Option<Request> {
    if !pressed(VK_SHIFT) || [VK_MENU, VK_LWIN, VK_RWIN].into_iter().any(pressed) {
        return None;
    }
    unsafe {
        let top = GetForegroundWindow();
        if !matches!(
            class_name(top).as_str(),
            "CabinetWClass" | "Progman" | "WorkerW"
        ) {
            return None;
        }
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        GetGUIThreadInfo(GetWindowThreadProcessId(top, None), &mut info).ok()?;
        // Leave the key alone while a menu is open or the rename box has the focus.
        if !info.hwndMenuOwner.is_invalid()
            || info.hwndFocus.is_invalid()
            || class_name(info.hwndFocus) == "Edit"
        {
            return None;
        }
        let mut window = info.hwndFocus;
        for _ in 0..16 {
            if class_name(window) == "SHELLDLL_DefView" {
                return Some(Request {
                    window: top.0 as isize,
                    choose: pressed(VK_CONTROL),
                });
            }
            if window == top {
                break;
            }
            window = GetAncestor(window, GA_PARENT);
            if window.is_invalid() {
                break;
            }
        }
        None
    }
}

fn class_name(window: HWND) -> String {
    let mut buf = [0u16; 64];
    let len = unsafe { GetClassNameW(window, &mut buf) };
    String::from_utf16_lossy(&buf[..usize::try_from(len).unwrap_or(0)])
}

/// Handles requests one at a time, so two quick presses can't open two dialogs that
/// overwrite each other's change to the list of programs. COM starts with the first
/// request rather than at launch.
fn worker(requests: Receiver<Request>) {
    let mut com = None;
    for request in requests {
        if com.is_none() {
            match shell::Com::init() {
                Ok(started) => com = Some(started),
                Err(e) => {
                    crate::warn(&format!("ShiftOpen couldn't start. {e}"));
                    continue;
                }
            }
        }
        if let Err(e) = open_selection(HWND(request.window as _), request.choose) {
            crate::warn(&format!("ShiftOpen couldn't open the file. {e}"));
        }
    }
}

fn open_selection(top: HWND, choose: bool) -> Result {
    let explorer = shell::shell_windows()?;
    let desktop = class_name(top) != "CabinetWClass";
    let view = shell::view_for(&explorer, top, desktop)?;
    let selection = shell::selection(&view)?;
    if selection.files.is_empty() {
        // Folders and other non-files have no second program: open them as Enter would.
        if selection.others {
            shell::open_normally(&view)?;
        }
        return Ok(());
    }
    open::open_files(Some(top), Some(&explorer), &selection.files, choose)
}
