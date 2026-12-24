# Agent Note: Windows 辅助进程的双向身份校验

Status: implemented

## Problem

选区读取、截图元素识别、实时贴图、录屏和媒体保存对话框都通过短时辅助进程隔离可能阻塞的系统调用。五份代码分别取得父进程编号、检查继承的管道和程序路径。每次启动都要枚举进程快照。录制试验中，这一步所在的校验段占用约 40 ms。各处对父进程的核验还可能随维护逐渐分歧。

## Decision

[lexift-worker](../../../../crates/worker/src/lib.rs) 只在 Windows 生效，正式构建仅依赖 windows-sys。主程序将新子进程分配到专有 Job 后，通过刚创建的进程句柄核对编号和双方规范化的程序路径，成功后再发配置、请求或复制共享句柄。各调用方继续管理原来的超时、请求身份、窗口来源、传输容量和 Job 回收。

子进程在读取协议之前，优先从已加载的系统模块动态取得 [NtQueryInformationProcess](https://learn.microsoft.com/windows/win32/api/winternl/nf-winternl-ntqueryinformationprocess)，仅对自身伪句柄查询基本信息。调用不可用、状态失败或返回大小不合约时，沿用 [Tool Help 快照](https://learn.microsoft.com/windows/win32/api/tlhelp32/ns-tlhelp32-processentry32w)。两条路径均核对本进程编号，拒绝零父编号、自身编号和超出范围的值。已返回的身份不一致直接拒绝。标准输入和输出各自的服务端、客户端创建者必须同时匹配父编号。最后仅用查询权限核对父进程句柄、编号和程序路径。错误统一拒绝，诊断不包含路径或编号。

[选区](../../../../crates/platform/src/selection/windows/worker.rs)和[媒体对话框](../../../../crates/media/src/dialog/native.rs)继续核对前台或所有者身份。[元素](../../../../crates/desktop-capture/src/elements/process.rs)、[贴图](../../../../crates/live-pin/src/native/transport.rs)和[录屏](../../../../crates/recorder/src/windows/bridge.rs)保留来源约束。录屏的堆诊断仍限于开发依赖。隔离录制对照将共享模块纳入源码摘要、清单与锁文件检查。

## Alternatives considered

**分别维护五个查询函数。** 选区与媒体对话框需要返回已核实的父编号，其他模块只关心能否启动。返回编号即可覆盖两种需求，复制检查会增加漏检风险。

**继续每次建立系统进程快照。** 兼容性好，但启动延迟随系统负载变化，且实际只需要本进程的两个编号。保留为后备。

**把实现放进现有平台模块。** 这会让独立的窗口贴图和录制工作进程直接依赖平台功能集合，还会打破录制层对平台堆诊断的依赖约束。

**只比较程序路径。** 同一程序的其他实例没有获得当前会话的授权，仍须逐端检查管道创建者和进程关系。

## Consequences

多一个小型平台 crate 以及两种系统查询路径需要验证。系统接口可能改变，异常返回长度不得按旧布局读取。路径相同只表示进程来自同一程序位置，不能证明文件签名或授予屏幕、文件和剪贴板访问权限。每个功能仍须核对具体请求。

[原生测试](../../../../crates/worker/src/tests.rs)对照当前进程的两条查询路径，覆盖正常启动、标准流缺失、隔代管道和另一位置的同内容程序。性能按[录制对照](../../../work/media-results.md)分别统计身份校验段、完整启动及最终画面。
