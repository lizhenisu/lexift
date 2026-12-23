Unicode true
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID zlib
SetDatablockOptimize on
SetOverwrite on
CRCCheck force
!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "x64.nsh"
!include "LogicLib.nsh"
!include "Sections.nsh"
!include "nsDialogs.nsh"

!define IDKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\LexiftNext"
!define EXE "lexift-next.exe"
!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_WELCOMEFINISHPAGE_BITMAP "${BITMAPS}\welcome.bmp"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "${BITMAPS}\welcome.bmp"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP_STRETCH "AspectFitHeight"
!define MUI_WELCOMEFINISHPAGE_BITMAP_STRETCH "AspectFitHeight"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP_STRETCH "AspectFitHeight"
!define MUI_HEADERIMAGE_BITMAP "${BITMAPS}\header.bmp"
!define MUI_HEADERIMAGE_UNBITMAP "${BITMAPS}\header.bmp"
!define MUI_ABORTWARNING
!define MUI_UNABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "$(OpenNow)"
!define MUI_COMPONENTSPAGE_SMALLDESC
!define MUI_WELCOMEPAGE_TITLE "$(Intro)"
!define MUI_WELCOMEPAGE_TEXT "$(IntroText)"
!define MUI_DIRECTORYPAGE_TEXT_TOP "$(Location)"


Name "Lexift Next"
BrandingText "Lexift Next  ${VERSION}"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\Lexift Next"
ShowInstDetails nevershow
ShowUninstDetails nevershow
VIProductVersion "${NUMBER}"
!macro versionInfo lang
  VIAddVersionKey /LANG=${lang} "ProductName" "Lexift Next"
  VIAddVersionKey /LANG=${lang} "ProductVersion" "${VERSION}"
  VIAddVersionKey /LANG=${lang} "CompanyName" "Lexift"
  VIAddVersionKey /LANG=${lang} "FileDescription" "Lexift Next Setup"
  VIAddVersionKey /LANG=${lang} "FileVersion" "${VERSION}"
  VIAddVersionKey /LANG=${lang} "LegalCopyright" "Copyright (c) Lexift contributors"
!macroend
!insertmacro versionInfo 1033
!insertmacro versionInfo 2052

Var Mode
Var Status
Var OptionControl

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
UninstPage custom un.ShowOption un.ReadOption
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_UNPAGE_FINISH
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"
SetFont /LANG=${LANG_SIMPCHINESE} "Microsoft YaHei UI" 9
SetFont /LANG=${LANG_ENGLISH} "Segoe UI" 9

!macro text key en zh
  LangString ${key} ${LANG_ENGLISH} "${en}"
  LangString ${key} ${LANG_SIMPCHINESE} "${zh}"
!macroend
!insertmacro text Intro "Install Lexift Next" "安装 Lexift Next"
!insertmacro text IntroText "Press Alt+Space to open the command panel. To change the shortcut, right-click the tray icon and open settings.$\r$\n$\r$\nLexift Next installs for your account and keeps the original Lexift app and data intact." "按 Alt+Space 打开快捷面板，处理选中文字或搜索操作。右键单击托盘图标可打开设置。$\r$\n$\r$\n仅为当前账户安装。旧版 Lexift 及其数据保持不变。"
!insertmacro text Location "Choose an empty folder named Lexift Next. An upgrade keeps your settings and command history." "请选择名为 Lexift Next 的空文件夹。升级时会保留设置与最近命令。"
!insertmacro text MainPart "Lexift Next" "Lexift Next"
!insertmacro text MainDesc "Includes the application, licenses and Start menu shortcut." "安装应用、许可文件和开始菜单快捷方式。"
!insertmacro text DeskPart "Desktop shortcut" "桌面快捷方式"
!insertmacro text DeskDesc "Add a shortcut to your desktop." "在当前账户的桌面创建快捷方式。"
!insertmacro text OpenNow "Start Lexift Next" "启动 Lexift Next"
!insertmacro text Removing "Remove Lexift Next and its shortcuts from this account. Your data is kept by default." "移除当前账户中的 Lexift Next 及其快捷方式。默认保留应用数据。"
!insertmacro text RemovalTitle "Uninstall Lexift Next" "卸载 Lexift Next"
!insertmacro text RemovalNote "The original Lexift app will not be affected." "原有 Lexift 应用及其数据保持不变。"
!insertmacro text ClearData "Also delete my Lexift Next data" "同时删除我的 Lexift Next 数据"
!insertmacro text PurgeNote "Deletes settings, history, saved translation credentials and OCR resources. Exported files are kept." "将清除设置、历史记录、已保存的翻译凭证和 OCR 资源。已导出的文件会保留。"
!insertmacro text PurgeFailed "Some data could not be verified or removed. To keep your data, run the uninstaller again with the deletion option cleared." "部分数据无法核实或清除。如需保留数据，请重新运行卸载程序并取消勾选删除选项。"
!insertmacro text CleanupFailed "Changes took effect, but some temporary backups could not be removed. They may still contain your data." "更改已生效，但部分临时备份未能清除，其中可能仍有你的数据。"
!insertmacro text Busy "Quit Lexift Next from the system tray and try again." "请先从托盘退出 Lexift Next，再重试。"
!insertmacro text WrongDir "Choose a local folder named Lexift Next. Avoid linked folders and very long paths." "请使用名为 Lexift Next 的本地文件夹，避免使用链接或过长的路径。"
!insertmacro text Foreign "An existing file or registration could not be verified. Check the installation folder and shortcuts." "无法核实已有文件或登记项的归属。请检查安装目录及快捷方式。"
!insertmacro text Newer "A newer version is already installed." "已安装更高版本。"
!insertmacro text Failed "The operation could not finish. Check available space, file permissions and shortcuts, then try again." "操作未完成。请检查可用空间、文件权限和快捷方式后重试。"
!insertmacro text Unsupported "Lexift Next requires 64-bit Windows." "Lexift Next 需要 64 位 Windows。"

