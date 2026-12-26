; Windows x64 engineering package. UAC may prompt for a *different* user.
; Capture the intended desktop SID before elevation, and require the elevated
; user to confirm it. Silent deployment requires an explicit elevated SID.
Unicode true
RequestExecutionLevel user
ManifestSupportedOS all
SetCompressor /SOLID zlib
SetOverwrite off
Name "Vesivo (Engineering)"
OutFile "${OUTPUT}"
Icon "${ICON}"
UninstallIcon "${ICON}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Vesivo"
VIAddVersionKey "FileDescription" "Vesivo Engineering Setup"
VIAddVersionKey "LegalCopyright" "Orivelle Labs"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
BrandingText "Vesivo · Windows x64 · ${VERSION}"
ShowInstDetails nevershow
ShowUninstDetails nevershow

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "x64.nsh"
!include "WinVer.nsh"
!ifdef SIGNTOOL
  !uninstfinalize '"${SIGNTOOL}" sign /sha1 ${CERT} /fd SHA256 /tr ${STAMP} /td SHA256 "%1"' = 0
  !uninstfinalize '"${SIGNTOOL}" verify /pa /tw "%1"' = 0
!endif

!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TEXT "Vesivo 工程版安装完成。请从原来的 Windows 账户打开开始菜单中的 Vesivo。"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_UNPAGE_FINISH
!insertmacro MUI_LANGUAGE "SimpChinese"

Var OwnerSid
Var Stage
Var ExitStatus

!macro StopSetup code message
  SetErrorLevel ${code}
  IfSilent +2
  MessageBox MB_OK|MB_ICONSTOP "${message}"
  Quit
!macroend

Function ReadDesktopSid
  StrCpy $OwnerSid ""
  System::Call 'advapi32::OpenProcessToken(p -1, i 8, *p .r0) i .r1'
  ${If} $1 = 0
    Return
  ${EndIf}
  System::Alloc 256
  Pop $2
  System::Call 'advapi32::GetTokenInformation(p r0, i 1, p r2, i 256, *i .r4) i .r1'
  System::Call 'kernel32::CloseHandle(p r0)'
  ${If} $1 <> 0
    System::Call '*$2(p .r3)'
    System::Call 'advapi32::ConvertSidToStringSidW(p r3, *p .r4) i .r1'
    ${If} $1 <> 0
      System::Call '*$4(&w128 .r5)'
      StrCpy $OwnerSid $5
      System::Call 'kernel32::LocalFree(p r4)'
    ${EndIf}
  ${EndIf}
  System::Free $2
FunctionEnd

Function .onInit
  SetShellVarContext all
  ${IfNot} ${IsNativeAMD64}
    !insertmacro StopSetup 81 "请在 Windows 11 x64 电脑上安装。"
  ${EndIf}
  ${IfNot} ${AtLeastWin10}
    !insertmacro StopSetup 81 "请在 Windows 11 x64 电脑上安装。"
  ${EndIf}
  System::Call 'shell32::IsUserAnAdmin() i .r0'
  ${If} $0 = 0
    ${If} ${Silent}
      !insertmacro StopSetup 82 "静默安装需要管理员权限和目标用户 SID。"
    ${EndIf}
    Call ReadDesktopSid
    ${If} $OwnerSid == ""
      !insertmacro StopSetup 83 "无法识别桌面账户。"
    ${EndIf}
    ClearErrors
    ExecShellWait "runas" "$EXEPATH" "/OwnerSid=$OwnerSid"
    ${If} ${Errors}
      !insertmacro StopSetup 84 "未取得管理员权限，安装已取消。"
    ${EndIf}
    Quit
  ${EndIf}

  ${GetParameters} $R0
  ${GetOptions} $R0 "/OwnerSid=" $OwnerSid
  StrCpy $1 $OwnerSid
  System::Call 'advapi32::ConvertStringSidToSidW(w r1, *p .r2) i .r0'
  ${If} $0 = 0
    !insertmacro StopSetup 85 "请从准备使用 Vesivo 的普通账户直接双击安装包，让安装程序发起提权。"
  ${EndIf}
  ; Re-encode to discard any non-canonical text before invoking the helper.
  System::Call 'advapi32::ConvertSidToStringSidW(p r2, *p .r4) i .r0'
  ${If} $0 = 0
    System::Call 'kernel32::LocalFree(p r2)'
    !insertmacro StopSetup 85 "无法验证桌面账户。"
  ${EndIf}
  System::Call '*$4(&w128 .r5)'
  System::Call 'kernel32::LocalFree(p r4)'
  StrCpy $3 256
  StrCpy $6 256
  System::Call 'advapi32::LookupAccountSidW(p 0, p r2, w .r7, *i r3, w .r8, *i r6, *i .r9) i .r0'
  System::Call 'kernel32::LocalFree(p r2)'
  ${If} $5 != $OwnerSid
  ${OrIf} $0 = 0
  ${OrIf} $9 <> 1
    !insertmacro StopSetup 85 "无法验证目标桌面账户。"
  ${EndIf}
  SetRegView 32
  ReadRegStr $0 HKLM "SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" "pv"
  SetRegView 64
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    !insertmacro StopSetup 86 "请先为所有用户安装 Microsoft Edge WebView2 Runtime，再运行安装程序。$\r$\nhttps://developer.microsoft.com/microsoft-edge/webview2/"
  ${EndIf}
  ${IfNot} ${Silent}
    MessageBox MB_OKCANCEL|MB_ICONINFORMATION "即将为 $8\$7 配置 Vesivo 工程版及专用飞书服务。$\r$\n$\r$\n请先退出所有用户的 Vesivo。此次操作会安装或修复所有用户共用的程序，并保留原有数据。" IDOK +3
    SetErrorLevel 2
    Quit
  ${EndIf}
