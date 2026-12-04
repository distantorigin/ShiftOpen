# ShiftOpen

ShiftOpen allows you to open files from Windows Explorer or the desktop using a secondary program. For example,
you could read Markdown in one app and edit it in another, or quickly swap between multiple versions of a program based on your needs.

The first time you press Shift+Enter on a file type, ShiftOpen asks which program to use.
Once you've selected a program, Shift+Enter will open the currently selected file. you can press Ctrl+Shift+Enter to pick a different one. Your choices are saved in %APPDATA%\ShiftOpen\shiftopen.conf, one file type per line:

```
.md = C:\Program Files\Notepad2\Notepad2.exe
```

## Install

Download `shiftopen-<version>-setup.exe` from the
[latest release](https://github.com/distantorigin/ShiftOpen/releases/latest) and run it.
Remove it from Settings > Apps.

To run ShiftOpen without installing it, download the `.zip` for your PC and unzip it
anywhere. It keeps its settings in a `shiftopen.conf` next to `shiftopen.exe` and doesn't
write anywhere else.

## Inspiration

Inspiration for writing this came from [this post](https://dragonscave.space/@jscholes/117723274860281122).

## Build

Run `installer\build.ps1`. It needs Rust with [llvm-mingw](https://github.com/mstorsjo/llvm-mingw) on `PATH` (or `-Toolchain msvc` with
Visual Studio), and [NSIS](https://nsis.sourceforge.io) for the installer.