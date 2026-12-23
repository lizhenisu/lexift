# Windows 长截图端到端验证

在工作树根目录使用 PowerShell 7.4+。这组测试独占前台。开启测试之前，确认两块屏幕的 DPI 分别为 96、120，应用热键空闲。测试会创建覆盖两块屏幕的独立合成窗口和一次性配置。工具条、遮罩和预览的真实 HWND 保持捕获排除。调试版只接受成功核验的 PID、窗口和完整遮盖，不能读系统桌面 DC。

```powershell
cargo build --offline --locked --release -j 2 -p lexift-desktop-capture --features native-tests --example desktop_probe --target-dir target/platform-check
cargo build --locked --release -j 2 -p lexift-next --bin lexift-next --features native-tests,recording-images
pwsh -NoProfile -File scripts/scrolling/run.ps1 -Check
$hostCopy="target/m10/scroll-$([Guid]::NewGuid().ToString('N')).exe"
Copy-Item -LiteralPath target/release/lexift-next.exe -Destination $hostCopy
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language en -Axes Vertical,Horizontal -Dpi 96,120
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language zh -Cases Across,Reject,Control,Lost,Uncertain,Clip,FirstQuick,SaveCancel,EditorQuick,Remember
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Cases Loop -Cycles 100 -Axes Vertical -Settle
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Cases AxisLimit,BufferLimit -Axes Vertical -Dpi 96
```

OCR 使用 `-Cases Ocr -Archives` 和 M9 在 `target/m9` 内已核对的资源目录。脚本重验包清单和每个文件的 SHA256。两端的短语从不同时出现在一个视口。接收端只保留文字摘要，必须同时匹配两行及顺序。常规的 `-Check` 只加载脚本和测试独立 PNG 解码器，不操作窗口。

## 断言

- Bidirectional 从正文中间向两端扩展，再用 J／K 去除两边多采内容，裁剪后继续拼接。Session 检查暂停、清空确认、保留尺寸、重新开始、回滚裁剪与保存偏好。Remember 退出应用再启动同一隔离配置，以实际重采验证不再提醒与回滚裁剪。Move 和 Across 检查只移动范围、不同 DPI 下仍保留物理尺寸。Keys 关闭控制条快捷键，用鼠标完成。
- Auto 要求夹具实际收到相应轴和逻辑跨度的输入，监测连续投递时间和移出停发再移回继续。Input 检查底层点击、拖动、滚轮和快捷键归属。Control 将工具条拖至取景范围内，检查位置和清洁输出。
- Reject 在首帧前关闭合成源，要求恢复原始冻结画面和选区。Lost 在拼接后关闭源，要求只输出已确认像素。Uncertain 检查大跳跃后拒绝错误裁剪和恢复原端点。Clip 扩展至超过预览边界。
- Save、Quick、FirstQuick、Editor 和 Pin 分别经过保存预览、切换目录、首次选目录取消再重试、独立编辑器和普通贴图。脚本以文件接收受控复制结果，不接触真实剪贴板。SaveCancel 验证预览成功接管后长图窗口已销毁，退出预览不会意外写文件。EditorQuick 验证独立编辑器首次选择目录、取消、重试和完整快存结果。Loop 保留每次关闭的进程资源采样，`-Settle` 等待 5 秒和 62 秒分别观察页面和渲染器退役。
- 独立解码器验证 PNG 块 CRC、过滤和全部 RGBA。前 24 行或列与末 16 行或列是独立的固定区。中间严格按编号码检查连续性，每个像素还要通过横向或纵向的纹理校验。

证据位于 `target/m10/scrolling/<UTC>`，`profiles.jsonl` 中的合成身份对应 `target/m3/profiles/<id>`。通过 `recording-images` 构建的测试程序会在成功核验窗口后将工具条和缩略图内部的 GPUI 渲染结果放在本轮合成配置内。常规生产构建没有这个入口。完整应用的性能和资源仍要独立验收。