!macro checkResult
  ${If} $Status != 0
    StrCpy $0 "$(Failed)"
    ${If} $Status == 10
      StrCpy $0 "$(Busy)"
    ${ElseIf} $Status == 11
      StrCpy $0 "$(WrongDir)"
    ${ElseIf} $Status == 12
      StrCpy $0 "$(Foreign)"
    ${ElseIf} $Status == 13
      StrCpy $0 "$(Newer)"
    ${ElseIf} $Status == 18
      StrCpy $0 "$(PurgeFailed)"
    ${ElseIf} $Status == 19
      StrCpy $0 "$(CleanupFailed)"
    ${EndIf}
    MessageBox MB_OK|MB_ICONEXCLAMATION "$0" /SD IDOK
    SetErrorLevel 2
    ${If} $Status >= 10
    ${AndIf} $Status <= 19
      SetErrorLevel $Status
    ${EndIf}
    Abort
  ${EndIf}
!macroend

Section "$(MainPart)" MainPart
  SectionIn RO
  InitPluginsDir
  SetOutPath "$PLUGINSDIR"
  File /oname=deploy.exe "${DEPLOY}"
  SetOutPath "$PLUGINSDIR\payload"
  File /oname=lexift-next.exe "${BINARY}"
  File /oname=LICENSE.txt "${LICENSE}"
  File /oname=THIRD-PARTY-NOTICES.txt "${NOTICES}"
  WriteUninstaller "$PLUGINSDIR\payload\Uninstall.exe"
  SetOutPath "$PLUGINSDIR"
  IfSilent activate
  StrCpy $Mode "no"
  ${If} ${SectionIsSelected} 1
    StrCpy $Mode "yes"
  ${EndIf}
  activate:
  nsExec::Exec '"$PLUGINSDIR\deploy.exe" install "$INSTDIR" $Mode'
  Pop $Status
  !insertmacro checkResult
SectionEnd

Section /o "$(DeskPart)" DeskPart
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${MainPart} "$(MainDesc)"
  !insertmacro MUI_DESCRIPTION_TEXT ${DeskPart} "$(DeskDesc)"
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function .onInit
  !ifdef PROOF_LANG
    StrCpy $LANGUAGE ${PROOF_LANG}
  !endif
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "$(Unsupported)" /SD IDOK
    SetErrorLevel 2
    Abort
  ${EndIf}
  SetShellVarContext current
  SetRegView 64
  ReadRegStr $0 HKCU "${IDKEY}" "InstallId"
  ${If} $0 == "com.lexift.next"
    ReadRegStr $1 HKCU "${IDKEY}" "InstallLocation"
    ${If} $INSTDIR == "$LOCALAPPDATA\Programs\Lexift Next"
    ${AndIf} $1 != ""
      StrCpy $INSTDIR "$1"
    ${EndIf}
    ReadRegStr $2 HKCU "${IDKEY}" "DesktopSHA256"
    ${If} $2 != ""
    ${AndIf} ${FileExists} "$DESKTOP\Lexift Next.lnk"
      !insertmacro SelectSection ${DeskPart}
    ${EndIf}
  ${EndIf}
  StrCpy $Mode "keep"
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/DESKTOP" $1
  ${IfNot} ${Errors}
    StrCpy $Mode "yes"
    !insertmacro SelectSection ${DeskPart}
  ${EndIf}
FunctionEnd

Function un.onInit
  !ifdef PROOF_LANG
    StrCpy $LANGUAGE ${PROOF_LANG}
  !endif
  SetShellVarContext current
  SetRegView 64
  StrCpy $Mode "keep"
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/DELETEUSERDATA" $1
  ${IfNot} ${Errors}
  ${AndIf} ${Silent}
  ${AndIf} $1 == ""
    StrCpy $Mode "purge"
  ${EndIf}
FunctionEnd

Function un.ShowOption
  !insertmacro MUI_HEADER_TEXT "$(RemovalTitle)" "$(RemovalNote)"
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == error
    Abort
  ${EndIf}
  ${NSD_CreateLabel} 0 2u 100% 30u "$(Removing)"
  Pop $0
  ${NSD_CreateLabel} 0 35u 100% 26u "$INSTDIR"
  Pop $0
  ${NSD_CreateCheckbox} 0 69u 100% 20u "$(ClearData)"
  Pop $OptionControl
  ${NSD_CreateLabel} 12u 90u 94% 36u "$(PurgeNote)"
  Pop $0
  nsDialogs::Show
FunctionEnd

Function un.ReadOption
  StrCpy $Mode "keep"
  ${NSD_GetState} $OptionControl $0
  ${If} $0 == ${BST_CHECKED}
    StrCpy $Mode "purge"
  ${EndIf}
FunctionEnd

Section "Uninstall"
  InitPluginsDir
  SetOutPath "$PLUGINSDIR"
  File /oname=deploy.exe "${DEPLOY}"
  nsExec::Exec '"$PLUGINSDIR\deploy.exe" remove "$INSTDIR" $Mode'
  Pop $Status
  !insertmacro checkResult
SectionEnd