FunctionEnd

Function un.onInit
  SetShellVarContext all
  SetRegView 64
  System::Call 'shell32::IsUserAnAdmin() i .r0'
  ${If} $0 = 0
    ${If} ${Silent}
      !insertmacro StopSetup 82 "静默卸载需要管理员权限。"
    ${EndIf}
    ClearErrors
    ExecShellWait "runas" "$PROGRAMFILES64\Vesivo\Uninstall.exe"
    ${If} ${Errors}
      !insertmacro StopSetup 84 "未取得管理员权限，卸载已取消。"
    ${EndIf}
    Quit
  ${EndIf}
  ${IfNot} ${Silent}
    MessageBox MB_OKCANCEL|MB_ICONEXCLAMATION "卸载将移除所有用户的 Vesivo 工程版程序和飞书服务，保留本地数据、设置和凭据。若需清除，请先在各自账户的设置中操作。请退出所有用户的 Vesivo 后继续。" IDOK +3
    SetErrorLevel 2
    Quit
  ${EndIf}
FunctionEnd

!macro BeginStage
  ; x86 Unicode NSIS stub, on native x64 Windows. One exclusive directory,
  ; with permissions set at creation time. Never extract into a user path.
  System::Alloc 16
  Pop $0
  System::Call 'ole32::CoCreateGuid(p r0) i .r1'
  ${If} $1 <> 0
    System::Free $0
    !insertmacro StopSetup 87 "无法生成临时安装位置。"
  ${EndIf}
  System::Call '*$0(i .r2,i .r3,i .r4,i .r5)'
  System::Free $0
  IntFmt $2 "%08x" $2
  IntFmt $3 "%08x" $3
  IntFmt $4 "%08x" $4
  IntFmt $5 "%08x" $5
  StrCpy $Stage "$PROGRAMFILES64\Vesivo.Setup-$2$3$4$5"
  StrCpy $1 $Stage
  System::Call 'advapi32::ConvertStringSecurityDescriptorToSecurityDescriptorW(w "O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;AU)",i 1,*p .r2,p 0) i .r0'
  ${If} $0 = 0
    !insertmacro StopSetup 88 "无法设置安装目录权限。"
  ${EndIf}
  System::Call '*(i 12,p r2,i 0) p .r3'
  System::Call 'kernel32::CreateDirectoryW(w r1,p r3) i .r0'
  System::Free $3
  System::Call 'kernel32::LocalFree(p r2)'
  ${If} $0 = 0
    !insertmacro StopSetup 89 "无法创建受保护的临时安装目录。"
  ${EndIf}
  SetOutPath "$Stage"
  File "${PAYLOAD}\resources\worker\vesivo-worker.exe"
!macroend

!macro RunStage command
  SetOutPath "$Stage"
  nsExec::ExecToStack '"$Stage\vesivo-worker.exe" --feishu-admin ${command}'
  Pop $ExitStatus
  Pop $0
  ${If} $ExitStatus == "error"
  ${OrIf} $ExitStatus == "timeout"
  ${OrIf} $ExitStatus == ""
    StrCpy $ExitStatus 90
  ${EndIf}
  SetOutPath "$PROGRAMFILES64"
  Delete "$Stage\vesivo-worker.exe"
  Delete "$Stage\payload.json"
  ; Remove only the files from our own extraction. Never remove data or
  ; traverse an old installation, even after a failed transaction.
  Delete "$Stage\app\resources\worker\vesivo-worker.exe"
  Delete "$Stage\app\resources\cli\lark-cli.exe"
  Delete "$Stage\app\resources\licenses\lark-cli-LICENSE"
  Delete "$Stage\app\resources\licenses\lucide-LICENSE"
  Delete "$Stage\app\resources\manifest.json"
  RMDir "$Stage\app\resources\worker"
  RMDir "$Stage\app\resources\cli"
  RMDir "$Stage\app\resources\licenses"
  RMDir "$Stage\app\resources"
  Delete "$Stage\app\Vesivo.exe"
  Delete "$Stage\app\Uninstall.exe"
  Delete "$Stage\app\LICENSE"
  Delete "$Stage\app\THIRD-PARTY-NOTICES.txt"
  RMDir "$Stage\app"
  RMDir "$Stage"
  ${If} $ExitStatus != 0
    !insertmacro StopSetup $ExitStatus "未能完成操作（$ExitStatus）。请退出所有用户的 Vesivo，检查安装目录和管理员权限后重新运行安装包。"
  ${EndIf}
  SetErrorLevel 0
!macroend

Section "Vesivo"
  !insertmacro BeginStage
  File "${SEAL}"
  SetOutPath "$Stage\app"
  File "${PAYLOAD}\Vesivo.exe"
  File "${PAYLOAD}\LICENSE"
  File "${PAYLOAD}\THIRD-PARTY-NOTICES.txt"
  WriteUninstaller "$Stage\app\Uninstall.exe"
  SetOutPath "$Stage\app\resources"
  File "${PAYLOAD}\resources\manifest.json"
  SetOutPath "$Stage\app\resources\cli"
  File "${PAYLOAD}\resources\cli\lark-cli.exe"
  SetOutPath "$Stage\app\resources\worker"
  File "${PAYLOAD}\resources\worker\vesivo-worker.exe"
  SetOutPath "$Stage\app\resources\licenses"
  File "${PAYLOAD}\resources\licenses\lark-cli-LICENSE"
  File "${PAYLOAD}\resources\licenses\lucide-LICENSE"
  !insertmacro RunStage "install $OwnerSid"
SectionEnd

Section "Uninstall"
  !insertmacro BeginStage
  !insertmacro RunStage "uninstall"
SectionEnd