`AxisLimit` 和 `BufferLimit` 仅在新的受控 desktop_probe 中启用长偏移编号。前者将短边限制到 200 像素，增长至 32768 像素。后者保留原始取景框，按 512 MiB 预算推导最后可接收的一行或一列。两者都要再越界一个像素，要求终止新增、保留完整成品并允许导出。WIC 解码并逐像素比对两端固定区、正文编号和纹理通道。3200 万像素是独立上界，取景框和工作缓冲可能先触发容量保护。

## 复制后的自动保存

```powershell
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language en -Dpi 96 -Axes Vertical -Cases SaveOnCopy,SaveOnEditor,SaveOnPin,SaveOnEditorPin
```

在隔离配置内开启复制后保存。分别由长图控制条、当前长图编辑器、控制条贴图时复制和编辑器贴图时复制触发。每轮用独立解码器同时核对受控复制结果与单张自动保存 PNG。前两场在专用测试模式下令文件写入等待 3.5 秒，核实原窗口在文件出现之前已销毁，最终仍能成功写入。普通贴图创建后再次复制应只写受控复制结果，原有自动保存文件仍只有一份。

### 已有标注与首帧交接

```powershell
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language en -Dpi 96 -Axes Vertical -Cases InkAccept,InkAbort,InkReject
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language zh -Dpi 120 -Axes Horizontal -Cases InkAccept,InkAbort,InkReject
```

三条路径首先在编号图画矩形，取消首个清除提示并核对原有撤销记录，再确认进入等待。`InkAccept` 启动后滚动 91 px，独立解码并核对整张长图不含旧矩形。`InkAbort` 在真实取景拖动中按 Esc，`InkReject` 在首帧前关闭受控源。两者都必须回到原框选 HWND，下一次撤销移除矩形，重做可用，原图复制的 171000 个像素仍完全一致。失效源无法重新取得焦点，另检查它已退役。

### 受控失效与重试

`-Cases InkExclude,SaveFault` 仅用于已包含故障注入的 `native-tests` 宿主。`InkExclude` 在两屏范围窗口、预览和控制条都已创建后令最后一个排除请求失败。待原截图的错误提示出现后检查长图窗口数归零，撤销和选区仍在，再解除故障重试完整输出。`SaveFault` 保留已确认内容并模拟保存预览启动失败。核对同一控制条回到前台并暂停。继续更改底层合成文档，解除故障后重试保存，再独立验证原长图全部像素。

### 底层输入及独立编辑器识别

```powershell
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language en -Dpi 96 -Axes Vertical -Cases InputRaw,InputEscape
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language zh -Dpi 120 -Axes Horizontal -Cases Input
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language zh -Dpi 120 -Axes Horizontal -Cases InputImeRecover
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language en -Dpi 96 -Axes Vertical -Cases Ocr,OcrEditor -Archives $archives
```

`Input` 与 `InputRaw` 均向前台合成源发送一次 L。合成源只能在指定的自有 HWND 上计数 L 和标记是否收到输入法组合事件。`InputRaw` 临时分离该窗口的输入法上下文并在结束时恢复，要求恰好一个 L 且无组合事件。`InputEscape` 使用 Esc 和 Ctrl+W。三种情况均要求原始长图继续运行并通过整图验证。

`InputImeRecover` 需要输入法实发组合事件并触发保护暂停。只向原合成窗口发送 Esc，随后在工具条恢复采集，检查先前已拼接的范围与新内容。没有组合事件的环境无法覆盖这项。该分支不能用来替代普通 `Input` 的判定。任何测试都不读取输入法候选项，不放宽捕获前的受控窗口校验。

`OcrEditor` 使用与 `Ocr` 相同的两行文字、五帧合成文档，改由独立编辑器触发。先对未加标注的确认图做独立 PNG 解码，再添加笔迹，校验 OCR 底图逐通道一致，结果摘要包含两行且顺序正确，原编辑器仍有可撤销的笔迹。更多受控证明字段见[图片原生矩阵](../picture-ui/README.md)。

