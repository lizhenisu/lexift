# 标注视图与宿主

同一工作会话共享一个 Canvas。宿主持有原生窗口、全局快捷键、摄取权限、冻结底图、选区、导出及窗口位置。每张屏保留一个透明 AnnotationView，工具条放在唯一可交互的宿主上。目标是让画布保持可见，常用工具可一次选中，当前参数和属性编辑区按需展开。窄宽度换行，参数和长选项分页。

## 宿主接口

| 入口 | 坐标或输入 | 结果和生命周期 |
| --- | --- | --- |
| Canvas::new(monitors, host, cx) | Vec<(lexift_capture::Rect, f32)>，物理显示范围和该屏缩放系数 | 每会话一次。Host 取 Screenshot、Desktop、Image 或 Pin。切换文档用 restore(session,cx)，重新导入时清理旧任务 |
| Canvas::replace_source(source,cx) | Option<Frozen>，不可变物理帧 | 不采集像素。只在活动马赛克和放大镜用到源图。宿主核对会话及底图版本后更新 |
| Canvas::set_tool(tool,cx) | Tool 枚举 | 清理旧作用域、未提交草稿和过期目标。Tool::Select 由宿主自行实现点击穿透或选区操作 |
| Canvas::begin(at,scale,cx)、update(at,constrain,cx)、finish(at,constrain,cx) | at 为绝对物理点 (f32,f32)，scale 为落笔处的缩放，constrain 为 Shift 状态 | 按下后保存类型与比例，拖动更新预览，松手提交。丢捕获调用 cancel(cx)，离开时调用 pointer_left(cx) |
| Canvas::key(key,cx)、wheel(steps,cx) | Key::Tool('1') 等只传已判定的 Shift 数字行键，Key::Undo、Redo、ShiftUndo、Escape、Delete、Backspace、Nudge | 由宿主处理修饰键和输入优先级。截图中 Ctrl+Shift+Z 清除标注和两栈，其他宿主重做。Esc 完成已确认折线，cancel(cx) 则直接丢弃 |
| Canvas::text_editing()、edit_text(id,scale,cx) | 目标为 ObjectId | 工具单击和序号说明会自动触发。文字期间不向宿主转发 Ctrl+Enter、Esc 或输入体点击。中文组合期间保留输入法优先权 |
| Canvas::preview()、snapshot() | 返回无外部资源的 Session | preview 含跟随指针的折线草稿，snapshot 仅含已落点线段。导出调用 lexift_annotation::render 或 render_with_cursor，不能截取屏幕预览合成 |
| CanvasEvent | Changed {revision}、ToolChanged(Tool)、TextEditing(bool) | 订阅者只响应自己的会话。切换时忽略迟到回复 |
| AnnotationView::new(canvas,viewport,window,cx) | 每屏一个实体，viewport 是物理矩形 | 放在宿主底图上方。窗口 DPI 或布局变化调用 set_scale(scale,cx)、set_viewport(rect,cx) |
| AnnotationView::set_clip(clip,cx) | None 显示全屏标注，Some(rect) 显示交集 | 仅负责裁剪透明标注层。原始截图遮罩或孔洞仍由宿主底图负责 |
| ViewEvent | Ready、Failed、FrameRequired，均有 revision | 无底图却需要采样时返回 FrameRequired。结果过期就丢弃。后台至多一个在途任务及一个最新修订号。cancel(cx) 暂停并回收图像，refresh(cx) 复用，关闭自动释放 |
| Toolbar::new(canvas,window,cx) | 同一画布，按实际窗口创建 | 初始 set_max_width(available,cx)，读 preferred_size()。输入期间先处理 input_active(cx) 与 cancel(cx)，再路由到画布 |
| ToolbarEvent::Resized 和 MoveBy | Size<Pixels> 和 Point<Pixels> 为 GPUI 逻辑单位 | 宿主将尺寸和增量投影至工作区，限制越界。折叠和调整属性后同步更新 |
| ToolbarEvent::Action(action) | Screenshot 为 Back / LongCapture / Ocr / Record / OutputOptions / Pin / Save / Copy，Desktop 为 OpenImage / ClipboardPin / Save / Close，Image 为 Ocr / Copy / Pin / Save，Pin 为 Ocr / Copy / Save / Close | 宿主必须调用 set_actions(&[Action],cx) 传入本场景已接线动作，按顺序去重并移除不支持项。空列表隐藏全部业务操作。滚动截图、录屏、输出选项超过一项时由 anno-output-more 展开，撤销可用性同步关闭二级行 |

## 界面和验证边界

- 共享 Lucide 图标清单在 [lexift-ui](../ui/src/lib.rs)，语义标签在 [labels.rs](src/labels.rs)。工具条 id 为 annotation-toolbar，主工具 id 为 anno- 加 [tool_meta](src/labels.rs) 中的工具名。二级变体使用 anno-variant-，参数使用 anno-prop- 加小写字段名。数字输入是 anno-value，文字输入是 anno-text-input，文字确认和取消是 anno-text-done 与 anno-text-cancel。
- 工具条控件使用 GPUI Kit 的 Toolbar、Button、Input、Textarea 和 Slider。原位文本与控制点位于对应物理屏。画布以 512 像素为常规分块边长，单视区最多 4000 万像素和 512 块，旧图由 drop_image 回收。放大镜、聚光灯和全局水印等跨对象依赖使用保守的全视区失效。
- [组件测试](src/tests.rs)以 GPUI 测试窗口渲染。以下“已测”只指受控功能或组件测试。真实 Windows 焦点与视觉质量、原生截图输出、真实 IME、DPI、跨屏拖动和 GPU 资源曲线均由宿主套件另验。

| 旧版矩阵 | 可复跑的核心与组件断言 | 仍需宿主实测 |
| --- | --- | --- |
| A-01～A-04 | 折叠、展开、主工具换行、两个主题和语言、六色、切工具放弃捕获、选中对象与参数目标 | 真实拖移、回滚、点击穿透、失焦与外部应用竞争 |
| A-05～A-07 | Shift 工具、撤销重做和清空、数字越界、颜色、选项分页、晚到的旧目标 | 宿主按键优先级、滚轮、真实全局快捷键 |
| A-08、A-15～A-18 | 字形与时间模板单测，Ctrl+Enter 与 Esc、文字边缘定位、编号和说明目标 | 真实输入法候选框、屏幕边缘菜单、字体不可用时的视觉反馈 |
| A-09～A-14 | 几何、折线、箭头、荧光、透镜、聚光和样式修改的真实 RGBA 与历史 | 交互帧间隔、双屏控制点与光标、遮挡时的透镜采样 |
| A-19～A-21 | 马赛克、模糊、两种贴纸和擦除覆盖；本机合成帧缺失时拒绝处理 | 实时背景、失败重试、滚动和跨屏资源 |
| A-22～A-23 | 透明分块、最新修订、取消、源引用回收及宿主动作范围。独立图像校验见[核心脚本](../../scripts/capture-core/README.md) | Windows 真机呈现、实测 GPU 波动和端到端保存、历史及关闭行为 |

~~~powershell
cargo fmt --check -p lexift-annotation -p lexift-annotation-ui
cargo clippy --locked -j 4 -p lexift-annotation -p lexift-annotation-ui --all-targets -- -D warnings
cargo test --locked -j 4 -p lexift-annotation -p lexift-annotation-ui
cargo test --release --locked -j 4 -p lexift-annotation -p lexift-annotation-ui
~~~
