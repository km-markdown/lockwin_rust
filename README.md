# Multi Monitor Overlay Lock（多显示器锁屏遮罩）

一个用 Rust 编写的 Windows 10 / 11 (x64) 多显示器全屏锁屏遮罩程序。它会在所有显示器上覆盖一层半透明黑色遮罩，屏蔽常用系统快捷键、禁用任务栏，并通过密码校验后才允许解锁并拉起 Windows 原生锁屏。

> ⚠️ **用途说明**：这是一个屏幕锁定工具，请仅在你自己的机器上使用。请勿用于锁定他人设备或任何未获授权的场景。

---

## 功能特性

- **多显示器全覆盖**：自动枚举所有显示器，计算虚拟桌面范围，在每台屏幕上生成遮罩窗口。
- **半透明遮罩**：默认以较低不透明度覆盖，一段时间（`OPACITY_CHANGE_DELAY_MS`）后自动加深到 `222`。
- **快捷键拦截**：通过低级键盘钩子（`WH_KEYBOARD_LL`）屏蔽 Win 键、Alt+Tab、Alt+Esc、Ctrl+Esc、Ctrl+Shift+Esc、Apps/菜单键等。
- **任务栏禁用**：锁定期间禁用主屏与副屏任务栏（`Shell_TrayWnd` / `Shell_SecondaryTrayWnd`）。
- **密码解锁**：每台显示器左下角有小解锁按钮，点击后弹出密码框校验，密码正确才拉起系统原生锁屏。
- **防休眠**：使用 `SetThreadExecutionState` 阻止系统进入睡眠、显示器关闭。
- **置顶守护**：定时器周期性把遮罩窗口拉回最上层并设为前台窗口，防止被其他窗口盖住。
- **鼠标微动动画**：空闲一段时间后让鼠标做小幅随机缓动，可用于保持“在线/活跃”状态。
- **显示变化自适应**：插拔显示器或分辨率变化时（`WM_DISPLAYCHANGE`）自动重算布局并重建按钮。
- **应急退出按钮**：调试模式下在主屏右下角生成 `Exit` 按钮，可强制退出（发布时关闭）。
- **日志与崩溃记录**：可选日志开关，panic 时会把崩溃信息写入日志文件。

---

## 环境要求

- Windows 10 / 11，x64
- [Rust 工具链](https://rustup.rs/)（建议使用 stable）
- 依赖：`windows-sys`（在 `Cargo.toml` 中引入，需启用对应 Win32 特性）

示例 `Cargo.toml`：

```toml
[dependencies]
windows-sys = { version = "0.59", features = [
    "Win32_Foundation",
    "Win32_Graphics_Gdi",
    "Win32_System_LibraryLoader",
    "Win32_System_Power",
    "Win32_System_SystemInformation",
    "Win32_System_Threading",
    "Win32_System_Shutdown",
    "Win32_UI_Input_KeyboardAndMouse",
    "Win32_UI_WindowsAndMessaging",
] }
```

> 具体特性以你实际使用的 `windows-sys` 版本为准，编译报错时按提示补齐即可。

---

## 编译

```bash
cargo build --release
```

产物位于 `target/release/`。由于设置了 `#![windows_subsystem = "windows"]`，程序会以无控制台窗口方式运行。

---

## 使用

1. 直接运行编译出的可执行文件（或 `cargo run --release`）。
2. 程序会在所有显示器上覆盖遮罩并进入锁定状态。
3. 点击任意显示器左下角的解锁按钮（`.`），在弹出的密码框中输入密码。
4. 密码正确 → 调用 `LockWorkStation()` 拉起 Windows 原生锁屏，并销毁遮罩。
5. 密码错误或取消 → 遮罩保持，并重新抢回前台。

### 默认密码

```rust
const PASSWORD: &str = "Lock@1234";
```

**请务必在编译前修改为你自己的密码。**

---

## 配置说明

程序顶部集中了常用可调参数：

| 常量 | 说明 |
|---|---|
| `PASSWORD` | 解锁密码（明文，建议修改） |
| `DEBUG_SHOW_EXIT_BTN` | `true` 时显示右下角 `Exit` 应急按钮；发布时设为 `false` |
| `BTN_W` / `BTN_H` / `PAD` | 解锁按钮尺寸与边距 |
| `EXIT_BTN_W` / `EXIT_BTN_H` | 退出按钮尺寸 |
| `OPACITY` | 遮罩初始不透明度（0–255） |
| `MOUSE_MOVE_INTERVAL_MS` | 触发鼠标微动动画的间隔 |
| `OPACITY_CHANGE_DELAY_MS` | 遮罩加深到 `222` 的延迟 |
| `KEEP_TOP_INTERVAL_MS` | 置顶/防休眠守护定时器间隔 |

---

## 日志

日志默认关闭（`LOG_ENABLED = false`）。排查问题时可：

- 将 `LOG_ENABLED` 改为 `true`，或
- 调用 `enable_logging()` 打开。

日志文件输出到可执行文件同目录的 `multi_lock.log`。**panic 崩溃信息无论如何都会记录**，不受开关影响。

---

## 关键实现说明

- **虚拟桌面坐标**：遮罩窗口覆盖整个虚拟桌面，子按钮坐标需减去 `rc_virtual` 的左上角偏移，才能正确贴到各显示器的对应边角。
- **键盘钩子**：`low_level_keyboard_proc` 拦截危险组合键并返回 `1` 阻止传递，其余交给 `CallNextHookEx`。
- **模态密码框**：`prompt_password` 会禁用主窗口、跑独立消息循环，关闭后恢复主窗口焦点。
- **解锁流程**：先校验自定义密码，成功后才交给系统原生锁屏，兼顾“自定义遮罩”和“系统安全锁屏”。

---

## 注意事项 / 限制

- 仅在 Windows 上有效，且为 x64 目标。
- 低级键盘钩子、任务栏禁用属于较强的系统干预，**杀毒软件可能告警**，需在信任环境下运行。
- 若程序异常退出且未能恢复任务栏，可手动重启资源管理器（`explorer.exe`）恢复。
- 发布前请关闭 `DEBUG_SHOW_EXIT_BTN`，否则可直接点击退出，失去锁定意义。
- 密码为明文硬编码，仅适合个人/学习用途，不适合安全敏感场景。

---

## License

仅供个人学习与自用.