`InputSource` 用当前输入法向自有合成窗口发送一次 L。没有组合事件时要求一次且仅一次直接按键，继续采集并完整解码。出现组合事件时要求原窗口保持前台，控制条显示保护暂停、已确认图可复制。向原合成窗口发送 Esc 后立即继续并滚动，验证新增的 55 像素和整张图。保留初始严格 `Input`，它仍要求无中断。`InputImeRecover` 要求实际观察到组合事件。`InputImeSettle` 在继续后额外等 340 ms 才滚动，作为恢复时机的独立对照。

`InputCovered` 仅使用脚本自建的 100 × 64 无激活色块，模拟来自第三个进程的遮挡。它不在主程序的排除列表。测试需确认该色块处于顶层，未改变来源前台，遮挡期间重新启动采集仍保护暂停，清除后可继续并解码完整输出。声音、按键内容、输入法候选词及外部窗口内容均不读取。组合事件只说明源窗口正处于输入法流程，不能据此放过任何覆盖窗口。

所有 `Input*` 用例只在新建的合成配置中放置空的 `scroll-loss-probe`。测试版在已开始采集的会话发生保护暂停时，通过同一帧的结果标记故障类别。成功场景在 `checks.jsonl`、失败场景在 `result.json` 记录 `sample_loss`。正式程序不包含这项诊断。原有输入用例的等待、遮挡和验收不变。独立的 `InputHosted` 另要求从未记下故障，且有连续拼接和完整输出的正面证据。

| 类别 | 可据此判定的事实 |
| --- | --- |
| `selection` / `elsewhere` | 首个被确认可见的未获准覆盖窗口，与当前合成屏交叠的部分分别触及或未触及取景区。两种情况都拒绝该帧。后者不能证明取景区没有其它遮挡，也不能证明窗口属于输入法 |
| `unverified` / `read` / `stitch` | 分别表示其它访问拒绝、其它读帧错误、已经读帧但拼接失效 |
| `not-reported` / `multiple` / `invalid` | 分别表示未取得标记、同场出现多个类别、标记或配置身份异常。不能据此断言故障原因 |

### 自绘组字对照 InputHosted

这个对照仅使用 [desktop_probe 的专用窗口](../../crates/desktop-capture/examples/desktop_probe/surface/hosted.rs)。单独传 `-Cases InputHosted`，禁止与自然输入及遮挡用例合并。保留当前输入法、用户偏好和全部遮挡检查。不切换键盘布局，不调用输入法候选查询，不读取用户输入。即使输入法自行打开了选区之外的窗口，也不得把它加入排除列表。

先用 `pwsh -NoProfile -File scripts/desktop-capture/run.ps1` 构建专用合成源。用 `pwsh -NoProfile -File scripts/scrolling/run.ps1 -Check` 检查回执。实机前确保两块模拟文档对应 96 和 120 DPI，由测试独占前台，当前输入法支持组字。将 `$binary` 指定为已验证的 `native-tests` 主程序相对路径。每组独立运行以保留首次失败。

```powershell
foreach ($language in 'zh','en') {
    foreach ($dpi in 96,120) {
        foreach ($axis in 'Vertical','Horizontal') {
            pwsh -NoProfile -File scripts/scrolling/run.ps1 -Binary $binary -Language $language -Dpi $dpi -Axes $axis -Cases InputHosted
        }
    }
}
```

