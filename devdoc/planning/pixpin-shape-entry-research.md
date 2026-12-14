# PixPin 异形截图入口实机对照

参考环境为 Windows，安装登记为 PixPin 3.6.6.0。原生输入脚本和画面存放于忽略目录 `target/screenshot-interaction-rework/`。官方说明见 [截图模式](https://pixpin.cn/docs/screenshot/modes)。

125% 屏原生补验确认，已确认的自由手绘、折线和多窗口轮廓均可从有效像素内拖动。沿同一物理轨迹移动 35×24 后，以工具条实际复制。自由手绘和折线的成品尺寸为 180×130，来源窗口相对原点为 (135,104)。多窗口拖框成品为 181×131，测得相对原点 (135,105)，未移动时为 (100,80)。折线持笔移动时右键清空轮廓并留在冻结画面，Escape 退出并显示模式提示。证据见 `pixpin-confirmed-drag-mouse-*.log` 及 `pixpin-confirmed-drag-*-reference.log`。

选区外的鼠标操作分模式。自由手绘保持原选区到左键松开，随后撤下轮廓和操作条并保留冻结画面，即使松手位置已经回到原选区内也会撤下；这一次手势不会建立替代轮廓。撤下后等两秒、再次点击空白处，再用 Ctrl+C 或 Enter，仍能复制上一轮廓的外接矩形。带孔洞的原选区也会复制成完整矩形，先前的透明孔洞没有进入该结果。重新画出有效轮廓后复制使用新位置。Ctrl+S 会打开保存预览，Ctrl+T 会创建贴图。多边形在同样鼠标操作中一直保留原选区，实际剪贴板仍取原位置。见 `pixpin-rectangle-keys-mask-outside-phase-*`、`pixpin-freehand-cleared-copy-*.log`、`pixpin-freehand-cleared-enter.log`、`pixpin-freehand-outside-hole.log` 和 `pixpin-freehand-hidden-*.log`。

多窗口模式下先拖出的矩形选区，随后从选区外按下会启动调整。按下位于一边的外延时只调该边；在角的外侧按下时调相邻两边。未操作的边保持原位置，松手确认新矩形。五个方位均通过实际剪贴板验证，包括右下扩至 371×251、左上扩至 207×134。拖过固定角也会得到围绕该角翻向的新矩形。早期复制按钮探针按原工具条位置点击，没有取得剪贴板，因此把调整误判为清除；保留原日志作为探针失败记录。见 `pixpin-window-outside-{tl,tr,l,r,br,cross}.log`。

通过单击窗口候选得到的 600×400 范围在内部拖动后尺寸不变，从右侧外部拖动则扩到 721×400。带孔洞或分离块的选区从外侧拖动时，按住期间保留原选区，松手后使用当前外接矩形。孔洞被补回，分离块之间的空隙也补回。加出分离块后首次外侧拖动复制完整 316×131 矩形，再拖一次才扩大到 354×183。减掉左侧以后从新外接矩形原点复制 113×131。见 `pixpin-window-click-candidate-outside.log`、`pixpin-window-outside-real-candidate.log`、`pixpin-window-outside-hole.log` 和 `pixpin-window-combine-outside-*.log`。

自由手绘和多边形的拖动、双击复制及右键清除按外接矩形命中。在三角轮廓的全透明角处按下也可移动整个轮廓，双击输出仍保留原三角遮罩。自由手绘和多窗口从减出的透明孔洞内拖动时，孔洞和外框一起位移。参考采样见 `pixpin-rectangle-keys-shape-empty-corner-*`、`pixpin-shape-*-corner-*.log` 和 `pixpin-rectangle-keys-confirmed-hole-drag-*`。后两类参考画面里出现了本轮此前创建的贴图，因此涉及该区域的原始像素只用作画面证据，未作为裸桌面的像素基线。

100% 屏验证了已有箭头的自由手绘、多边形和多窗口选区。绘图工具仍选中时，在空白位置拖动会画第二个箭头。再点一次箭头按钮会关闭该工具，此后同一手势移动整个选区。原箭头仍留在原来的桌面坐标，只显示和输出新轮廓以内的部分。拖动中工具条收起，尺寸跟随轮廓，松手后工具条回到选区下方。鼠标模式在框内双击会复制。手绘拖动中按 Escape 退出，右键则清空选区和标注并保留冻结桌面，松开左键后没有复活轮廓。手绘确认后在框外单击会撤下轮廓，原箭头仍可见于遮暗的冻结桌面。手绘拖动中 Ctrl+C 会在左键松开前退出冻结画布并复制，须与确认后的输出分别核对。见 `pixpin-annotated-arrow-movement-*`、`pixpin-annotated-arrow-verified-*.log`。

相同轨迹下，按住左键时 Ctrl+C 与松手后 Ctrl+C 的实际 200×140 剪贴板 RGB 逐像素一致，均使用已移动的范围。框内双击与未移动时 Ctrl+C 一致。框外单击后的键盘复制仍是 200×140，并保留箭头，和原来轮廓在边缘产生不同像素。见 `pixpin-annotated-output-frame-differences.log`。

| 验收动作 | 实机观察 |
| --- | --- |
| 按 Ctrl+1 启动截图，尚未框出矩形时按住 Ctrl、按 Tab | 当前截图画布的底部中央显示四张模式卡，顺序为矩形、自由、折线、多窗口。第一个 Tab 将高亮从矩形移动到自由 |
| 首次框选时查看左下角提示 | `Ctrl+Tab` 一行显示下一个模式。矩形提示切换至自由，自由提示折线，折线提示多窗口，多窗口提示矩形。四种状态的原生截图分别留存 |
| 保持 Ctrl，再按 Tab 两次 | 高亮依次移动到折线、多窗口。保持 Ctrl 期间仍显示选择器，松开 Ctrl 后选择器消失 |
| 从矩形按 Ctrl+Shift+Tab，按住 Ctrl 点击折线卡片 | 反向第一项高亮多窗口。单击折线卡片只移动高亮，选择器仍显示；松开 Ctrl 后才进入折线 |
| 已经拖完矩形，再按 Ctrl+Tab | 实测选区、尺寸和输出工具条仍留在原位，未显示模式选择器 |
| 折线仅落下两个点，再按 Ctrl+Tab | 选择器仍可打开，松开 Ctrl 后进入下一模式，未出现放弃草稿的确认 |
| 自由截图 | 按住左键沿边界画，松开即确认。手册允许确认后沿同样的手势加减 |
| 折线截图 | 单击依次落点，右键闭合得到异形区域。确认后，加减入口和尺寸在一起，标注及输出工具条在下方 |
| 复制折线选区 | Ctrl+C 后截图画布关闭，出现询问下次是否保留当前截图模式的对话框。实测只观察对话框，未修改用户偏好 |

折线也可在最后一点双击闭合。多窗口先单击一个窗口，再使用尺寸旁的增减入口继续操作。双击闭合和多窗口增减顺序见手册。

PixPin 3.6.6.0 原生补验显示，多窗口的首次选区也可以拖框。按住 Ctrl 连按三次 Tab，模式选择器高亮「多窗口截图」，松开 Ctrl 后，从后窗内横跨前窗、两窗间桌面和独立窗口拖动。左键未释放时显示 491×97 尺寸、轮廓和框内实际画面，确认工具条在松手后出现。实际剪贴板为 491×97，窗口之间的桌面像素也包含在矩形内。见 `pixpin-window-fidelity-drag-forward/`，其中包含模式选择器、持笔阶段、确认阶段和实际剪贴板。

在 125% 屏补验首框之后的窗口点选。尺寸栏减号进入减选后，单击前窗仅移除它与首框相交的 287 列。另一次用加号选中独立窗口，剪贴板扩展为 705×264，窗口外仍是透明区。减选悬停时，画布用暗色预览待移除的像素，取色放大镜仍显示原色。P 在候选窗口相对坐标和桌面坐标间切换，Shift 切换色值格式，C 复制色值并退出。证据见 `pixpin-window-candidate-verified-{remove,add}/`、`pixpin-window-candidate-coverage.log` 及 `pixpin-window-picker-remove/`。

确认选区后的右键检查使用独立的选区内／外点击。自由手绘、闭合多边形和从拖框开始的多窗口模式，在选区内右键均撤下原尺寸和工具条。多窗口随即显示指针下的候选。三种模式在选区外右键均保留原选区。普通矩形在选区内右键后可在原截图画布拖出完全不相交的新选区，实际剪贴板的 121×82 与第二个区域逐像素一致。选区外右键仍复制原 181×131。使用箭头工具且箭头仍被选中时，右键撤下箭头控制点，保留箭头、工具和截图选区。证据见 `pixpin-confirmed-right-*.log`、`pixpin-rectangle-right-reselect.log` 及 `pixpin-rectangle-keys-primary-right-annotated/`。

在 125% 屏补查已有箭头时的右键。框内第一次右键收起对象控制点，第二次保留截图与箭头。框外右键保留对象控制点。左键仍按住时右键会按当时指针位置完成箭头，撤回按钮变为可用。此后将指针移到更远处再松开左键，复制结果与普通松手完成的箭头逐像素一致。四份 181×131 剪贴板的变更范围及 541 个受影响像素一致。见 `pixpin-rectangle-annotation-right-*.log` 及 `pixpin-rectangle-keys-annotation-right-*/`。

100% 屏的持笔右键箭头成品同样得到 181×131 和 541 个受影响像素。125% 屏还观察到画笔及圆角框在左键仍按住时右键完成，移动再松手不再延长轨迹或边框。两类工具分别有 529 和 1320 个受影响像素。见 `pixpin-rectangle-annotation-right-{secondary-held,pencil-held,shape-held}.log`。

另在箭头还未松手时直接按 Ctrl+C，PixPin 立即写入 181×131 成品。独立解码结果与未标注冻结底图逐像素一致，箭头草稿未进入成品。这与先右键确认再复制的结果不同。证据见 `pixpin-rectangle-annotation-right-held-copy-probe.log` 和 `pixpin-rectangle-keys-annotation-right-held-copy-probe/held-copy.png`。

125% 屏从箭头组菜单选中多段线并落点，再把指针移离最后一个落点后按 Ctrl+C。三个落点与两个落点的实际成品分别有 1037、552 个标注像素，跟随指针的末段未进入成品。只有一个落点时，181×131 成品逐像素匹配冻结底图。见 `pixpin-polyline-pending-{verified,two-nodes,one-node}.log` 及对应画布与剪贴板截图。

用同样的三个落点分别按 Ctrl+S 和 Ctrl+T。两次均离开冻结画布，打开保存预览或生成贴图。保存预览和屏幕上的贴图各提取 181×131 内容，逐 RGB 匹配 Ctrl+C 的参考图。关闭保存预览后，PixPin 回到原应用。证据见 `pixpin-polyline-pending-{save,pin}.log`、同名截图目录及 `pixpin-polyline-output-screen-compare.log`。

从同一已确认矩形点加号或减号，工具条立即撤下，指针下的候选窗口先显示对应增减预览和候选尺寸。开始拖框后，预览改用当前矩形。加选测试从原工具条覆盖的位置落笔，采样 RGB 从 `(21,41,117)` 变回冻结值 `(40,78,221)`，实际剪贴板扩为 491×173。减选后仍为 491×97，孔洞实测为零 RGBA。另在两窗重叠处对前景窗口悬停发送四档正反滚轮，预览边界和像素采样保持一致。见 `pixpin-window-fidelity-{add,remove}-rectangle-adjust/` 和 `pixpin-window-fidelity-wheel-forward/`。

折线确认后单击尺寸栏减号，进入减选草稿，原选区仍可见。早期实测落点后右键回到原选区。补验将右键移到不同位置，分别于 0、1、2、3、4 个点后触发，确认前 3 种丢弃草稿，3 或 4 个有效顶点时闭合并应用。三点加选也能用右键提交。以真实剪贴板确认，三个点减选有 4,902 个 Alpha 改变，四个点减选有 10,188 个。见 `pixpin-polygon-adjust-right-compare.log`。

PixPin 3.6.6.0 自由手绘也保留已确认的蓝色外轮廓。绘制减选时，草稿描边为红色，并暂时加深草稿围住的画面。松开左键后，外圈与已确认孔洞都描边。点下减号、尚未开始手绘时，右键恢复原轮廓。在左键仍按住时按 Escape 或右键，本机探查观察到整个选区清空，冻结画布仍在。这个时机与落点式折线取消不同。截图见 `pixpin-freehand-outline-3566/`、`pixpin-freehand-outline-arm-cancel-3566/` 与 `pixpin-freehand-outline-cancel-3566/`。

加选探查中，笔画经过原选区外的部分在松手前已临时变亮，草稿显示绿色。松手后，外伸部分并入确认轮廓并将尺寸从 155×152 扩为 177×152。证据见 `pixpin-freehand-outline-add-3566/`。

首次手绘经过三个顶点、左键尚未松开时，轨迹围住的同一像素从 `(24,40,58)` 恢复为源窗口的 `(46,76,109)`。松手后该点仍保留。另一次在同一阶段按 Escape，全屏冻结画布退出，补发的左键松开未恢复截图。证据见 `pixpin-freehand-initial-3566/` 与 `pixpin-freehand-initial-escape-3566/`。

在首次手绘中按右键，草稿消失，仍可在同一冻结画布重画。随后松开左键，已取消的轮廓没有恢复。四点斜边手绘从实际剪贴板读出的 PNG 为 152×149，含 467 个部分覆盖像素和 199 种不同的 Alpha。两项证据见 `pixpin-freehand-initial-right-3566/` 和 `pixpin-freehand-output-alpha-3566/`。该样本可确认抗锯齿及边缘透明度，手绘轨迹的平滑曲线尚无足够证据。

追加一组水平、垂直笔段和直角转折的手绘，实际 PNG 为 155×152，含 332 个部分覆盖像素。顶边中央 Alpha 为 255，右边中央附近可见 252。见 `pixpin-freehand-rect-alpha-3566/`。同一选择通过键盘或鼠标触发输出时，应以真实剪贴板 Alpha 作为边缘验收依据。

将同一组直角顶点按四段输入，各段只移动一次时，PixPin 复制出 162×111，边缘有 503 个部分覆盖像素。各段增加到 20 次等距移动后，得到 162×140，部分覆盖像素为 141。斜边样本对应 155×108／167×147。四组的 Alpha 在 100%／125% 两屏逐字节相同。输入密度会改变轮廓，即使新增的采样落在相同水平或垂直线段上。证据见 `pixpin-freehand-sampling-*` 和 `pixpin-freehand-sampling-compare.log`。目前仅确认这一行为，尚未确定曲线及收尾算法。

同一组输入在 Lexift Windows Release 的两屏均得到 162×140 的直角轮廓，稀疏和密集采样的部分覆盖像素均为零。斜边样本均为 170×150，稠密斜边的部分覆盖计数在两屏分别为 518／546，尚未区分采样交付与遮罩计算的影响。见 `native-freehand-sampling-foldback-release/` 和同名日志。二进制中存在以相邻采样的中点为端点的二次曲线路径构建函数，但静态调用证据目前无法确认它用于截图手绘，也不能解释所测稀疏轮廓。相关定位保留于 `pixpin-path-api-crossrefs.log`。

随后在自建测试进程中记录了 `QPainterPath` 的实际调用，确认手绘使用该二次曲线路径。前两个点直接使用。之后每个新点与前一过滤点按 65%／35% 加权，二次曲线以过滤点为控制点、以相邻过滤点的中点为端点。绘制中保留指针所在的原始末点，松手更新最后一步并用二次曲线封闭。直角、斜边及未返回起点的释放各有调用记录。两圈同方向的选区在实际 PNG 中仍保留不透明内区，印证非零环绕填充。证据见 `pixpin-freehand-sampling-{square-sparse-trace,angled-trace,early-end-trace,double-winding-trace}/` 和 `pixpin-freehand-curve-closed-model.log`。

将四组已记录的二次曲线分别送入独立 Qt 5.15.2 夹具，并用整数有符号面积模型复算。两种输出均与 PixPin 实际剪贴板的 Alpha 逐字节一致，覆盖稀疏直角、斜边、提前松手和两圈同向环绕。分段边界采用向下取整时与参考吻合，改为就近取整会出现差异。重复绕行的边缘要累计有符号面积后量化，单纯加密布尔子像素采样仍有差异。见[自由手绘边缘验证](../releases/screenshot-interaction-rework.md#自由手绘边缘覆盖率)。[Qt 曲线离散](https://codebrowser.dev/qt5/qtbase/src/gui/painting/qoutlinemapper_p.h.html) · [Qt 灰度栅格](https://codebrowser.dev/qt5/qtbase/src/gui/painting/qgrayraster.c.html)

在真实尺寸栏补测了轮廓交叉、内含及分离的手绘加减。五张参考成品都能用矢量并集或差集后再栅格化来复现。完全内含加选没有扩大选择，原外缘仍会因重新栅格化而变化。分离加选保留原曲线。独立线段原型也逐像素复现了交叉加减，随后 Lexift 接入同类轮廓运算。两组原生补验还发现，确认交叉加选或减选后按 Ctrl+Z，实际剪贴板 Alpha 仍与各自直接复制的参考逐字节一致。见[交叉边缘实测](../releases/screenshot-interaction-rework.md#自由手绘加减的交叉边缘)及 `pixpin-freehand-cross-confirmed-{add,remove}-undo.log`。

通过自建 Win32 窗口隔离了密集移动合并。窗口持有捕获时每次处理移动阻塞 80ms，29 次逐点 `SetCursorPos` 仅收到 5 次 `WM_MOUSEMOVE`。在处理这些消息时查询移动历史，可恢复全部 29 个坐标。另一路普通 `SendInput` 的移动历史中有两点偏移 1px，需按实际物理坐标复核。两轮都遇到一次按消息时间查询失败，后续查询仍补齐该段历史。测量时应用仅处理收到的移动事件。证据见 `native-mouse-history-{cursor,send}.log` 和 `mouse-history-{cursor,send}.txt`。[Microsoft 鼠标移动历史接口](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getmousemovepointsex)

后续原生夹具在带时间查询失败时用同一坐标补查，并排除消息时间之后以及按下之前的记录。19 次单向移动仅收到 4 条移动消息，38 次带重复坐标的折返仅收到 6 条。两种路径均按原顺序恢复，跨 125%／100% 接缝的折返结果相同。此证据覆盖有界历史和重复坐标，应用接入仍须校验捕获所属窗口、终止边界以及历史溢出时的回退。见 `native-mouse-history-fallback-{direct,return-first,return-second,return-third}.log` 与 `native-mouse-history-seam-geometry.log`。

首批应用接线将时间等于按下的采样视为可能属于旧输入。高速斜边尺寸已经恢复为 167×147，但跨屏一次的起笔部分仍有 33 个 Alpha 像素不同。原生补验故意延后处理测试窗口的按下消息，以约 3ms 发点。单向和折返样本的首批历史含 2–4 个与按下共享时钟刻度的真实移动点，按下位置可用作同刻度数据的边界。见 `native-mouse-history-press-*-tick*.log` 和 `mouse-history-press-tick-*.txt`。

补偿边界已接入应用。两屏普通、高速、重复绕行、提前释放及跨屏高速斜边均通过实际剪贴板对照。见[手绘密集移动的验证](../releases/screenshot-interaction-rework.md#手绘密集移动的采样补偿)。

已有箭头标注时，点减号后工具条、尺寸控件及标注暂时撤下，原轮廓仍在。拖动时出现红色轨迹和临时暗区，采样 RGB 由 `(51,85,119)` 变为 `(27,45,63)`。此时按 Escape，工具条、原选区及已绘制箭头恢复，箭头控制点收起。对比了箭头经过的内外像素，两处均在落笔前撤下标注，并在取消后恢复。见 `pixpin-freehand-with-annotation-3566-minus/`。此处的取消发生在标注中，适用于该宿主。

100% 屏另行松手确认减选，再复制实际 PNG。成品为 200×140，孔洞的 `(120,48)` 为零 RGBA，同一孔洞内 `(112,73)` 仍为箭头颜色 `(216,74,47,255)`。见 `pixpin-freehand-with-annotation-3566-confirm-96/`。草稿期间的标注隐藏只属于交互反馈，已确认输出仍保留标注。

同屏操作已有箭头后的加选。原选区之外的草稿内像素由 `(111,116,119)` 恢复至 `(209,219,225)`，描边为绿色 `(23,201,100)`。松手后实际 PNG 由 200×140 扩至 250×140。见 `pixpin-freehand-with-annotation-3566-add-96/`。

已有箭头后的减选中，持笔右键取消也恢复原轮廓、工具条和箭头。同一点先显示箭头色 `(216,74,47)`，预览中变为暗色 `(27,45,63)`，取消后恢复原色。见 `pixpin-freehand-with-annotation-3566-right-96/`。

确认折线后，PixPin 可直接点击底部工具条的箭头按钮并绘制。绘制后仍可点尺寸旁的减号，双击最后一点确认孔洞，原箭头保留。独立解码剪贴板的原始 PNG 后，孔洞内未绘制像素为零 RGBA `(0,0,0,0)`，同一孔洞内的箭头像素仍为 `(216,74,47,255)`。标准位图读取器可能把透明区显示为白色。证据见 `pixpin-shape-annotation-native-pixels.log` 与 `shape-annotation-*`。Lexift 已接入直接选工具及原位修改轮廓，保留标注文档及其撤销和重做记录。各模式的实机覆盖见[交互验证记录](../releases/screenshot-interaction-rework.md)。

## 普通选区键盘对照

在合成窗口内建立矩形后，分别按八次方向键，读取选区两条蓝色边缘的物理位置。实测右方向键两边各右移 8px。Ctrl+右只把右边向外移动 8px，Ctrl+左只把左边向外移动 8px。Ctrl+Shift+左／右的边缘变化与 Ctrl+左／右相同。本机 Shift+左／右与普通移动结果相同，和手册所述的 Shift 收缩有差异。尚未确认这项差异是否由版本或本机设置造成。

补验改用带扩展标志的 Windows 方向键事件，并从实际剪贴板定位整个物理矩形。四个方向均确认 Ctrl 向外扩张对应边、Shift 向内收缩对应边，每次 1px。Ctrl+Shift 的四个方向及 Alt+右无变化。开启比例锁定后需单击画布让方向键离开按钮焦点，此时 Ctrl 和 Shift 仍只改变对应边，锁定按钮维持选中。先前基于画布边线的推断以本轮逐像素证据修正。见 `pixpin-rectangle-keys-96-owned/`、`pixpin-rectangle-keys-96-aspect-canvas/` 及 `pixpin-rectangle-keys-96-lock-state/`。[PixPin 内置快捷键](https://pixpin.cn/docs/settings/built-in-shortcuts#选区与截图模式)

比例锁定后，直接将右边向外拖 30px，得到 291×202。先用 Ctrl+右扩张 8px，再拖同一边 30px，得到 299×207。高度仍使用最初锁定的比例。按住方向键或松开后按 Escape 均退出截图，剪贴板未改变。见 `pixpin-rectangle-keys-96-lock-follow-drag-retry/` 和 `pixpin-rectangle-keys-96-held-escape/`。

普通矩形确认后按空格，PixPin 隐藏工具条，原矩形边框仍可见。再次按空格恢复工具条，测试区域与初始确认画面一致。证据见 `ordinary-space-before.png`、`ordinary-space-hide.png` 和 `ordinary-space-show.png`。此操作单独列入 Lexift 普通截图后续对照。

从主屏首次启动 PixPin 截图后，连续三次 Ctrl+A 的物理选区分别为 2560×1440、4480×1440、2560×1440。退出后将鼠标移到副屏，再次截图，三次结果为 4480×1440、1920×1080、4480×1440。按键在鼠标所在屏幕和所有屏幕外接范围之间交替，本机实测还会跨次延续交替状态。手册只描述当前截图内的前两次操作。证据见 `fullscreen-probes.png`。

在合成窗口的高亮候选上直接双击，PixPin 复制了 1312×950 的候选。手动框选后双击选区，同样直接复制并退出，得到 401×251 的成品。对应的鼠标位移是 400×250 物理像素，本机版本的矩形包含终点像素。证据见 `double-copy-candidate.png` 与 `double-copy-confirmed.png`。

另用同一个非周期像素窗口验证首次手动框选。PixPin 在相同两点正反拖动，实际剪贴板均为 261×181，逐像素核对包含两个端点。只在一条轴上拖动，以及候选上 1px 的小斜拖，都得到完整的 600×400 候选窗口。Lexift 当前 Release 在 100%／125% 以同样的 260×180 物理指针位移确认首框，实际剪贴板为 260×180。证据见 `pixpin-rectangle-keys-96-initial-endpoints/` 与 `native-rectangle-endpoint-dual/`。键盘微调矩阵使用相同起始尺寸，独立于这项首框差异。

补测 100%／125% 屏上的候选边界。1×1、1×2、2×1 和 2×2 物理像素位移均接受原 600×400 候选。3×1、1×3、3×3 和 4×1 则生成含端点的矩形，剪贴板依次为 4×2、2×4、4×4 和 5×2。见 `pixpin-rectangle-keys-fine-threshold/` 与 `pixpin-rectangle-keys-fine-threshold-secondary/`。

在已经确认的折线和手绘选区内双击也会复制。原始脚本实际观察到剪贴板更新和有效图片，证据见 `shape-double-copied-polygon.png` 与 `shape-double-copied-freehand.png`。

在 100%／125% 屏对 PixPin 3.6.6.0 的首次折线及减选草稿补测闭合手势。末点的两次点击在横纵各相差 4 个物理像素时闭合，单轴相差 5 个物理像素时继续绘制。等过双击时间后单击首点，跟随指针的预览线仍然更新。使用两个位于轮廓外的指针位置对照画布，避免把草稿填充色当作已闭合结果。窗口截图和原始数据见 `target/screenshot-isolated-app/polygon-click-hover-pixpin-*` 及 `polygon-adjust-click-pixpin-*`。本机系统双击矩形指标为 4×4，未改动该设置。

对确认后的矩形补测了 Windows 双击时间。用临时运行时设置分别切换到 300ms 和 900ms，200ms 点击间隔在两种设置下均复制 401×251 的图像，650ms 只在 900ms 设置下复制。原系统值在夹具退出时还原。证据见 `pixpin-double-click-system-probe.json`。同轮的折线闭合探查未取得可用于判断的成品，不能据此推断闭合阈值。

后续用实时画面区分折线草稿和已闭合选区。PixPin 3.6.6.0 首次绘制折线及从尺寸旁减号绘制孔洞时，200ms 点击对在两种设置下均闭合。650ms 点击对在 300ms 设置下保留顶点草稿，在 900ms 设置下闭合并显示选区尺寸或已确认孔洞。证据见 `pixpin-3.6.6.0/closure-{initial,subtract}-{300,900}-{200,650}.png`。

### 折线转角与透明覆盖率

Windows PixPin 3.6.6.0 在「托盘 → 配置 → 截图 → 折线截图」提供 0–10 的「折线圆角」滑杆，本机初始值为 5。通过实际设置控件依次选择 5、0、10、恢复 5，每次用相同的物理顶点闭合轮廓并双击复制。独立解码注册 PNG 格式，得到以下结果。旧的两轮配置文件探针没有改变应用读取的值，结论以下表的设置页操作为准。[PixPin 截图模式](https://pixpin.cn/docs/screenshot/modes#折线截图)

| 设置 | 成品尺寸 | `0 < Alpha < 255` 的像素数 | 左上角第一个完全不透明像素的列 |
| --- | --- | --- | --- |
| 0 | 155×152 | 342 | 0 |
| 5 | 154×151 | 350 | 5 |
| 10 | 152×151 | 358 | 10 |

半径为 0 时斜边仍有覆盖率。半径为 5 时左上第一行的 Alpha 从 `0, 9, 127, 202, 238, 255` 开始。恢复 5 后整张图片的 Alpha 与第一次逐字节一致。此前从减选轮廓复制的 PNG 也显示孔洞转角有中间值。可用这些样本验证内容边缘，现有整数矩形片段只能表达 0 或 255，需支持部分像素覆盖并贯穿预览、增减和输出。圆角曲线及其取样仍需验证，不能凭半径名称推断。样本及设置截图见 `target/screenshot-interaction-rework/pixpin-polygon-radius-ui-3566/`，测试退出后配置文件已恢复。

另用含凹角和锐角的七点轮廓通过设置页实测三档。0／5／10 成品为 155×168、154×167、153×166，恢复 5 后 Alpha 再次逐字节一致。以相同八段曲线和高密度覆盖计算作离线对照时，将切点距离从固定半径改为按夹角计算，5／10 档平均 Alpha 误差从 0.414／1.567 降到 0.027／0.041。这是两组样本上更接近的模型，仍需独立验证短边约束及原生栅格差异。证据见 `pixpin-polygon-radius-concave-3566/` 和 `pixpin-polygon-corner-concave-models.log`。

手绘的边界取整也能解释已知折线尺寸差。保持相切点与二次曲线算法后，将实际曲线外接矩形的四边取最近整数，两组 0／5／10 圆角的六个尺寸全部与 PixPin 剪贴板一致。四点样本 5 档的连续右下边界为 `(153.7114,151.3098)`，取整后为 154×151。10 档为 `(152.4228,150.6196)`，取整后为 152×151。这是离线证据，尚未接入折线输出。见 `pixpin-polygon-curve-bounds-model.log`。

独立的六点短边夹具也通过参考程序实际调用和 PNG 验证。默认 5 档的六个二次曲线控制点及终点与现有按夹角计算的模型一致。曲线物理边界为 `(94.4104,82)` 至 `(255.2376,217.0374)`，四边取整得到 161×135，与实际输出一致。见 `pixpin-polygon-short-edge-trace-100/` 与 `pixpin-polygon-short-edge-model.log`。

Lexift 接入曲线物理边界取整后，双屏实测覆盖上述七组尺寸和复制／保存／贴图。首轮仍有边缘 Alpha 差异，接入定点栅格化后，七组参考样本的 Alpha 均一致。另用两个顶点加偏移双击构成的细窄三角，区分同一圆角两侧各自夹紧和使用同一切线距离。按较短边限制共同切线距离能匹配 PixPin 的 194×22 PNG，其中首列完全透明。见[折线圆角验证](../releases/screenshot-interaction-rework.md#折线圆角的物理边界)与[顶点不足时的多边形双击](../releases/screenshot-interaction-rework.md#顶点不足时的多边形双击)。

折线轮廓确认后，空格同时隐藏下方操作条、尺寸及附近操作。轮廓和已选像素保持可见。再次按空格恢复，截图与隐藏前相同。证据见 `shape-space-before.png`、`shape-space-hidden.png` 和 `shape-space-restored.png`。

保持鼠标停在合成窗口内的原生按钮上，首次框选默认高亮按钮。按一次 Tab 改为高亮整个窗口，再按一次恢复高亮按钮。切回窗口检测后按 Escape 退出，重新截图时默认仍高亮按钮。蓝色边界由按钮附近的 `(470,363)–(697,436)` 变为窗口附近的 `(304,186)–(953,647)`。证据见 `pixpin-3.6.6.0/element-tab-{before,once,twice,reopen}.png`。

矩形调整实测使用四条蓝色外缘读数。起始外缘均为 `(491,326)–(819,554)`。Shift 拖动内部 65px 向右、35px 向下，只向右移动 65px。Shift 拖右下角后外缘为正方形 `(491,326)–(886,721)`。Alt 拖右下角后两对边对称变化，外缘为 `(424,289)–(886,591)`。先正常拖右下角 4px，再按住 Space 继续拖动，保留按下 Space 时的宽高后整体移动，外缘为 `(554,359)–(886,591)`。见 `pixpin-crop-modifiers-measured.log` 和 `crop-*-{before,after}.png`。

在选区内偏离中心的 `(625,390)` 滚动一档，向上后外缘为 `(490,325)–(820,555)`，向下后外缘为 `(492,327)–(818,553)`。每档让四边各伸缩 1 个物理像素，中心保持不动。见 `pixpin-crop-wheel.log` 与 `crop-wheel-*-{before,after}.png`。

用 `GetCursorPos` 验证了 WASD。初选和确认后四键均分别让真实指针上、左、下、右移动 1 个物理像素。初选起点 `(650,480)` 经 W、A、S、D 后依次到 `(650,479)`、`(649,479)`、`(649,480)`、`(650,480)`。初选的放大镜始终可见，本机 3.6.6.0 的 Alt 在松键时切换辅助线，下一次松键撤去辅助线。确认后的画面也在第一次松键时出现辅助线。两种阶段各按 F1 两次，左下角提示采样没有像素变化。此结果与手册对 Alt 和 F1 的描述有差异，尚未核对应用设置与其他版本。见 `pixpin-locating-active-fixture.log`、`manual-help-*.png` 及 `manual-alt-*.png`。

首次框选和确认后的控制点拖动中保持左键按下，PixPin 的 D、S 同样分别移动真实指针 1 个物理像素。见 `pixpin-locating-held.log`。

PixPin 3.6.6.0 的放大镜盖在截图工具条上方。原生夹具中，指针 `(650, 460)` 所在像素显示 `rgb(51, 85, 119)`，按 Shift 切换成 `#335577`。选区从 `(570, 370)` 开始，按 P 显示相对位置 `(80, 90)`。按 C 复制当前格式并退出截图，按 Alt+C 复制当前坐标并退出。Alt+C 实测文本为 `(  80 ,   90)`。新截图在同一进程中保留此前选择的坐标和颜色格式。证据见 `picker-editor-*`、`picker-key-*`、`pixpin-picker-keys-verified.log` 和 `pixpin-picker-coord-copy.log`。Lexift 已接入这些按键与剪贴板流程，采用避让布局，让工具条和放大镜同时可见。

矩形确认后右侧出现四个操作。125% 屏点第一项「圆角截图」，按钮右侧打开半径滑杆，初始值为 0。调至 32 后轮廓即时更新，实际 DIBV5 成品仍为 301×261。`(0,0)` 与 `(5,5)` 的 Alpha 为 0，`(20,20)` 与中心像素保留原颜色及不透明 Alpha。测试时 PixPin 的 PNG 使用 Qt 注册格式名，同时可从 DIBV5 读取透明度。第三项打开阴影／边框面板，包含强度和每次截图应用复选框，选中边框时画面预览即时更新。见 `selection-controls-*`、`selection-rounded-panel-*`、`selection-control-style-open.png` 和 `pixpin-selection-actions-output-position.log`。第二项的尺寸编辑细节、阴影最终像素及折线的圆角行为仍需分别比对。

### 阴影／边框是否随输出

在 PixPin 3.6.6.0 的 125% 屏，用同一合成夹具重复框选 301×261 的矩形。第三个选区侧按钮打开面板，常规工具条撤下。面板保留原尺寸读数，切换阴影或边框时立即更新外围像素。边框默认白色，强度 50 时保持图片内原坐标，四边各增加 50 个物理像素。勾选项在本轮保持关闭。

- 在面板打开时按 Ctrl+C，独立读取 CF_DIBV5。白边为 401×361，外边采样不透明纯白。阴影强度 49 时为 399×359，外角采样透明，边中 Alpha 随离选区的距离降低，内容中心与原位置一致。
- 同一次框选中再次点击侧按钮关闭面板，常规工具条恢复。随后按 Ctrl+C 时，边框和阴影两次均得到原始 301×261 的成品。由此可区分当前面板启用态与上次选择的参数。

面板打开时，Ctrl+T 和 Ctrl+S 均离开原全屏编辑画布，观察到完整白边成品；Ctrl+T 还出现新的贴图窗口。此轮只验证窗口交接和可见内容，未读回贴图二次复制或保存文件。证据见 `target/screenshot-interaction-rework/pixpin-selection-style-{border,shadow}-{owned,panel-open}.log`、`pixpin-selection-style-action-*-scoped.log` 和 `pixpin-3.6.6.0/selection-style-*-clipboard.png`。持久勾选后的重开、颜色选择、实际保存文件、贴图读回及 100% 屏仍需单独对照。透明像素比较以 Alpha 与合成结果为准，PixPin 的 DIBV5 在部分 Alpha 为 0 的像素中仍留 RGB。

100% 屏补验将面板显隐和输出开关分别测试。点击样式按钮开启效果并显示面板，移开指针后面板撤下，再悬停可打开面板。勾选「每次截图都设置」后移开鼠标并复制，得到 401×361；下一张截图悬停在样式按钮上，面板仍显示已勾选。再次点击按钮关闭效果，本次和下一次复制均为 301×261。另一次只通过强制退出重启参考程序，没有验证正常退出的设置持久化。证据见 `pixpin-decoration-hover-96/`、`pixpin-decoration-close-untouched-96/` 及同名日志。

100% 屏悬停和点击补验明确了选区侧第二个按钮是「保持纵横比」，点击只切换锁定状态。精确输入从选区上方的尺寸读数单击进入。该入口打开「自定义截图」，可编辑宽、高、左上角 X、Y，还有各自的启用开关、锁定比例、交换宽高、预设、取消和开始。把宽高改为 220×140，左上角改为 (610, 430)，同时将源窗口由蓝色换为棕色。点击开始后，实际剪贴板尺寸为 220×140，中心及首尾色块均来自冻结时的正确位置。保留首次脚本在输出后等待前台离开 PixPin 超时的记录。证据见 `pixpin-size-entry-96/`、`pixpin-size-readout-96/`、`pixpin-size-readout-confirm-96/` 和 `pixpin-size-readout-position-96/`。

选区内的自定义面板实测可单独关闭尺寸或位置。只开启位置时保持原 301×261，只开启尺寸时改变为 220×140 并保留原点，两项关闭时原矩形继续编辑。交换宽高也可在锁定期间执行。选择内置 1080×1440 预设后，尺寸与比例锁定开启，位置关闭，X／Y 显示 0。菜单包含上次截图区域、新建、管理及常用尺寸。证据见 `pixpin-custom-*-only/`、`pixpin-custom-controls-proportional/` 和 `pixpin-custom-builtin/`。官方说明亦覆盖从全局打开的独立自定义截图入口。[自定义截图与延时截图](https://pixpin.cn/docs/screenshot/custom)

实测打开预设管理时，原尺寸面板仍可见。关闭管理后返回原面板。证据见 `pixpin-custom-manager/`。

独立入口补查了 Windows 上的 Alt+1。合成窗口拥有前台时按下，PixPin 3.6.6.0 直接打开自定义截图面板，确认前未显示全屏选区。面板包含尺寸、位置、预设和截图延迟。原生下拉实测包含无延迟、0.5、1、3、5、10、30 和 60 秒，测试配置当时选中 5 秒。按 Escape 关闭后，前台回到原窗口。见 `pixpin-standalone-custom-delay-list/` 及同名日志。独立面板对参数、预设和延迟的完整交接还需对照。[自定义截图与延时截图](https://pixpin.cn/docs/screenshot/custom#打开自定义截图)

独立面板以固定尺寸 500×500、固定位置关闭、延迟 5 秒开始后，面板先退役，选区在点击之后约 5.38 秒出现。期间把合成源从蓝色改为棕色，Ctrl+C 得到 500×500，全部 250000 个像素均为更新后的颜色。首次选区与参考程序已有贴图重叠，保留该轮混合像素证据。复测使用避开已有贴图的目标位置。见 `pixpin-standalone-capture-native/` 和 `pixpin-standalone-capture-clean-native/`。

125% 屏长按信息栏的刷新按钮，合成源依次变为三种颜色，选区在松手前逐一显示。松手后再次改变源颜色，选区保留松手时的像素，实际剪贴板为 301×261，全部像素匹配最后一次变化。证据见 `pixpin-refresh-hold-native/` 和同名日志。Lexift 已接入侧按钮按住刷新、松手锁定，F5 保持单次，双屏覆盖见[交互验证记录](../releases/screenshot-interaction-rework.md)。[基础截图](https://pixpin.cn/docs/screenshot/basics#刷新截图)

在矩形和自由手绘确认的选区内单击鼠标中键，均观察到尺寸与选区吻合的新贴图窗口。在尚未确认的元素高亮上按中键时，未观察到新窗口，剪贴板序列也没有变化。确认矩形后的中键测试中剪贴板序列发生变化，自由手绘轮次没有变化。本轮未隔离参考程序的鼠标动作和贴图复制设置。保留手绘贴图脚本退出时等待原有窗口销毁超时的记录。证据见 `pixpin-middle-gesture/`、`pixpin-middle-unconfirmed/` 及同名日志。[截图设置中的鼠标动作](https://pixpin.cn/docs/settings/screenshot)

## 尚需对照的普通截图动作

| 操作 | 对照依据 |
| --- | --- |
| 双击间隔、候选交接及异形确认后的输出 | 已对照系统双击时间、候选交接、异形进入标注与透明孔洞输出。具体实机覆盖见[交互验证记录](../releases/screenshot-interaction-rework.md) |
| Tab 切换元素识别与窗口识别 | PixPin 与 Lexift 都已实测在按钮与窗口范围间切换，重开回到元素识别 |
| 调整时的 Shift、Alt、Space 与选区滚轮 | PixPin 已量出四种拖动修饰手势及滚轮行为。Lexift 已实现并核对 100%／125% 双屏的选区及剪贴板像素 |
| 首次框选中折返 | PixPin 向右下起拖后，同象限折返到 `(90,60)` 可得到 91×61。跨过起点一轴时，`(-10,10)` 可得到 11×10，`(10,-10)` 可得到 10×11。两轴均跨回 `(-10,-10)` 得到 11×11。Lexift 已接入分段轨迹的折返规则，两屏的实际剪贴板匹配参考。证据见 `pixpin-rectangle-keys-return-path-125/`、`pixpin-rectangle-keys-collapse-localize-125/` 和 `native-rectangle-foldback-release/` |
| F1 提示、WASD 定位、Alt 放大镜与辅助线 | WASD 已接入，并核对 Lexift 双屏空闲和拖动中的真实指针坐标。PixPin 3.6.6.0 复测仍在松开 Alt 时切换辅助线，Lexift 已接入相同按键时序。PixPin 的 F1 开关于 [3.7.0.1 测试版](https://pixpin.cn/docs/beta-changelog/v3.7.0.1)加入，本机 3.6.6.0 与该版本不同 |
| L 进入长截图、G 进入录屏准备 | 在 PixPin 3.6.6.0 的已确认矩形上用原生按键复现，L 出现长截图范围、控制和预览窗口，G 出现录制准备控制条，均无需先点击工具条。见 `pixpin-long-record-keys/` 与同名日志 |

已闭合的折线选区也显示长截图和录屏按钮。原生输入 L 后，完整矩形范围和矩形首帧预览替代了折线轮廓。G 后出现矩形录屏范围及控制条。两种操作的范围均覆盖原折线的外接矩形。见 `pixpin-mask-long-record-keys/`。

同版本补验 Ctrl+W。首次待框选、矩形确认、折线确认、折线未闭合、矩形和手绘左键仍按住时均退出冻结画布，剪贴板序列不变。尺寸输入面板拥有焦点时，面板和冻结画布均保持原样。长截图使用 Escape、Ctrl+W 或控制条关闭按钮都会结束截图。证据见 `pixpin-screenshot-ctrl-w/`、`pixpin-ctrl-w-drafts/`、`pixpin-long-close-keys/` 及同名日志。[内置快捷键](https://pixpin.cn/docs/settings/built-in-shortcuts)

PixPin 3.6.6.0 的长截图控制条提供文字识别，持有焦点时按 Shift+C 会复制整份拼接内容并结束采集。原生 Chrome 探针识别到了进入长截图时尚未出现在选区内的第三行。无文字时同样结束采集，剪贴板序列不变。Chrome 持有前台时，Shift+C 原样交给 Chrome，长截图继续。证据见 `pixpin-long-ocr-native/`、`pixpin-long-ocr-empty-native/`、`pixpin-long-ocr-source-native/`。[PixPin 长截图手册](https://pixpin.cn/docs/screenshot/long-screenshot#完成后的操作)

裁剪按钮打开同一个面板，左侧是两种手动裁剪操作，右侧是带皇冠标记的「自动裁剪」勾选项。当前参考环境点击勾选项会出现 PixPin Pro 说明，拼接和选区仍保留，因此仅确认入口和会员提示，实际反向滚动边界未复现。证据见 `pixpin-long-auto-trim-entry-native/` 与 `pixpin-long-auto-trim-access-native/`。[PixPin 长截图手册](https://pixpin.cn/docs/screenshot/long-screenshot#滚动方向改变时自动裁剪)
| 折线圆角、尺寸区的位置和单位、截图边框与阴影 | 折线圆角已取得三档参考 PNG，Lexift 采用同范围设置及子像素覆盖率。边框和阴影已从真实剪贴板验证面板开关、物理外扩和 Alpha |

普通矩形折返补验采用已知物理坐标的分段轨迹。单步从 `(160,120)` 回到 `(90,60)` 输出 91×60，先经过 `(140,110)` 则输出 91×61。单步跨回一轴时，另一轴的端点是否纳入取决于上次矩形中点。先经过单列 `(0,10)` 再跨到 `(-10,10)` 后得到 11×11。缩到单像素前，只有一次有效拖动就返回起始像素的轨迹保留初始矩形，继续经过一个不同采样点后返回则保留 1×1。除分段夹具外，另用固定随机种子生成 20 条轨迹，按中点规则计算的外接矩形全部匹配实际剪贴板。见 `pixpin-rectangle-keys-return-{segments-100,midpoint-100,validation-125}/` 和 `pixpin-rectangle-foldback-random-100.log`。

参考 [PixPin 基础截图手册](https://pixpin.cn/docs/screenshot/basics)。

官方手册补充了独立入口的尺寸规则。只指定尺寸时，开始后用该尺寸定位选区。选区大于屏幕时按比例缩到屏内。同时指定坐标和尺寸时，开始后直接进入对应选区。只使用延迟时沿用普通框选。独立预设可保存尺寸、位置和延迟，并提供复制及恢复默认操作。上述边界和预设管理来自手册，本机只实测了固定尺寸与五秒延迟的交接。[自定义截图与延时截图](https://pixpin.cn/docs/screenshot/custom)

进一步在独立入口分别验证了只启用位置和同时启用位置、尺寸。只指定 (680, 420) 后仍进入待框选，之后在其他位置拖框得到 181×126 选区，没有直接创建固定选区。再以 (680, 420)、220×140、无延迟开始，未拖框便直接复制，实际大小为 220×140。分别见 `pixpin-standalone-position-only-native/` 和 `pixpin-standalone-fixed-both-explicit/`。原生探查结束后，恢复了进入前实测的尺寸、位置和延迟设置。

在 125% 屏分别从普通矩形和等待下一落点的多段线打开「保存图像」，按 Escape 关闭后，原截图画布退出，原应用成为前台，剪贴板序列保持不变。证据见 `pixpin-save-dismiss-reference-window-verified.log` 和 `pixpin-polyline-pending-save-cancel-verified.log`。普通矩形采用同一个受控源窗口核对前台 HWND。

从矩形切换到多边形、自由手绘或多窗口后打开保存预览时，PixPin 同时显示「保持截图模式」，提示先获得前台。第一次 Escape 只关闭模式提示，保存预览仍可见。之后从预览关闭才回到原应用，剪贴板序列保持不变。三种模式均在 125% 屏用合成窗口原生复现。见 `pixpin-{polygon,freehand,multi}-save-dismiss-mode-offer.log`。

在 100% 屏为自由手绘加上箭头后，再次点击该工具回到鼠标模式。左键拖动时按 Ctrl+C，松手前即取得移动范围的剪贴板像素，和同一路径松手后复制的 RGB 一致。另用框外点击和框外拖动确认收起行为。箭头仍留在暗下的冻结画面，直接复制得 200×140 的外接矩形。重画不同轮廓后，206×133 的成品仍包含原位置的箭头。收起后 Ctrl+Z 去掉箭头并仍可复制矩形，右键保留箭头但不再复制原矩形，Escape 退出截图。证据见 `pixpin-annotated-arrow-movement-toggle-outside-*/` 和 `pixpin-annotated-output-frame-differences.log`。

在 PixPin 3.6.6.0 的 100% 屏，以多窗口模式确认 (650,400) 至 (850,540) 的矩形并加箭头。回到鼠标模式后，点按右侧 (976,480) 成品为 327×141，点按上方画布 (740,315) 成品为 201×226，点按右下外侧并跨回固定角后成品为 32×14。右下按住时按 Ctrl+C，在松手前得到 327×221。按住时尺寸已改变，工具条收起，箭头保持原屏幕位置。最初上方探针落在尺寸标签，改在其外的可见画布后取得输出。证据见 `pixpin-annotated-window-outer-*.log` 与对应画面。

同一版本在 100% 屏验证标注中的多窗口加减。点按尺寸旁的按钮后，原工具条和尺寸栏收起，指针下的窗口显示虚线及加减后的冻结底图。拖出矩形后，矩形内显示原坐标标注，矩形外显示冻结底图。减选区域在松手前已经压暗，加选区域恢复原色。物理指针位移 56×47 时读数为 57×48。持笔右键后原选区、箭头及工具条恢复，松手未重新应用草稿。见 `pixpin-annotated-arrow-movement-window-annotation-{subtract,add}-held-window/`。

在 100% 屏进一步按下输出快捷键。拖框中 Ctrl+C 和 Enter 均在松手前写入 57×48 的草稿矩形，包含同一矩形中已有的箭头。Ctrl+S 在松手前打开「保存图像」，Ctrl+T 创建对应位置的贴图。加选与减选的直接复制都取草稿矩形。在窗口候选上悬停时 Ctrl+C 取得 642×454 的窗口。进入标注前的多窗口画布也取得同尺寸草稿矩形。证据见 `pixpin-window-adjust-key-*.log`、`pixpin-window-adjust-probe-*.log` 和 `pixpin-window-adjust-preeditor-copy-clean.log`。

PixPin 3.6.6.0 的「设置 → 截图设置」有「贴图并复制到剪贴板」，官方说明默认关闭。100% 屏在多窗口加减的同一个 57×48 拖框上按 Ctrl+T，开启时创建贴图且复制对应图片，关闭时仍创建贴图且剪贴板序列保持原样。测试后已还原原配置。见 `pixpin-window-adjust-probe-pin.log` 和 `pixpin-window-adjust-pin-copy-off.log`。[PixPin 截图设置](https://pixpin.cn/docs/settings/screenshot)

### 窗口区域快捷键对照

PixPin 3.6.6.0 在 100%／125% 屏均可在首次框选阶段按 Alt+W，把指针下的受控窗口变成实时贴图。确认一个窗口内的矩形后，Alt+W 则以当前矩形建立实时贴图。四轮均观察到冻结截图界面退出，贴图中心与合成源保持同色系并持续更新，框选后的两张贴图物理尺寸均为 269×157。对照脚本和窗口、像素结果见 `target/screenshot-isolated-app/window-pin-shortcut-reference-pixels.log`。对照基线中的 Lexift 只有确认矩形后的「更多」菜单入口。[内置快捷键](https://pixpin.cn/docs/settings/built-in-shortcuts)

多窗口模式未选中内容时也可直接贴出指针下的窗口。确认多窗口矩形后，两屏都可贴出当前矩形。100% 屏补测确认的自由手绘和多边形，贴图覆盖外接范围，斜边之外的角落仍显示合成源的实时颜色。两种模式未确认轮廓时，参考程序会退出截图，本轮没有观察到新的实时贴图。证据见 `window-pin-shortcut-unconfirmed-shapes-audit.log`、`window-pin-shortcut-confirmed-multi-reference.log` 和 `window-pin-shortcut-confirmed-shape-reference.log`。

在 100% 屏验证已绘制箭头的矩形。原画面可见箭头，Alt+W 后直接出现持续更新的 269×157 源窗口贴图。该轮未出现确认框。记录见 `window-pin-shortcut-annotated-reference-corrected/96/annotated-before.png` 和对应日志。

双屏补验未确认轮廓。自由手绘分别在空画布和鼠标左键仍按住的笔画中测试，多边形分别在空画布和已落三点的草稿中测试。八次 Alt+W 均结束截图，剪贴板序列保持原样，未创建实时贴图。证据见 `target/screenshot-isolated-app/window-pin-shortcut-draft-reference.log`。

### 标注清空快捷键对照

受控源固定颜色后，在 PixPin 3.6.6.0 两屏各绘制两支箭头。Ctrl+Z 撤去第二支，Ctrl+Y 恢复，再用 Ctrl+Z 留下一支并保留可重做的第二支。Ctrl+Shift+Z 清掉剩余箭头，随后 Ctrl+Z 和 Ctrl+Y 都未恢复标注。相同顺序在旧 Lexift 两屏均把第二支箭头重做。逐区域像素计数、合成源截图和日志见 `target/screenshot-isolated-app/screenshot-history-clear-reference/`、`screenshot-history-clear-lexift-baseline/` 及同名日志。
