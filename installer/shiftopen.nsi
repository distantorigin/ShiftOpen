; ShiftOpen setup. One installer carries the ARM64, x64 and x86 builds and installs the one
; that matches the PC. It installs for the current user only, so it never asks for admin rights.
;
; installer/build.ps1 builds it. By hand:
;   makensis /DVersion=0.1.0 /DArm64Exe=<path> /DX64Exe=<path> /DX86Exe=<path> /DOutFile=<path> shiftopen.nsi

Unicode true
SetCompressor /SOLID lzma
RequestExecutionLevel user

!include "MUI2.nsh"
!include "x64.nsh"
!include "LogicLib.nsh"
!include "nsDialogs.nsh"

!ifndef Version
	!define Version "0.0.0"
!endif
!ifndef OutFile
	!define OutFile "..\target\installer\shiftopen-setup.exe"
!endif

!define AppKey "Software\Microsoft\Windows\CurrentVersion\Uninstall\ShiftOpen"
!define RunKey "Software\Microsoft\Windows\CurrentVersion\Run"

Name "ShiftOpen"
OutFile "${OutFile}"
InstallDir "$LOCALAPPDATA\Programs\ShiftOpen"
BrandingText "ShiftOpen ${Version}"

; Whether ShiftOpen should start at sign-in. On for a new install, and an upgrade keeps the
; old choice.
Var StartAtSignIn

!define MUI_WELCOMEPAGE_TITLE "ShiftOpen"
!define MUI_WELCOMEPAGE_TEXT "ShiftOpen opens a file in Explorer with a second program when you press Shift+Enter. Enter still opens it the usual way.$\r$\n$\r$\nThe first time you use Shift+Enter on a type of file, ShiftOpen asks which program to use. Ctrl+Shift+Enter picks a different one.$\r$\n$\r$\nShiftOpen installs for your account only, in $INSTDIR."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES

!define MUI_FINISHPAGE_TITLE "ShiftOpen is installed"
!define MUI_FINISHPAGE_TEXT "Select a file in Explorer and press Shift+Enter to try it. To remove ShiftOpen, use Settings > Apps."
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_TEXT "Start ShiftOpen now"
!define MUI_FINISHPAGE_RUN_FUNCTION StartShiftOpen
!define MUI_FINISHPAGE_SHOWREADME ""
!define MUI_FINISHPAGE_SHOWREADME_TEXT "Start ShiftOpen when I sign in"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION StartAtSignInOn
!define MUI_PAGE_CUSTOMFUNCTION_SHOW FinishShow
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE FinishLeave
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

; ShiftOpen keeps shiftopen.exe open while it runs. `--quit` closes it and waits until it's
; gone.
!macro StopShiftOpen un
	Function ${un}StopShiftOpen
		${If} ${FileExists} "$INSTDIR\shiftopen.exe"
			ExecWait '"$INSTDIR\shiftopen.exe" --quit'
		${EndIf}
	FunctionEnd
!macroend
!insertmacro StopShiftOpen ""
!insertmacro StopShiftOpen "un."

Function .onInit
	StrCpy $StartAtSignIn 1
	ReadRegStr $0 HKCU "${AppKey}" "InstallLocation"
	${If} $0 != ""
		ReadRegStr $1 HKCU "${RunKey}" "ShiftOpen"
		${If} $1 == ""
			StrCpy $StartAtSignIn 0
		${EndIf}
	${EndIf}
FunctionEnd

Section
	Call StopShiftOpen
	SetOutPath "$INSTDIR"
	${If} ${IsNativeARM64}
		File "/oname=shiftopen.exe" "${Arm64Exe}"
	${ElseIf} ${IsNativeAMD64}
		File "/oname=shiftopen.exe" "${X64Exe}"
	${Else}
		File "/oname=shiftopen.exe" "${X86Exe}"
	${EndIf}
	WriteUninstaller "$INSTDIR\uninstall.exe"
	CreateShortCut "$SMPROGRAMS\ShiftOpen.lnk" "$INSTDIR\shiftopen.exe"

	WriteRegStr HKCU "${AppKey}" "DisplayName" "ShiftOpen"
	WriteRegStr HKCU "${AppKey}" "DisplayVersion" "${Version}"
	WriteRegStr HKCU "${AppKey}" "DisplayIcon" "$INSTDIR\shiftopen.exe"
	WriteRegStr HKCU "${AppKey}" "InstallLocation" "$INSTDIR"
	WriteRegStr HKCU "${AppKey}" "UninstallString" '"$INSTDIR\uninstall.exe"'
	WriteRegStr HKCU "${AppKey}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
	WriteRegDWORD HKCU "${AppKey}" "NoModify" 1
	WriteRegDWORD HKCU "${AppKey}" "NoRepair" 1

	; The finish page doesn't appear in a silent install, so apply the choice and start
	; ShiftOpen here.
	${If} ${Silent}
		${If} $StartAtSignIn == 1
			Call StartAtSignInOn
		${EndIf}
		Call StartShiftOpen
	${EndIf}
SectionEnd

Function StartShiftOpen
	Exec '"$INSTDIR\shiftopen.exe" --quiet'
FunctionEnd

Function StartAtSignInOn
	WriteRegStr HKCU "${RunKey}" "ShiftOpen" '"$INSTDIR\shiftopen.exe" --quiet'
FunctionEnd

Function FinishShow
	${NSD_SetState} $mui.FinishPage.ShowReadme $StartAtSignIn
FunctionEnd

; MUI calls StartAtSignInOn when the box is checked. Clearing it has to remove the entry.
Function FinishLeave
	${NSD_GetState} $mui.FinishPage.ShowReadme $0
	${If} $0 == ${BST_UNCHECKED}
		DeleteRegValue HKCU "${RunKey}" "ShiftOpen"
	${EndIf}
FunctionEnd

Section "Uninstall"
	Call un.StopShiftOpen
	Delete "$INSTDIR\shiftopen.exe"
	Delete "$INSTDIR\uninstall.exe"
	RMDir "$INSTDIR"
	Delete "$SMPROGRAMS\ShiftOpen.lnk"
	DeleteRegValue HKCU "${RunKey}" "ShiftOpen"
	DeleteRegKey HKCU "${AppKey}"
	; %APPDATA%\ShiftOpen\shiftopen.conf stays, so a reinstall remembers your programs.
SectionEnd
