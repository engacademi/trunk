; Trunk's installer. packaging/packages.py makes it, and docs/INSTALL.md describes it:
;   setup.exe                        for the person who runs it, without administrator rights
;   setup.exe /S                     the same without a window. The exit code is 0 when all is well
;   setup.exe /S /AllUsers           for everybody on this computer, run by an administrator
;   setup.exe /S /D=D:\Tools\Trunk   in another folder. This one comes last, without quotes
Unicode true
Target amd64-unicode
SetCompressor /SOLID lzma
!include MUI2.nsh
!include LogicLib.nsh
!include FileFunc.nsh
!include WinVer.nsh

Name "Trunk"
OutFile "${OUTPUT}"
RequestExecutionLevel user
ManifestDPIAware true
ManifestSupportedOS Win10
AllowSkipFiles off
SetDateSave off ; The date of the build would make every installer a different one.
ShowInstDetails nevershow
ShowUninstDetails nevershow
BrandingText "Eng Academi · Trunk ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey ProductName "Trunk"
VIAddVersionKey CompanyName "Eng Academi"
VIAddVersionKey FileDescription "Installs Trunk ${VERSION}"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey ProductVersion "${VERSION}"

!ifdef SIGN
    !uninstfinalize '${SIGN} "%1"' = 0
!endif

!define LISTED "Software\Microsoft\Windows\CurrentVersion\Uninstall\Eng Academi Trunk"
!define UNINSTALLER "uninstall-trunk.exe"

!define MUI_ICON "assets\brand\mark.ico"
!define MUI_UNICON "assets\brand\mark.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "packaging\windows\side.bmp"
!define MUI_WELCOMEFINISHPAGE_BITMAP_STRETCH AspectFitHeight
!define MUI_WELCOMEPAGE_TITLE "Trunk ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "Push, pull and compare your designs and simulation results.$\r$\n$\r$\nThis puts the Trunk app in your Start menu and the trunk command in your terminals, for you alone. It needs no administrator rights."
!define MUI_FINISHPAGE_TITLE "Trunk is installed"
!define MUI_FINISHPAGE_TEXT "Open the app and sign in, or open a new terminal and type$\r$\n$\r$\n    trunk auth login"
!define MUI_FINISHPAGE_RUN "$INSTDIR\trunk-gui.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Open Trunk"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!define MUI_UNCONFIRMPAGE_TEXT_TOP "Your projects, your settings and your sign-in stay on this computer."
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE English

; Where the PATH is, together with SetShellVarContext: of one person, or of the computer
Var PathRoot
Var PathKey
; Terminals that are opened from now on have the new PATH. Windows asks every window that is open, and each one that does not
; answer costs up to two seconds, so this is done once, at the end.
!macro TellWindows
    SendMessage ${HWND_BROADCAST} ${WM_SETTINGCHANGE} 0 "STR:Environment" /TIMEOUT=2000
!macroend

; For ChangePath: a folder, and whether it stays in the PATH
Var Entry
Var Keep

!macro Both UN
Function ${UN}ForMe
    SetShellVarContext current
    StrCpy $PathRoot -2147483647 ; HKEY_CURRENT_USER
    StrCpy $PathKey "Environment"
FunctionEnd

Function ${UN}ForAll
    SetShellVarContext all
    StrCpy $PathRoot -2147483646 ; HKEY_LOCAL_MACHINE
    StrCpy $PathKey "SYSTEM\CurrentControlSet\Control\Session Manager\Environment"
FunctionEnd

