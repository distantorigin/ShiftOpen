//! Talking to Windows and Explorer: which files are selected, which program to use, and
//! starting it.

use std::{
    ffi::{OsStr, OsString},
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};

use windows::{
    Win32::{
        Foundation::{E_FAIL, ERROR_CANCELLED, HWND},
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED,
                COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
                CoUninitialize, IDispatch, IServiceProvider,
            },
            Variant::VARIANT,
        },
        UI::{
            Shell::{
                CSIDL_DESKTOP, Common::COMDLG_FILTERSPEC, FOLDERID_ProgramFiles,
                FOS_DONTADDTORECENT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FileOpenDialog,
                IFileOpenDialog, IFolderView2, IShellBrowser, IShellDispatch2,
                IShellFolderViewDual, IShellItem, IShellWindows, IWebBrowser2, KF_FLAG_DEFAULT,
                SHGetKnownFolderItem, SID_STopLevelBrowser, SIGDN_FILESYSPATH, SVGIO_BACKGROUND,
                SWC_DESKTOP, SWFO_NEEDDISPATCH, ShellExecuteW, ShellWindows,
            },
            WindowsAndMessaging::{FindWindowExW, SW_SHOWNORMAL},
        },
    },
    core::{BSTR, Error, HRESULT, HSTRING, Interface, PCSTR, PCWSTR, Result, w},
};

/// COM for the current thread, for as long as this value lives.
pub struct Com(());

impl Com {
    pub fn init() -> Result<Self> {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()? };
        Ok(Self(()))
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

pub fn shell_windows() -> Result<IShellWindows> {
    unsafe { CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER) }
}

/// The file view in `top`, an Explorer window or the desktop. In a window with tabs, that's
/// the view in the tab you can see.
pub fn view_for(windows: &IShellWindows, top: HWND, desktop: bool) -> Result<IFolderView2> {
    let browser = if desktop {
        desktop_browser(windows)?
    } else {
        window_browser(windows, top)?
    };
    unsafe { browser.QueryActiveShellView()?.cast() }
}

fn window_browser(windows: &IShellWindows, top: HWND) -> Result<IShellBrowser> {
    unsafe {
        // The visible tab comes first among a window's ShellTabWindowClass children.
        let active_tab = FindWindowExW(Some(top), None, w!("ShellTabWindowClass"), None).ok();
        for i in 0..windows.Count()? {
            let Ok(web) = windows
                .Item(&VARIANT::from(i))
                .and_then(|d| d.cast::<IWebBrowser2>())
            else {
                continue;
            };
            if web.HWND().map(|h| h.0) != Ok(top.0 as isize) {
                continue;
            }
            let browser: IShellBrowser = web
                .cast::<IServiceProvider>()?
                .QueryService(&SID_STopLevelBrowser)?;
            if let Some(tab) = active_tab
                && browser.GetWindow()? != tab
            {
                continue;
            }
            return Ok(browser);
        }
        Err(E_FAIL.into())
    }
}

fn desktop_browser(windows: &IShellWindows) -> Result<IShellBrowser> {
    unsafe {
        let mut hwnd = 0;
        let desktop = windows.FindWindowSW(
            &VARIANT::from(CSIDL_DESKTOP as i32),
            &VARIANT::default(),
            SWC_DESKTOP,
            &mut hwnd,
            SWFO_NEEDDISPATCH,
        )?;
        desktop
            .cast::<IServiceProvider>()?
            .QueryService(&SID_STopLevelBrowser)
    }
}

pub struct Selection {
    /// Selected regular files.
    pub files: Vec<PathBuf>,
    /// Whether anything else was selected too, such as folders.
    pub others: bool,
}

pub fn selection(view: &IFolderView2) -> Result<Selection> {
    let mut selection = Selection {
        files: Vec::new(),
        others: false,
    };
    unsafe {
        let Ok(items) = view.GetSelection(false) else {
            return Ok(selection);
        };
        for i in 0..items.GetCount()? {
            match items.GetItemAt(i).ok().and_then(|item| fs_path(&item)) {
                Some(path) if path.is_file() => selection.files.push(path),
                _ => selection.others = true,
            }
        }
    }
    Ok(selection)
}