1. 仅在受控客户端收到两次按放、拖动、正负 40 的轴向滚轮和对应的实际增长后，源程序当前线程核对自己的前台、焦点、指针落点、空闲修饰键与管道命令。通过 [SendInput](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput) 一次发送固定的 L 按放。核对 [KEYBDINPUT 的附加标记](https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-keybdinput) 及 [GetMessageExtraInfo](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getmessageextrainfo)。若 IME 将按下事件改为 `VK_PROCESSKEY`，必须在消息翻译前用 [ImmGetVirtualKey](https://learn.microsoft.com/en-us/windows/win32/api/imm/nf-imm-immgetvirtualkey) 验证原键。标记丢失、重复、外来输入和失焦均拒绝。
2. [WM_IME_SETCONTEXT](https://learn.microsoft.com/en-us/windows/win32/intl/wm-ime-setcontext) 只在本次目标 HWND 上清除默认组合及候选窗口的显示位，继续转发其余设置。程序自行处理 [WM_IME_COMPOSITION](https://learn.microsoft.com/en-us/windows/win32/intl/wm-ime-composition) 与 [候选显示通知](https://learn.microsoft.com/en-us/windows/win32/intl/imn-opencandidate)。使用 [ImmGetCompositionStringW](https://learn.microsoft.com/en-us/windows/win32/api/imm/nf-imm-immgetcompositionstringw) 的空缓冲区只查所需字节数。必须实际收到组字开始与更新，且待编辑文本恰为一个 UTF-16 单元。文档之外的 L 和下划线来自固定测试图形。
3. 保持组字时新增 55 像素。只对仍聚焦、已核对的原输入上下文请求 [ImmNotifyIME 的 CPS_CANCEL](https://learn.microsoft.com/en-us/windows/win32/api/imm/nf-imm-immnotifyime)。收到 [WM_IME_ENDCOMPOSITION](https://learn.microsoft.com/en-us/windows/win32/intl/wm-ime-endcomposition) 后验证内容清空、标记重画，再新增 55 像素。全程不得暂停或调用继续，所有阶段均核对前台和遮挡保护。原独立解码器验证纵向 450 × 530 或横向 600 × 380 的全部像素。
4. 保留 `hosted.jsonl` 的固定布尔回执、一次按键计数、故障码和夹具摘要，连同 `frames.jsonl`、`checks.jsonl`、`result.json` 复核。输入法未进入组合态或未提供可验证消息时不能计为通过。此对照的结果只适用于自绘客户端，严格自然 `Input` 仍独立验收。

核对时保留原有自然输入法 `Input` 和 `InputSource` 两条流程。用 `InputCovered` 在选区内的已知遮挡对照 `selection`，用 `InputEscape` 与 `InputRaw` 对照无拒绝记录。出现不一致时单列为诊断未证实，不以旁证覆盖原始结果。

### 自动滚动遇到前台或文档变化

```powershell
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language en -Dpi 96 -Axes Vertical -Cases AutoFocus,AutoPause,AutoPrior,AutoMismatch,AutoTimeout
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language zh -Dpi 120 -Axes Horizontal -Cases AutoFocus,AutoPause,AutoPrior,AutoMismatch,AutoTimeout
```

只在两个已核验的编号文档窗口之间转移焦点。两块屏幕共用滚轮计数，因此即使操作错误地传给另一块屏幕也会触发计数失败。每项最后均解码整张长图，核对固定边带与连续编号。

- `AutoFocus` 在已接收至少四步后移出范围，再单击另一屏。即使把指针移回，控制条也必须停止自动滚动，不能夺回前台。
- `AutoPause` 暂停时将底层文档移动 32 px，确认暂停期间未扩大内容。继续时先拼入这 32 px，须再次按 A 才能发下一步。
- `AutoPrior` 回到已采集的起点，`AutoMismatch` 跳到没有重叠的编号。两者都要求停止滚动，按 A 仍不能误发滚轮。回到已确认的尾端后可以重新开始。
- `AutoTimeout` 在首次检查目标之前把前台交给另一屏。要求先看到等待，约 5 秒后报告目标不可用，全程没有发送滚轮。随后仍能手动增加 54 px。若时序不满足首次检查前已切换前台，保留该轮失败与观测结果。

### 自动滚动与裁剪、清空、输出交接

```powershell
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language en -Axes Vertical -Dpi 96 -Cases AutoStop,AutoCut,AutoTail,AutoFinish,AutoClear
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language zh -Axes Horizontal -Dpi 120 -Cases AutoStop,AutoCut,AutoTail,AutoFinish,AutoClear
```

`AutoStop` 先移到取景框外，再按 A 停止，要求同时恢复手动提示和按钮，移回后仍不投递。其余每组从当前位置连续滚动至少四步。每次直接向已核验的控制条发送独立按键，最终用真实接收端计数决定应有的文档位置。

- `AutoCut` 收到滚轮后立即按 J，等待最后一次运动完成，裁掉前端，确认锁轴不变并手动追加 63 px。
- `AutoTail` 在范围外回退两步，再按 K 去掉末端。仍能继续追加 83 px。
- `AutoFinish` 在最后一笔滚动刚发生时按 Ctrl+C，核对控件退役、停止投递和全部确认像素。
- `AutoClear` 首次清空询问中按 Ctrl+C，禁止输出。Esc 取消，自动滚动不得自行续发。显式重新启动后再次清空并确认，要求保留尺寸、释放旧图、回到等待状态。最后从新位置开始，输出不得带有旧编号。

### 固定区变化与重复纹理

先使用本版 `desktop_probe`。文档模式 5 和 6 只改变两端固定行或列的内容。7 和 8 在正文使用每 8 px 重复的编号。保持旧的四类文档、长偏移、启动和停止行为，未增加外部数据输入。

```powershell
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language en -Axes Vertical -Dpi 96 -Cases FixedChange,Transient,Periodic
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language zh -Axes Horizontal -Dpi 120 -Cases FixedChange,Transient,Periodic
```

`FixedChange` 先增长 79 px，再只破坏固定带并把正文移到本可合法扩展的位置。`Transient` 中间再依次切到纯色、周期图和固定带改变的文档。两者必须保留已确认范围，J 和 K 均不得裁剪，回到原端点后还能继续并完整解码。`Periodic` 从周期图开始，移 3 px 无法唯一定位，移至原始位置的下一个完整周期只允许重新定位。再次移入不确定位置时输出仍必须是首帧。独立 Python 解码器的 `--periodic` 分支仅接受本组的 240 到 240 单帧输出。

### 同尺寸窗口替换保护

```powershell
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language en -Dpi 96 -Axes Vertical -Cases AutoSwap
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language zh -Dpi 120 -Axes Horizontal -Cases AutoSwap
```

在原受控文档已自动增长后移出取景区，再启动第二个独立的专用探针。核验镜像路径及摘要，测试期间持有只读句柄。两个进程必须具有不同 PID 和 HWND，客户区完全重合，前台由第二个探针持有。第二进程不加入可信图像来源，遮挡期间应保护暂停并保留原有内容，不得向第二进程发送任一轴的滚轮。退出第二进程后在原控制条点击继续，再采集已知偏移的新增 57 个像素，独立解码最终结果。不得改用当前任意桌面窗口运行此项。

### 多边形选区切换长截图

```powershell
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language en -Dpi 96 -Axes Vertical -Cases ShapeStart,ShapeAbort,ShapeReject
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language zh -Dpi 120 -Axes Horizontal -Cases ShapeStart,ShapeAbort,ShapeReject
```

三组均在专用编号文档上圈出同一个五边形，外接范围为 450 × 380，右上角沿斜边裁去一个三角形。

- `ShapeStart` 先框定偏移 240 的页面，按 L 进入等待期间把文档更新到 349。首次确认后再移至 425。成品须为最新两帧的完整矩形，沿斜边也必须是正常编号内容。
- `ShapeAbort` 在等待时按 Esc，`ShapeReject` 在确认首帧前结束合成源。两组事先分别从同一标尺位置独立导出一张静态对照。回到原 HWND 后重新输出，必须有完全相同的 RGBA 摘要。另用 GDI+ 解码并逐像素检查透明区、内部编号和抗锯齿边界。原先的长图预览、引导和输出均不得残留。

### 同进程的焦点往返

```powershell
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language en -Dpi 96 -Axes Vertical -Cases AutoSwap,AutoReturn,AutoFocus
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language zh -Dpi 120 -Axes Horizontal -Cases AutoSwap,AutoReturn,AutoFocus
```

`AutoReturn` 先真实滚动至少四步，再按暂停并切到合成源的另一扇窗口。两扇窗口属于同一 PID 和 UI 线程。让探针把自身置顶，在两个屏幕间连续切换三次。仅当最初的源回到前台时，继续按钮所在的物理位置才应重新命中控制条。全程不抢回输入焦点，不续发滚轮。用户点继续后，手动增加 67 px 并独立核验完整成品。输出结束后切换两扇窗口，检查控制条、预览和引导窗都已销毁。`AutoSwap` 复原后也先做严格命中检查，限时 660 ms，只记录来源归属与等待时间，不向被遮挡的控件发送输入。

### 手绘孔洞及普通贴图

```powershell
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language en -Dpi 96 -Axes Vertical -Cases FreeStart,FreeAbort
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language zh -Dpi 120 -Axes Horizontal -Cases FreeReject,FreePin
```

- `FreeStart` 从 450 × 380 手绘外轮廓扣去 126 × 90 的孔。等待时将受控文档更新到 349，采集后继续至 425。长截图必须使用新鲜的矩形范围，保留编号文档中原先被扣去的内容。
- 其余三项先把实际手绘的透明输出保存在受控目录，重新截图并按 R 恢复同一轮廓。这样可逐像素核对原有覆盖，不受重复手绘时的鼠标采样差异影响。`FreeAbort` 中等待时按 Esc，`FreeReject` 中移除原受控来源并开始采集，两者均须返回原会话且保留完整轮廓。
- `FreePin` 直接按 Ctrl+T 贴出恢复的手绘区域。核对普通贴图的被动窗口、菜单复制与原始 RGBA。所有检查只使用合成图，独立核对孔洞内部、轮廓以外、真实正文编号及非透明色。单独的 `-Check` 同时检验横纵两种编号顺序，故意改动孔洞和正文各一处均须被拒绝。

### 失去来源、清空重启及排队取消

```powershell
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language en -Dpi 96 -Axes Vertical -Cases LostTrim,CoveredTrim
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language zh -Dpi 120 -Axes Horizontal -Cases ResetCycles -Cycles 10
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language en -Dpi 96 -Axes Vertical -Cases CancelPending -Cycles 3
```

- `LostTrim` 和 `CoveredTrim` 把正文从 240 采至 420，再退到 312。先检查两端均可裁剪。在来源关闭或另一个受控进程的色块遮挡时发出 J 或 K，检查保护暂停、反向裁剪无效、重复启动无效和全部 180 像素增量。只记录检测到丢失、发送按键和第一次看到暂停的时间，不能据此反推系统实际的事件顺序。前者直接输出全部已确认像素，后者在移除遮挡后手工恢复，重新按 J 和 K 再延伸至 404。
- `ResetCycles` 每轮先取消一次清空，然后交替使用 Enter 和按钮确认。询问期间 Ctrl+C、E 及清空后的 Ctrl+C 都不应输出。新锚点与旧锚点间隔至少 419 个物理像素，核对锁轴、旧尺寸读数、新位置和最终一次的实际图像。
- `CancelPending` 在收到第四步自动滚动时请求复制。等实际出现忙碌且复制按钮禁用，再轮流用 Esc、Ctrl+W 或关闭窗口退出。检查没有图片、临时文件或遗留控制窗口。最后单独启动一轮，核对 1205 到 1282 区间的完整像素及稳定文件身份。观察不到忙碌态时单列未复现，不能当作已取消。

### 复制提交前的关闭与失焦

```powershell
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language en -Dpi 96 -Axes Vertical -Cases PublishCancel -Cycles 3
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language zh -Dpi 120 -Axes Horizontal -Cases PublishFocus
```

仅在带 `native-tests` 且包含提交前等待标记的版本运行。第 48 和 49 轮不支持这一组。测试只在本轮新建的隔离目录写 `lexift-scroll-copy-delay`，等待 PNG 已编码、磁盘上仅有一个临时文件且收到 `lexift-scroll-copy-ready`。还要核对控制条的焦点、忙碌态与复制禁用状态。再次按 Ctrl+C 不得启动第二次提交。

- `PublishCancel` 依次用 Esc、Ctrl+W 与关闭窗口取消。每轮须收到 `lexift-scroll-copy-cancelled`，检查控制条退出、临时文件删除、最终文件不存在。最后在新会话发布并逐像素核对新内容。
- `PublishFocus` 将前台切到同一合成进程的另一扇窗口，要求收到 `lexift-scroll-copy-stale`，核对保留的预览和可重试状态。此后更新底图并返回，重试必须输出失焦前确认的页面。
- 收到 `lexift-scroll-copy-timeout` 或等待未到达即记为失败。所有标记都只允许保存在本次测试目录。发行检查同时拒绝这五个专用标记。

### 新窗口显示前的取消与重试

```powershell
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language zh -Dpi 120 -Axes Horizontal -Cases MountEditCancel,MountPinCancel -Cycles 3
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language en -Dpi 96 -Axes Vertical -Cases MountEditFocus,MountPinFocus
```

这四组也要求含提交前等待标记的测试版。复用同一组回执，新编辑器在 `lexift-scroll-copy-delay` 中写入 `picture`。新贴图会在显示前绑定为 `Origin::Pin`，因此直接贴图和编辑器贴图均使用 `editor` 值。只有首帧已经准备好且 HWND 仍处于隐藏状态时才能开始测试。编辑器通过 E 打开，贴图通过 Ctrl+T 打开并开启成功后自动复制。

- `MountEditCancel`、`MountPinCancel` 每次主动取消都要移除隐藏的新窗口和原有长图控制条，不能生成图片或临时文件。随后再启动长截图，核对新图 1205 至 1282 区间的原始像素。
- `MountEditFocus`、`MountPinFocus` 把前台给另一个受控 HWND，原控制条保留可重试的暂停状态。确认新窗口已移除、没有抢回焦点，再改变原始页面并重试，只接受此前确认的 240 至 317 区间。
- 成功交接后，复核原控制条、两扇引导窗和预览都已退役。再从新窗口发起复制并独立解码。贴图还须单独核对交接时的自动复制成品。

### 长图编辑器贴图交接

```powershell
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language en -Dpi 96 -Axes Vertical -Cases FromEditorCancel,FromEditorClose
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language zh -Dpi 120 -Axes Horizontal -Cases FromEditorFocus
```

先将拼接结果交给独立编辑器。待窗口取得前台后关闭本轮全屏合成源，后续只操作同一编辑器、受控焦点窗口和它新建的贴图。标记 `lexift-scroll-copy-delay` 使用 `editor` 值。以上用例需要支持该值的测试镜像。

- `FromEditorCancel` 在新贴图已经有隐藏 HWND 时按 Esc。编辑器应仍是原有窗口，旧待显示贴图必须销毁。
- `FromEditorFocus` 将前台转给受控窗口，保留原图和撤销状态。新贴图未显示，没有受理自动复制。主动回到原编辑器后再试。
- 两个重试路径都独立检查编辑器的首次自动复制和随后贴图菜单的显式复制，键盘、贴图和终态文件均应只归当前请求。
- `FromEditorClose` 在等待时关闭原编辑器。检查控制条、编辑器和隐藏贴图已销毁，等待后再次核对没有延迟输出。

### 保护暂停的实际画面

```powershell
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language en -Dpi 96 -Axes Vertical -Cases CoveredReview
& ./scripts/scrolling/run.ps1 -Binary $hostCopy -Language zh -Dpi 120 -Axes Horizontal -Cases CoveredReview
```

该组要求含 `recording-images` 且支持保护暂停回读的测试镜像。复现与 `CoveredTrim` 相同的遮挡和连续裁剪请求。移除遮挡后重新激活已登记的原合成源，仍保持暂停。仅当原窗口事件、当前会话和完整视口再次核验通过后，保存本轮控制条自身的 GPUI 读回结果 `scroll-1-protected.png`。核对告警文字、实际窗口尺寸、提示区像素非空、原前台保留和没有新滚轮动作，再继续原本的裁剪与最终输出核查。

不解除窗口排除采集标志。来源已关闭时继续保留 UIA、焦点和导出像素核查，不能用外部读屏的灰色矩形作为控件的视觉证据。