; Takes $Entry out of the PATH, and puts it at the end again when $Keep is 1.
; A PATH can be longer than any string in NSIS and would lose its end in one, so it is changed in memory of its own:
; $3 is that memory, $1 the type in the registry, $2 the size there. 0x1000FFFF is any type, with %NAMES% as they are.
Function ${UN}ChangePath
    System::Call 'advapi32::RegGetValueW(p $PathRoot, w "$PathKey", w "Path", i 0x1000FFFF, *i .r1, p 0, *i 0 r2) i .r0'
    ${If} $0 = 2 ; there is no PATH yet
        StrCpy $1 2 ; REG_EXPAND_SZ
        StrCpy $2 0
    ${ElseIf} $0 <> 0
        Return
    ${EndIf}
    StrLen $6 ";$Entry"
    IntOp $6 $6 * 2
    IntOp $0 $2 + $6
    IntOp $0 $0 + 16
    System::Alloc $0
    Pop $3
    ; ";first;second;" has every entry between two separators.
    System::Call 'kernel32::lstrcpyW(p r3, w ";")'
    ${If} $2 > 0
        IntPtrOp $4 $3 + 2
        System::Call 'advapi32::RegGetValueW(p $PathRoot, w "$PathKey", w "Path", i 0x1000FFFF, p 0, p r4, *i r2) i .r0'
        ${If} $0 <> 0
            System::Free $3
            Return
        ${EndIf}
        System::Call 'kernel32::lstrcatW(p r3, w ";")'
    ${EndIf}
    ${Do}
        System::Call 'shlwapi::StrStrIW(p r3, w ";$Entry;") p .r4'
        ${If} $4 P= 0
            ${ExitDo}
        ${EndIf}
        IntPtrOp $5 $4 + $6 ; the rest, which moves to the front with its last zero
        System::Call 'kernel32::lstrlenW(p r5) i .r0'
        IntOp $0 $0 + 1
        IntOp $0 $0 * 2
        System::Call 'kernel32::RtlMoveMemory(p r4, p r5, p r0)'
    ${Loop}
    ${If} $Keep = 1
        System::Call 'kernel32::lstrcatW(p r3, w "$Entry;")'
    ${EndIf}
    System::Call 'kernel32::lstrlenW(p r3) i .r0'
    ${If} $0 > 2
        ; Without the separators at both ends: the last one becomes the zero that ends the text.
        IntOp $0 $0 - 1
        IntOp $0 $0 * 2
        IntPtrOp $4 $3 + $0
        System::Call '*$4(&i2 0)'
        IntPtrOp $4 $3 + 2
        System::Call 'advapi32::RegSetKeyValueW(p $PathRoot, w "$PathKey", w "Path", i r1, p r4, i r0)'
    ${Else}
        System::Call 'advapi32::RegDeleteKeyValueW(p $PathRoot, w "$PathKey", w "Path")'
    ${EndIf}
    System::Free $3
FunctionEnd
!macroend
!insertmacro Both ""
!insertmacro Both "un."

Function .onInit
    ${IfNot} ${AtLeastWin10}
        MessageBox MB_OK|MB_ICONSTOP "Trunk needs Windows 10 or 11." /SD IDOK
        SetErrorLevel 2
        Quit
    ${EndIf}
    ${GetParameters} $0
    ClearErrors
    ${GetOptions} $0 "/AllUsers" $1
    ${If} ${Errors}
        Call ForMe
        StrCpy $1 "$LOCALAPPDATA\Programs"
    ${Else}
        UserInfo::GetAccountType
        Pop $0
        ${If} $0 != "Admin"
            MessageBox MB_OK|MB_ICONSTOP "Only an administrator can install Trunk for everybody. Without /AllUsers it is for you alone." /SD IDOK
            SetErrorLevel 2
            Quit
        ${EndIf}
        Call ForAll
        StrCpy $1 "$PROGRAMFILES64"
    ${EndIf}
    ; Where /D= says, or where it is already, or in the usual place
    ${If} $INSTDIR == ""
        ReadRegStr $INSTDIR SHCTX "${LISTED}" InstallLocation
    ${EndIf}
    ${If} $INSTDIR == ""
        StrCpy $INSTDIR "$1\Eng Academi\Trunk"
    ${EndIf}
FunctionEnd

; Only the programs that Trunk moved there. Somebody may have chosen a folder that had one called "old" already.
!macro DropOld
    Delete "$INSTDIR\old\trunk-*.exe"
    RMDir "$INSTDIR\old"
!macroend

; The new program takes the place of the old one in one step. Windows does not replace a program that is running, but
; lets it move: whoever has it open goes on with the old one until they close it.
!macro Replace NAME
    System::Call 'kernel32::MoveFileExW(w "$INSTDIR\${NAME}.new", w "$INSTDIR\${NAME}.exe", i 1) i .r0'
    ${If} $0 = 0
        CreateDirectory "$INSTDIR\old"
        System::Call 'kernel32::GetTickCount64() l .r1'
        System::Call 'kernel32::MoveFileExW(w "$INSTDIR\${NAME}.exe", w "$INSTDIR\old\${NAME}-$1.exe", i 0) i .r0'
        System::Call 'kernel32::MoveFileExW(w "$INSTDIR\${NAME}.new", w "$INSTDIR\${NAME}.exe", i 1) i .r0'
    ${EndIf}
    ${If} $0 = 0
        Call Failed
    ${EndIf}
!macroend

Function Failed
    Delete "$INSTDIR\trunk.new"
    Delete "$INSTDIR\trunk-gui.new"
    SetErrorLevel 2
    MessageBox MB_OK|MB_ICONSTOP "Trunk could not be written to $INSTDIR. Check that there is room and that you may write there, then try again." /SD IDOK
    Quit
FunctionEnd