/// Opens the selection the way Enter does.
pub fn open_normally(view: &IFolderView2) -> Result<()> {
    unsafe { view.InvokeVerbOnSelection(PCSTR::null()) }
}

fn fs_path(item: &IShellItem) -> Option<PathBuf> {
    unsafe {
        let raw = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = PathBuf::from(OsString::from_wide(raw.as_wide()));
        CoTaskMemFree(Some(raw.0 as _));
        Some(path)
    }
}

/// Asks for a program in the standard Open dialog, titled `title`. `None` if cancelled.
pub fn pick_program(owner: Option<HWND>, title: &str) -> Result<Option<String>> {
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetTitle(&HSTRING::from(title))?;
        dialog.SetOkButtonLabel(w!("Use this program"))?;
        dialog.SetFileTypes(&[
            COMDLG_FILTERSPEC {
                pszName: w!("Programs"),
                pszSpec: w!("*.exe;*.com;*.bat;*.cmd"),
            },
            COMDLG_FILTERSPEC {
                pszName: w!("All files"),
                pszSpec: w!("*.*"),
            },
        ])?;
        dialog.SetOptions(
            dialog.GetOptions()? | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM | FOS_DONTADDTORECENT,
        )?;
        if let Ok(folder) =
            SHGetKnownFolderItem::<IShellItem>(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None)
        {
            dialog.SetDefaultFolder(&folder)?;
        }
        match dialog.Show(owner) {
            Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => return Ok(None),
            other => other?,
        }
        Ok(fs_path(&dialog.GetResult()?).map(|p| p.to_string_lossy().into_owned()))
    }
}

/// Starts `program` on `file`. With `explorer`, Explorer starts it, so the program comes
/// to the front and runs as the signed-in user. Without it, or if that fails, ShiftOpen
/// starts it.
pub fn launch(explorer: Option<&IShellWindows>, program: &str, file: &Path) -> Result<()> {
    let mut args = OsString::from("\"");
    args.push(file);
    args.push("\"");
    let dir = file.parent().unwrap_or(Path::new("")).as_os_str();
    if let Some(explorer) = explorer
        && via_explorer(explorer, program, &args, dir).is_ok()
    {
        return Ok(());
    }
    shell_execute(w!("open"), OsStr::new(program), &args, dir)
}

fn via_explorer(windows: &IShellWindows, program: &str, args: &OsStr, dir: &OsStr) -> Result<()> {
    let bstr = |s: &OsStr| BSTR::from_wide(&HSTRING::from(s));
    unsafe {
        let view = desktop_browser(windows)?.QueryActiveShellView()?;
        let background: IDispatch = view.GetItemObject(SVGIO_BACKGROUND)?;
        let shell: IDispatch = background.cast::<IShellFolderViewDual>()?.Application()?;
        shell.cast::<IShellDispatch2>()?.ShellExecute(
            &BSTR::from(program),
            &VARIANT::from(bstr(args)),
            &VARIANT::from(bstr(dir)),
            &VARIANT::from(BSTR::from("open")),
            &VARIANT::from(SW_SHOWNORMAL.0),
        )
    }
}

/// Opens a text file in its editor, or in Notepad when its type has none.
pub fn edit_text(path: &Path) -> Result<()> {
    let empty = OsStr::new("");
    shell_execute(w!("edit"), path.as_os_str(), empty, empty).or_else(|_| {
        let mut args = OsString::from("\"");
        args.push(path);
        args.push("\"");
        shell_execute(w!("open"), OsStr::new("notepad.exe"), &args, empty)
    })
}

fn shell_execute(verb: PCWSTR, file: &OsStr, args: &OsStr, dir: &OsStr) -> Result<()> {
    let result = unsafe {
        ShellExecuteW(
            None,
            verb,
            &HSTRING::from(file),
            &HSTRING::from(args),
            &HSTRING::from(dir),
            SW_SHOWNORMAL,
        )
    };
    // ShellExecute reports success with a value above 32.
    if result.0 as isize > 32 {
        Ok(())
    } else {
        Err(Error::from_thread())
    }
}
