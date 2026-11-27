# xPrtSc 架构说明

`xPrtSc` 是面向 Windows 的原生 Rust 截图与标注工具，采用 Win32 + GDI+ + WinHTTP 实现，无外部运行时依赖。

## 权限与 DPI

- `app.manifest` 配置 `<requestedExecutionLevel level="requireAdministrator" uiAccess="false"/>` 与 `PerMonitorV2` DPI 感知，并通过 `build.rs` 调用 `windres` 嵌入可执行文件资源。
- 管理员权限确保覆盖层在前台窗口为提权进程（如任务管理器、管理员终端）时，依然可以通过 `AttachThreadInput` 正常接收键盘事件（`Esc` / `Enter`），并避免 UIPI 干扰剪贴板和进程探测。
- 启用「开机自启」时通过 `schtasks` 创建 `/SC ONLOGON /RL HIGHEST` 登录任务，使提权程序无需 UAC 弹窗即可随登录自启。

## 剪贴板写入可靠性

针对原先 WPF `OleSetClipboard` 易受其他程序瞬时锁占用而抛出“无法写入剪贴板，可能被其他程序占用”的问题：

1. 预先在内存中完成 `CF_DIB`（32bpp bottom-up `BITMAPINFOHEADER` + BGRA）和 `PNG` 编码，把 `OpenClipboard` 锁持有时间缩短至微秒级。
2. 始终使用常驻后台宿主窗口句柄调用 `OpenClipboard`，避免覆盖层关闭销毁窗口导致剪贴板所有权失效。
3. 内置最多 40 次渐进退避重试（总容忍时间约 1.2 秒），兼容 Windows 剪贴板历史、RDP (`rdpclip.exe`)、微信、浏览器等瞬时监听程序；若仍被持续独占，通过 `GetOpenClipboardWindow` 反查并提示具体占用进程名称。

## 微信让出 Alt+A

- 每秒检测微信进程（`WeChat` / `Weixin` 等）及窗口类名（`WeChat*` / `Weixin*`），微信运行时自动 `UnregisterHotKey`，退出后恢复注册。
- 热键回调中会再次复查，确保刚启动的微信不会失去 `Alt+A`。托盘菜单「开始截图」和双击托盘不受此限制。