Section
    SetOutPath $INSTDIR
    SetOverwrite try
    ClearErrors
    File /oname=trunk.new "${PROGRAMS}\trunk.exe"
    File /oname=trunk-gui.new "${PROGRAMS}\trunk-gui.exe"
    ${If} ${Errors}
        Call Failed
    ${EndIf}
    File "${NOTICES}\LICENSES.txt"
    File "${NOTICES}\rust-library.html"
    !insertmacro DropOld ; what was still running at the last update
    !insertmacro Replace trunk
    !insertmacro Replace trunk-gui
    WriteUninstaller "$INSTDIR\${UNINSTALLER}"

    ; Trunk 0.5 and older came by a script, with a folder for each version. Its sample project may have somebody's work
    ; in it, so only the programs go.
    ${If} $PathKey == "Environment"
        FindFirst $8 $9 "$LOCALAPPDATA\Programs\Eng Academi\Trunk\0.*"
        ${DoWhile} $9 != ""
            StrCpy $Entry "$LOCALAPPDATA\Programs\Eng Academi\Trunk\$9"
            Delete "$Entry\trunk.exe"
            Delete "$Entry\trunk-gui.exe"
            RMDir "$Entry"
            StrCpy $Keep 0
            Call ChangePath
            FindNext $8 $9
        ${Loop}
        FindClose $8
        Delete "$SMPROGRAMS\Eng Academi Trunk.lnk"
    ${EndIf}

    StrCpy $Entry $INSTDIR
    StrCpy $Keep 1
    Call ChangePath
    !insertmacro TellWindows
    CreateShortcut "$SMPROGRAMS\Trunk.lnk" "$INSTDIR\trunk-gui.exe" "" "" "" "" "" "Push, pull and compare designs and simulation results"

    WriteRegStr SHCTX "${LISTED}" DisplayName "Trunk"
    WriteRegStr SHCTX "${LISTED}" DisplayVersion "${VERSION}"
    WriteRegStr SHCTX "${LISTED}" DisplayIcon "$INSTDIR\trunk-gui.exe"
    WriteRegStr SHCTX "${LISTED}" Publisher "Eng Academi"
    WriteRegStr SHCTX "${LISTED}" URLInfoAbout "https://www.engacademi.org/trunk"
    WriteRegStr SHCTX "${LISTED}" InstallLocation "$INSTDIR"
    WriteRegStr SHCTX "${LISTED}" UninstallString '"$INSTDIR\${UNINSTALLER}"'
    WriteRegStr SHCTX "${LISTED}" QuietUninstallString '"$INSTDIR\${UNINSTALLER}" /S'
    WriteRegDWORD SHCTX "${LISTED}" NoModify 1
    WriteRegDWORD SHCTX "${LISTED}" NoRepair 1
    ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
    WriteRegDWORD SHCTX "${LISTED}" EstimatedSize $0
SectionEnd

Function un.onInit
    ReadRegStr $0 HKLM "${LISTED}" InstallLocation
    ${If} $0 == $INSTDIR
        Call un.ForAll
    ${Else}
        Call un.ForMe
    ${EndIf}
FunctionEnd

; Windows does not let go of a program that is open. After an update that may be an older one, in the folder "old".
!macro IsClosed NAME
    ${If} ${FileExists} "$INSTDIR\${NAME}.exe"
        FileOpen $0 "$INSTDIR\${NAME}.exe" a
        ${IfNot} ${Errors}
            FileClose $0
        ${EndIf}
    ${EndIf}
!macroend

Section un.Trunk
again:
    !insertmacro DropOld
    ClearErrors
    !insertmacro IsClosed trunk
    !insertmacro IsClosed trunk-gui
    ${If} ${FileExists} "$INSTDIR\old\trunk-*.exe"
        SetErrors
    ${EndIf}
    ${If} ${Errors}
        MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Trunk is still open. Close it, then try again." /SD IDCANCEL IDRETRY again
        SetErrorLevel 2
        Quit
    ${EndIf}
    ; Only what the installer brought: somebody may have chosen a folder that has other things in it.
    Delete "$INSTDIR\trunk.exe"
    Delete "$INSTDIR\trunk-gui.exe"
    Delete "$INSTDIR\LICENSES.txt"
    Delete "$INSTDIR\rust-library.html"
    Delete "$INSTDIR\${UNINSTALLER}"
    RMDir "$INSTDIR"
    RMDir "$INSTDIR\.."
    Delete "$SMPROGRAMS\Trunk.lnk"
    StrCpy $Entry $INSTDIR
    StrCpy $Keep 0
    Call un.ChangePath
    !insertmacro TellWindows
    DeleteRegKey SHCTX "${LISTED}"
    ; The 3D converter, about 190 MB, which Trunk gets again when somebody needs it
    SetShellVarContext current
    FindFirst $0 $1 "$LOCALAPPDATA\Eng Academi\Trunk\solidcraft-*"
    ${DoWhile} $1 != ""
        System::Call 'kernel32::GetFileAttributesW(w "$LOCALAPPDATA\Eng Academi\Trunk\$1") i .r2'
        IntOp $2 $2 & 0x400
        ${If} $2 = 0
            RMDir /r "$LOCALAPPDATA\Eng Academi\Trunk\$1"
        ${Else} ; a link to a folder on another drive. What is in there may be in use elsewhere
            RMDir "$LOCALAPPDATA\Eng Academi\Trunk\$1"
        ${EndIf}
        FindNext $0 $1
    ${Loop}
    FindClose $0
SectionEnd
