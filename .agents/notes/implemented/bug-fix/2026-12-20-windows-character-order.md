# Agent Note: Windows 繁忙时保持按键和文字的处理顺序

Status: implemented

## Problem

快速连续输入英文、Enter 和中文，可能得到首行空白和第二行两段连在一起。编辑框最终长度正确，换行位置却是 0。初期没有回读换行或检查跨行像素，只看字数及颜色无法检出。发生率随字体扫描、绘制和显示器变化，普通逐项等待可将问题掩盖。

## Decision

在 [GPUI Windows 补丁](../../../../third_party/gpui-pre-windows/PATCH.md)内修复超出前台任务预算后的输入提取。根据 [TranslateMessage](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-translatemessage) 和 [PeekMessageW](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-peekmessagew) 的队列规则，检查当前线程的普通、系统与死键字符消息。在有字符待处理时交回外层事件循环，保留原有唤醒、绘制、加速键与焦点路径。在工作区顶层锁定既有版本，只由 GPUI Kit 引用后端。发行审计比对补丁目录、原包身份和许可。

## Alternatives considered

在标注编辑器中拦截 Enter 的构建仍能复现，并且无法保护退格与全选。人为推迟命令可能延长交互，还会把命令错误应用到新的焦点。嵌套处理任意已投递消息会重入前台工作，增加窗口在请求中途失效的风险。

## Consequences

补丁覆盖本进程使用这一后端的窗口。需保持普通输入和无中间等待两组[测试](../../../../scripts/screenshot/README.md)，同时检查换行位置和输出像素。[标注记录](../../../work/m11-results.md)区分合成 Unicode 与真正的输入法组合。升级后端时重新比对消息循环，验证快捷键、死键、输入法、长按、鼠标与退出。上游提供等价保障且完整复测后撤下覆盖。
