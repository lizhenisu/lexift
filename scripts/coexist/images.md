# 旧版贴图与文件编辑的合成输入对照

[共存套件](README.md)与此处共用固定标签、离线编译缓存、窗口归属及桌面保护。图像夹具只用于同机对照，不参与 Next 的 Cargo 图、安装包或默认启动。两种对照程序分别命名及保留校验记录。

## 边界

- [构建器](build_images.py)从同一个 rc.18 提交导出新的临时树。在共存夹具的基础上只向旧版图像运行时注入[受控适配器](image.rs.in)。保留旧的导入、历史、贴图、图像渲染、菜单和编辑决策。拒绝屏幕截取和录屏命令。程序不读取个人设置，不注册登录启动，不打开模型、音源、网络或系统剪贴板。程序和测试数据全部位于本工作树的 `target/m7/legacy` 下。
- 旧版只接受受控进程内的文件和图片输入。文件和剪贴板都提供同一张 400 × 240 合成图。预乘 RGBA 包含透明孔、半透明边条和不对称色块。请求仍经旧版 Core 和 App 的后台任务派发。输出只向本轮 `pixels` 目录独占新建有界的原始文件，无系统复制行为。测试不覆盖 Shell 文件对话框、操作系统剪贴板编码或真实文件导入解码器。
- [启动前核对](image-proof.ps1)锁定程序摘要、工具链、补丁、脚本、工具包复制提供方和运行目录。程序可见窗口属于当前受控进程。键盘和鼠标输入均先核对目标。客户区截图前后检查遮挡并使用中性衬底。不读取桌面全屏或任何第三方窗口。验证结果和原始图片只保存在忽略目录。
- [独立计算](image_output.py)复用新版的[原图定义](../picture-ui/pixels.py)，按整数舍入计算旧版的预乘格式。检查通道、输出数量、尺寸、完整颜色和透明度。对照新端的直通 RGBA 要考虑通道定义。不能只凭两端的文件摘要判断像素相同。

## 运行

```powershell
python -I -B scripts/coexist/build_images.py
```

检查编译输出中的新来源标识和 SHA256，用于下列命令。先通过只读检查，再在可用的双屏、桌面空闲时运行。不要在真实旧程序已启动或 Alt+A 已占用时运行。

```powershell
& ./scripts/coexist/images.ps1 -Archive $archive -Sha256 $hash -Check
& ./scripts/coexist/images.ps1 -Archive $archive -Sha256 $hash -Cases pin,editor -Languages en,zh -Dpi 96,120
```

## 对照 Next

先在隔离的 `native-tests` 验证宿主完成同一组合，记录其 SHA256。两轮桌面操作串行。`$oldRun` 和 `$newRun` 分别为两项脚本首行输出的 UTC 目录编号。

```powershell
& ./scripts/picture-ui/run.ps1 -Binary $testApp -Cases sourcePin,sourceEditor -Languages en,zh -Dpi 96,120
python -I -B scripts/coexist/test_compare_images.py
python -I -B scripts/coexist/compare_images.py $oldRun $newRun $hash $nextHash
```

旧端用贴图菜单的首个可用项及独立编辑器下方或上方的复制按钮。检查同一进程、GUI 线程、窗口角色、工具栏物理尺寸与鼠标命中。菜单的捕获排除读数必须为 17，不把空白截图用作菜单视觉证据。旧版普通截图键在图片编辑态不可用。新版贴图菜单由键盘选“复制图片”，编辑器按 Ctrl+C。分别记录返回焦点、配置身份、窗口尺寸与销毁。核对旧端原始文件，使用独立 PNG 检查器和 FFmpeg 核查新版的输入及接收器文件，按相同预乘规则比较所有像素。报告中不包含图像正文。

### 缩放后旋转并复制

分两轮桌面操作，仍用上文的摘要和同一受控图片。将这两轮各自的 UTC 目录号代入最后一行。

```powershell
& ./scripts/coexist/images.ps1 -Archive $archive -Sha256 $hash -Cases rotate -Languages en,zh -Dpi 96,120
& ./scripts/picture-ui/run.ps1 -Binary $testApp -Cases turnPin -Languages en,zh -Dpi 96,120
python -I -B scripts/coexist/compare_images.py $oldRun $newRun $hash $nextHash --rotate
```

旧端从菜单尾部向上导航，避开识别选项可用性造成的索引变化。新端用无障碍控件选择缩放和方向，键盘执行复制。两端都要核对源焦点、窗口身份和显示尺寸。50% 缩放后内容为 200 × 120，顺时针旋转后为 120 × 200。旧端另计每边 8 DIP 的阴影。检查旧端预乘格式的 240 × 400 结果。按原图逐点计算落点，再由新版 PNG 检查器独立反算来源并使用 FFmpeg 解码，检查透明孔、半透明边条、完整色块和每个像素。
