# xPrtSc

Windows 托盘截图与标注工具（Rust 原生 Win32 + GDI+ 实现）。按 **Alt+A** 框选屏幕区域，支持矩形、椭圆、箭头、画笔、马赛克和文字标注，并支持复制到剪贴板、另存为、快速保存和本地 OCR 接口扩展。

## 主要变更（相对 Jietu C# 版）

- **软件改用 Rust 重写**：原生 Win32 + GDI+ 双缓冲渲染与 WinHTTP 请求，编译为单一原生可执行文件 `xPrtSc.exe`，无 .NET 运行时依赖。
- **权限提升**：内嵌 `requireAdministrator` 清单与 `PerMonitorV2` DPI 感知，能够正常覆盖管理员权限窗口响应快捷键并稳定交互。
- **修复剪贴板占用报错**：改用持久隐藏窗口句柄的原生 Win32 `OpenClipboard` + `CF_DIB` / `PNG` 双格式写入，预编码后加锁并配合渐进重试（最长约 1.2s），并在异常占用时精准提示占用进程名，解决“无法写入剪贴板，可能被其他程序占用”报错。
- **软件更名为 `xPrtSc`**：窗口标题、托盘提示、单实例互斥量、设置目录（`%AppData%\xPrtSc\settings.json`，自动兼容读取旧版 `Jietu` 配置）、快存默认目录（`图片\xPrtSc`）与文件名前缀（`xPrtSc_yyyyMMdd_HHmmss.png`）全部统一为 `xPrtSc`。
- **管理员开机自启**：通过 Windows 任务计划程序（`/RL HIGHEST` 登录触发）实现高权限自启，避免系统在 `Run` 注册表项拦截需要提权的程序。

## 功能特性

- **Alt+A 全局截图**：覆盖虚拟多显示器桌面，按物理像素 1:1 导出。
- **选区交互**：拖拽选区、八向手柄缩放、拖动移动；**Esc** 或右键取消；**Enter**、双击选区或「完成」复制到剪贴板并关闭。
- **标注工具**：矩形、椭圆、箭头、画笔、马赛克、文字。支持 8 种颜色与细/中/粗线宽；**Shift** 约束正方形/正圆或 45° 吸附；支持撤销/重做（最多 40 步）和清除。
- **导出方式**：
  - **复制**（`Ctrl+C`）：同时写入 `CF_DIB` 位图与 `PNG` 格式到剪贴板。
  - **保存**（`Ctrl+S`）：系统保存对话框，支持 PNG 与 JPEG（质量 50–100 可调）。
  - **快存**：保存到 `图片\xPrtSc\xPrtSc_yyyyMMdd_HHmmss.png`。
- **微信运行时让出 Alt+A**：自动检测微信进程（`WeChat`、`Weixin`、`WeChatApp`、`WeChatAppEx`、`WeChatPlayer`、`WeChatOCR`、`WeChatUtility`）与窗口类名，微信运行时自动注销 `Alt+A`，微信退出后自动恢复；托盘菜单和双击仍可随时截图。
- **OCR 接口预留**：支持对接本地 `xiaomi-OCR-0` 服务，详情见 [docs/ocr-api.md](docs/ocr-api.md)。

## 构建与测试

在 Windows 上使用 Rust (`x86_64-pc-windows-gnu` + MinGW-w64 `windres`) 构建：

```powershell
cargo test
cargo build --release
```

生成的单文件程序位于：

```text
target\release\xPrtSc.exe
```

## 目录结构

| 路径 | 说明 |
| --- | --- |
| `src/main.rs` | 托盘常驻、全局热键、微信让出与消息循环 |
| `src/overlay.rs` | 全屏覆盖层、选区交互、浮动工具栏与文字输入 |
| `src/capture.rs` | 多显示器虚拟屏幕 `BitBlt` 采集 |
| `src/clipboard.rs` | 原生 Win32 剪贴板重试写入（`CF_DIB` + `PNG`） |
| `src/export.rs` | 合成、PNG/JPEG 编码与文件保存 |
| `src/gdiplus.rs` / `src/painter.rs` | GDI+ 绘图封装与标注/马赛克渲染 |
| `src/settings_ui.rs` / `src/ocr_ui.rs` | 设置与 OCR 结果原生窗口 |
| `src/geometry.rs` / `src/annotation.rs` / `src/ocr.rs` / `src/settings.rs` / `src/quicksave.rs` / `src/wechat.rs` | 核心纯逻辑与单元测试 |
| `app.manifest` / `build.rs` | 管理员清单、`PerMonitorV2`、Common Controls v6 与图标嵌入 |
