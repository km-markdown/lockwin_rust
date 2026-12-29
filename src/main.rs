#![windows_subsystem = "windows"]

// Multi‑monitor overlay lock screen. Windows 10 / 11, x64.
// Build: cargo build --release
//
// NOTE: This is a screen locker. Run it only on your own machine.

use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null_mut};

use windows_sys::Win32::Foundation::{
    GetLastError, BOOL, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, EnumDisplayMonitors,
    GetMonitorInfoW, HMONITOR, MONITORINFO, PAINTSTRUCT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Power::SetThreadExecutionState;
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetAsyncKeyState, SetFocus, VK_APPS, VK_CONTROL, VK_ESCAPE, VK_LWIN, VK_MENU,
    VK_RWIN, VK_SHIFT, VK_TAB,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowW,
    GetCursorPos, GetForegroundWindow, GetMessageW, GetWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowTextW, HHOOK, IsDialogMessageW, IsWindow, KBDLLHOOKSTRUCT, KillTimer, LoadCursorW,
    MessageBoxW, PostQuitMessage, RegisterClassExW, SetCursorPos, SetForegroundWindow,
    SetCursor, SetLayeredWindowAttributes, SetTimer, SetWindowLongPtrW, SetWindowPos,
    SetWindowsHookExW, SetWindowTextW, ShowWindow, TranslateMessage, UnhookWindowsHookEx, BN_CLICKED,
    BS_DEFPUSHBUTTON, BS_PUSHBUTTON, CREATESTRUCTW, ES_AUTOHSCROLL, ES_PASSWORD, GW_CHILD,
    GW_HWNDNEXT, GWLP_ID, GWLP_USERDATA, HC_ACTION, HWND_TOPMOST, IDC_ARROW, LWA_ALPHA, MB_ICONERROR,
    MB_OK, MSG, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOW, WH_KEYBOARD_LL,
    WM_CLOSE, WM_COMMAND, WM_CREATE, WM_DESTROY, WM_KEYDOWN, WM_NCCREATE, WM_NCDESTROY, WM_PAINT,
    WM_DISPLAYCHANGE, WM_SETCURSOR, WM_SYSKEYDOWN, WM_TIMER, WNDCLASSEXW, WS_CHILD, WS_CAPTION,
    WS_EX_CLIENTEDGE, WS_EX_DLGMODALFRAME, WS_EX_LAYERED, WS_EX_TOPMOST, WS_EX_CONTROLPARENT,
    WS_POPUP, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

use std::sync::atomic::{AtomicBool, Ordering};

// ============================================================
// Configuration
// ============================================================

const PASSWORD: &str = "Lock@1234";

// 调试开关：调试阶段true，显示右下角Exit应急按钮；正式发布改为false，按钮完全不生成
const DEBUG_SHOW_EXIT_BTN: bool = false;

// DEBUG: 调试期放大按钮、提高不透明度，方便确认它出现；调试通过后再改回小尺寸
const BTN_W: i32 = 15;
const BTN_H: i32 = 15;
const PAD: i32 = 1;

// Exit按钮尺寸，可以和解锁按钮不一样
const EXIT_BTN_W: i32 = 100;
const EXIT_BTN_H: i32 = 36;

// DEBUG: 调试期用较高的不透明度（更实、更易看到）；正式版可改回 1 或 200
const OPACITY: u8 = 1;

const ID_UNLOCK: i32 = 2001;
const ID_EXIT: i32 = 2002; //新增Exit按钮ID
const ID_EDIT: i32 = 3001;
const ID_OK: i32 = 3002;
const ID_CANCEL: i32 = 3003;

const ID_MOUSE_TIMER: usize = 4001;
const ID_MOUSE_ANIM_TIMER: usize = 4002;
const ID_KEEP_TOP_TIMER: usize = 4003;
const ID_OPACITY_TIMER: usize = 4004;
const OPACITY_CHANGE_DELAY_MS: u32 = 5 * 60 * 1000;

const MOUSE_MOVE_INTERVAL_MS: u32 = 1 * 60 * 1000;
const MOUSE_ANIM_INTERVAL_MS: u32 = 30;
const MOUSE_STEP_COUNT: i32 = 20;
const MOUSE_MAX_OFFSET: f64 = 100.0;

const KEEP_TOP_INTERVAL_MS: u32 = 200;

const MAIN_CLASS: &str = "LockMultiScreenClass";
const PASSWORD_CLASS: &str = "LockPasswordDialogClass";

const TRUE_: BOOL = 1;
const FALSE_: BOOL = 0;

const ES_CONTINUOUS: u32 = 0x8000_0000;
const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;
const ES_DISPLAY_REQUIRED: u32 = 0x0000_0002;
const ERROR_CLASS_ALREADY_EXISTS: u32 = 1410;
const COLOR_BTNFACE: i32 = 15;

// ============================================================
// Wide string helper
// ============================================================

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}


// 日志总开关：默认 false，不写任何日志。需要排查时改成 true 或调用 enable_logging()
static LOG_ENABLED: AtomicBool = AtomicBool::new(false);
pub fn enable_logging() {
    LOG_ENABLED.store(true, Ordering::Relaxed);
}

fn log_path() -> std::path::PathBuf {
    std::env::current_exe()
        .map(|p| p.with_file_name("multi_lock.log"))
        .unwrap_or_else(|_| std::path::PathBuf::from("multi_lock.log"))
}

fn log_line(msg: &str) {
    if !LOG_ENABLED.load(Ordering::Relaxed) {
        return; // 开关关闭，直接返回，不开文件、不写盘
    }
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path())
    {
        let _ = writeln!(f, "{}", msg);
    }
}

macro_rules! logm {
    ($($arg:tt)*) => { log_line(&format!($($arg)*)) };
}

fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("PANIC: {}", info);
        // panic 始终记录，不受 LOG_ENABLED 影响（崩溃信息太重要）
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path())
        {
            let _ = writeln!(f, "{}", msg);
        }
    }));
}

// ============================================================
// State
// ============================================================

#[derive(Default)]
struct MouseAnim {
    active: bool,
    returning: bool,
    origin: (i32, i32),
    target: (i32, i32),
    step: i32,
}

struct AppCtx {
    rc_virtual: RECT,
    hwnd: HWND,
    anim: MouseAnim,
    unlocked: bool,
    pass_dialog_open: bool,
}

impl AppCtx {
    fn new() -> Self {
        Self {
            rc_virtual: unsafe { zeroed() },
            hwnd: null_mut(),
            anim: MouseAnim::default(),
            unlocked: false,
            pass_dialog_open: false,
        }
    }
}

#[derive(Default)]
struct PasswordState {
    h_edit: HWND,
    accepted: bool,
    done: bool,
}

static mut G_HOOK: HHOOK = null_mut();
static mut G_INST: HINSTANCE = null_mut();
static mut G_TASKBAR_DISABLED: bool = false;
static mut G_DESTROYED: bool = false;
static mut G_CTX: *mut AppCtx = null_mut();

/// 查找主显示器HMONITOR，替代不存在的GetPrimaryMonitor
unsafe extern "system" fn find_primary_monitor_proc(
    hmon: HMONITOR,
    _hdc: *mut c_void,
    _rc: *mut RECT,
    param: LPARAM,
) -> i32 {
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(hmon, &mut mi) != FALSE_ {
        // MONITORINFO.dwFlags MONITORINFOF_PRIMARY = 1
        if mi.dwFlags & 1 != 0 {
            let out = param as *mut HMONITOR;
            *out = hmon;
            return 0; // stop enum
        }
    }
    1
}

unsafe fn get_primary_monitor() -> HMONITOR {
    let mut hmon_primary: HMONITOR = null_mut();
    EnumDisplayMonitors(
        null_mut(),
        null_mut(),
        Some(find_primary_monitor_proc),
        &mut hmon_primary as *mut HMONITOR as LPARAM,
    );
    hmon_primary
}

// ============================================================
// Monitor geometry
// ============================================================

unsafe extern "system" fn monitor_enum_proc(
    _hmon: HMONITOR,
    _hdc: *mut c_void,
    rc: *mut RECT,
    param: LPARAM,
) -> i32 {
    let ctx = &mut *(param as *mut AppCtx);
    let r = &*rc;
    ctx.rc_virtual.left = ctx.rc_virtual.left.min(r.left);
    ctx.rc_virtual.top = ctx.rc_virtual.top.min(r.top);
    ctx.rc_virtual.right = ctx.rc_virtual.right.max(r.right);
    ctx.rc_virtual.bottom = ctx.rc_virtual.bottom.max(r.bottom);
    1
}

unsafe fn calculate_virtual_desktop(ctx: &mut AppCtx) -> bool {
    ctx.rc_virtual = RECT {
        left: i32::MAX,
        top: i32::MAX,
        right: i32::MIN,
        bottom: i32::MIN,
    };
    if EnumDisplayMonitors(
        null_mut(),
        null_mut(),
        Some(monitor_enum_proc),
        ctx as *mut AppCtx as LPARAM,
    ) == FALSE_
    {
        return false;
    }
    ctx.rc_virtual.left < ctx.rc_virtual.right && ctx.rc_virtual.top < ctx.rc_virtual.bottom
}

// ============================================================
// Buttons on each monitor
// ============================================================

unsafe fn create_monitor_button(ctx: &AppCtx, hmon: HMONITOR) {
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(hmon, &mut mi) == FALSE_ {
        return;
    }
    let r = mi.rcMonitor;
    // 贴到每台显示器的“左下角”。子窗口坐标是相对遮罩窗口客户区左上角
    // （= 虚拟桌面左上角）的，所以要先减去 rc_virtual 的偏移。
    let x = (r.left - ctx.rc_virtual.left) + PAD;
    let y = (r.bottom - ctx.rc_virtual.top) - BTN_H - PAD;
    let style: u32 = WS_CHILD | WS_VISIBLE | WS_TABSTOP | (BS_PUSHBUTTON as u32);
    CreateWindowExW(
        0,
        wide("BUTTON").as_ptr(),
        wide(".").as_ptr(),
        style,
        x,
        y,
        BTN_W,
        BTN_H,
        ctx.hwnd,
        ID_UNLOCK as *mut c_void,
        GetModuleHandleW(null_mut()),
        null_mut(),
    );
}

/// 创建主显示器右下角Exit应急按钮，仅主屏幕
unsafe fn create_exit_button(ctx: &AppCtx) {
    let hmon_primary = get_primary_monitor();
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(hmon_primary, &mut mi) == FALSE_ {
        return;
    }
    let r = mi.rcMonitor;
    // 子窗口坐标基于虚拟桌面左上角
    let x = (r.right - ctx.rc_virtual.left) - EXIT_BTN_W - PAD;
    let y = (r.bottom - ctx.rc_virtual.top) - EXIT_BTN_H - PAD;

    let style: u32 = WS_CHILD | WS_VISIBLE | WS_TABSTOP | (BS_PUSHBUTTON as u32);
    CreateWindowExW(
        0,
        wide("BUTTON").as_ptr(),
        wide("Exit").as_ptr(),
        style,
        x,
        y,
        EXIT_BTN_W,
        EXIT_BTN_H,
        ctx.hwnd,
        ID_EXIT as *mut c_void,
        GetModuleHandleW(null_mut()),
        null_mut(),
    );
}

unsafe extern "system" fn spawn_button_proc(
    hmon: HMONITOR,
    _hdc: *mut c_void,
    _rc: *mut RECT,
    param: LPARAM,
) -> i32 {
    let ctx = &*(param as *mut AppCtx);
    create_monitor_button(ctx, hmon);
    1
}

unsafe fn spawn_all_buttons(ctx: &mut AppCtx) {
    EnumDisplayMonitors(
        null_mut(),
        null_mut(),
        Some(spawn_button_proc),
        ctx as *mut AppCtx as LPARAM,
    );
    // 调试模式才生成Exit按钮
    if DEBUG_SHOW_EXIT_BTN {
        create_exit_button(ctx);
    }
}

unsafe fn refresh_layout(ctx: &mut AppCtx) {
    if !calculate_virtual_desktop(ctx) {
        return;
    }
    let mut child = GetWindow(ctx.hwnd, GW_CHILD);
    while child != null_mut() {
        let next = GetWindow(child, GW_HWNDNEXT);
        let wid = GetWindowLongPtrW(child, GWLP_ID);
        if wid == ID_UNLOCK as isize || wid == ID_EXIT as isize {
            DestroyWindow(child);
        }
        child = next;
    }
    let x = ctx.rc_virtual.left;
    let y = ctx.rc_virtual.top;
    let w = ctx.rc_virtual.right - ctx.rc_virtual.left;
    let h = ctx.rc_virtual.bottom - ctx.rc_virtual.top;
    SetWindowPos(
        ctx.hwnd,
        HWND_TOPMOST,
        x,
        y,
        w,
        h,
        SWP_NOACTIVATE | SWP_FRAMECHANGED,
    );
    spawn_all_buttons(ctx);
}

// ============================================================
// Smooth mouse animation
// ============================================================

fn ease_in_out(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

fn rand_f64() -> f64 {
    unsafe { GetTickCount() as f64 / u32::MAX as f64 }
}

unsafe fn start_mouse_animation(ctx: &mut AppCtx) {
    if ctx.anim.active {
        return;
    }
    let mut pt: POINT = zeroed();
    if GetCursorPos(&mut pt) == FALSE_ {
        return;
    }
    let angle = rand_f64() * 6.283_185_307_18;
    let radius = rand_f64() * MOUSE_MAX_OFFSET;
    let mut tx = pt.x + (angle.cos() * radius) as i32;
    let mut ty = pt.y + (angle.sin() * radius) as i32;
    let rc = ctx.rc_virtual;
    if rc.left < rc.right && rc.top < rc.bottom {
        tx = tx.max(rc.left).min(rc.right - 1);
        ty = ty.max(rc.top).min(rc.bottom - 1);
    }
    ctx.anim = MouseAnim {
        active: true,
        returning: false,
        origin: (pt.x, pt.y),
        target: (tx, ty),
        step: 0,
    };
}

unsafe fn tick_mouse_animation(ctx: &mut AppCtx) {
    if !ctx.anim.active {
        return;
    }
    ctx.anim.step += 1;
    let t = (ctx.anim.step as f64 / MOUSE_STEP_COUNT as f64).min(1.0);
    let e = ease_in_out(t);
    let (from, to) = if ctx.anim.returning {
        (ctx.anim.target, ctx.anim.origin)
    } else {
        (ctx.anim.origin, ctx.anim.target)
    };
    let dx = (to.0 - from.0) as f64;
    let dy = (to.1 - from.1) as f64;
    let mut px = from.0 as f64 + dx * e;
    let mut py = from.1 as f64 + dy * e;
    let bow = (t * std::f64::consts::PI).sin() * 8.0;
    let len = (dx * dx + dy * dy).sqrt() + 1e-6;
    px += (-dy / len) * bow;
    py += (dx / len) * bow;
    SetCursorPos(px as i32, py as i32);
    if t >= 1.0 {
        if !ctx.anim.returning {
            ctx.anim.returning = true;
            ctx.anim.step = 0;
        } else {
            SetCursorPos(ctx.anim.origin.0, ctx.anim.origin.1);
            ctx.anim = MouseAnim::default();
        }
    }
}

// ============================================================
// Low‑level keyboard hook
// ============================================================

unsafe extern "system" fn low_level_keyboard_proc(
    n_code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if n_code == HC_ACTION as i32 {
        let kb = &*(lparam as *const KBDLLHOOKSTRUCT);
        let vk = kb.vkCode;
        let is_down = wparam == WM_KEYDOWN as WPARAM || wparam == WM_SYSKEYDOWN as WPARAM;
        let alt = (GetAsyncKeyState(VK_MENU as i32) as u16 & 0x8000) != 0;
        let ctrl = (GetAsyncKeyState(VK_CONTROL as i32) as u16 & 0x8000) != 0;
        let shift = (GetAsyncKeyState(VK_SHIFT as i32) as u16 & 0x8000) != 0;
        if is_down {
            if vk == VK_LWIN as u32 || vk == VK_RWIN as u32 {
                return 1;
            }
            if alt && (vk == VK_TAB as u32 || vk == VK_ESCAPE as u32) {
                return 1;
            }
            if ctrl && vk == VK_ESCAPE as u32 {
                return 1;
            }
            if ctrl && shift && vk == VK_ESCAPE as u32 {
                return 1;
            }
            if vk == VK_APPS as u32 {
                return 1;
            }
        }
    }
    CallNextHookEx(G_HOOK, n_code, wparam, lparam)
}

unsafe fn install_hook() {
    if G_HOOK != null_mut() {
        return;
    }
    G_HOOK = SetWindowsHookExW(
        WH_KEYBOARD_LL,
        Some(low_level_keyboard_proc),
        G_INST,
        0,
    );
}

unsafe fn uninstall_hook() {
    if G_HOOK != null_mut() {
        UnhookWindowsHookEx(G_HOOK);
        G_HOOK = null_mut();
    }
}

// ============================================================
// Taskbar
// ============================================================

unsafe fn set_taskbar_enabled(enabled: bool) {
    let flag = if enabled { TRUE_ } else { FALSE_ };
    let h_tray = FindWindowW(wide("Shell_TrayWnd").as_ptr(), null_mut());
    if h_tray != null_mut() {
        EnableWindow(h_tray, flag);
    }
    let h_sec = FindWindowW(wide("Shell_SecondaryTrayWnd").as_ptr(), null_mut());
    if h_sec != null_mut() {
        EnableWindow(h_sec, flag);
    }
    G_TASKBAR_DISABLED = !enabled;
}

// ============================================================
// Password dialog
// ============================================================

unsafe extern "system" fn password_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCCREATE => {
            let cs = &*(lparam as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            TRUE_ as LRESULT
        }
        WM_CREATE => {
            let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PasswordState;
            let inst = GetModuleHandleW(null_mut());
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Unlock Password：").as_ptr(),
                WS_CHILD | WS_VISIBLE,
                25,
                25,
                300,
                24,
                hwnd,
                null_mut(),
                inst,
                null_mut(),
            );
            let style: u32 =
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | (ES_PASSWORD as u32) | (ES_AUTOHSCROLL as u32);
            let h_edit = CreateWindowExW(
                WS_EX_CLIENTEDGE,
                wide("EDIT").as_ptr(),
                wide("").as_ptr(),
                style,
                25,
                55,
                300,
                28,
                hwnd,
                ID_EDIT as *mut c_void,
                inst,
                null_mut(),
            );
            (*state_ptr).h_edit = h_edit;
            let ok_style: u32 = WS_CHILD | WS_VISIBLE | WS_TABSTOP | (BS_DEFPUSHBUTTON as u32);
            CreateWindowExW(
                0,
                wide("BUTTON").as_ptr(),
                wide("OK").as_ptr(),
                ok_style,
                65,
                105,
                100,
                34,
                hwnd,
                ID_OK as *mut c_void,
                inst,
                null_mut(),
            );
            let cancel_style: u32 = WS_CHILD | WS_VISIBLE | WS_TABSTOP | (BS_PUSHBUTTON as u32);
            CreateWindowExW(
                0,
                wide("BUTTON").as_ptr(),
                wide("Cancel").as_ptr(),
                cancel_style,
                185,
                105,
                100,
                34,
                hwnd,
                ID_CANCEL as *mut c_void,
                inst,
                null_mut(),
            );
            SetFocus(h_edit);
            0
        }
        WM_COMMAND => {
            let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PasswordState;
            if !state_ptr.is_null() {
                let id = wparam as i32 & 0xFFFF;
                if id == ID_OK {
                    let mut buf = [0u16; 256];
                    let n = GetWindowTextW(
                        (*state_ptr).h_edit,
                        buf.as_mut_ptr(),
                        buf.len() as i32,
                    );
                    let input = String::from_utf16_lossy(&buf[..n as usize]);
                    if input == PASSWORD {
                        (*state_ptr).accepted = true;
                        (*state_ptr).done = true;
                        DestroyWindow(hwnd);
                    } else {
                        let p = (*state_ptr).h_edit;
                        MessageBoxW(
                            hwnd,
                            wide("Password is error! Input Again").as_ptr(),
                            wide("Verify failed").as_ptr(),
                            MB_OK | MB_ICONERROR,
                        );
                        SetWindowTextW(p, wide("").as_ptr());
                        SetFocus(p);
                    }
                    return 0;
                }
                if id == ID_CANCEL {
                    (*state_ptr).done = true;
                    DestroyWindow(hwnd);
                    return 0;
                }
            }
            0
        }
        WM_CLOSE => {
            let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PasswordState;
            if !state_ptr.is_null() {
                (*state_ptr).done = true;
            }
            DestroyWindow(hwnd);
            0
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn register_password_class(inst: HINSTANCE) -> bool {
    let mut wc: WNDCLASSEXW = zeroed();
    wc.cbSize = size_of::<WNDCLASSEXW>() as u32;
    wc.lpfnWndProc = Some(password_wnd_proc);
    wc.hInstance = inst;
    let class_name = wide(PASSWORD_CLASS);
    wc.lpszClassName = class_name.as_ptr();
    wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
    wc.hbrBackground = (COLOR_BTNFACE + 1) as *mut c_void;
    if RegisterClassExW(&wc) != 0 {
        return true;
    }
    GetLastError() == ERROR_CLASS_ALREADY_EXISTS
}

unsafe fn prompt_password(parent: HWND) -> bool {
    let ctx = &mut *G_CTX;
    let mut state = PasswordState::default();

    // 以「主显示器」rcMonitor 的中心为基准居中，而不是整个虚拟桌面。
    // parent 遮罩覆盖整个虚拟桌面，用它的 rect 中心在多屏下会落到屏幕交界处。
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    let (cx, cy) = if GetMonitorInfoW(get_primary_monitor(), &mut mi) != FALSE_ {
        let r = mi.rcMonitor;
        ((r.left + r.right) / 2, (r.top + r.bottom) / 2)
    } else {
        // 兜底：拿不到主屏信息时退回旧逻辑（虚拟桌面中心）
        let mut pr: RECT = zeroed();
        GetWindowRect(parent, &mut pr);
        ((pr.left + pr.right) / 2, (pr.top + pr.bottom) / 2)
    };

    ctx.pass_dialog_open = true;
    EnableWindow(parent, FALSE_);

    let h_dlg = CreateWindowExW(
        WS_EX_DLGMODALFRAME | WS_EX_CONTROLPARENT,
        wide(PASSWORD_CLASS).as_ptr(),
        wide("Unlock Password").as_ptr(),
        WS_POPUP | WS_CAPTION | WS_SYSMENU,
        cx - 180,
        cy - 90,
        360,
        190,
        parent,
        null_mut(),
        GetModuleHandleW(null_mut()),
        &mut state as *mut PasswordState as *mut c_void,
    );

    if h_dlg == null_mut() {
        EnableWindow(parent, TRUE_);
        ctx.pass_dialog_open = false;
        SetForegroundWindow(parent);
        return false;
    }
    ShowWindow(h_dlg, SW_SHOW);
    SetForegroundWindow(h_dlg);

    let mut msg: MSG = zeroed();
    while IsWindow(h_dlg) != FALSE_ {
        let r = GetMessageW(&mut msg, null_mut(), 0, 0);
        if r <= 0 {
            if r == 0 {
                PostQuitMessage(msg.wParam as i32);
            }
            break;
        }
        if IsDialogMessageW(h_dlg, &mut msg) == FALSE_ {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    EnableWindow(parent, TRUE_);
    ctx.pass_dialog_open = false;
    SetForegroundWindow(parent);
    state.accepted
}

// ============================================================
// Main window
// ============================================================

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ctx = &mut *G_CTX;
    if msg != WM_TIMER && msg != WM_PAINT {
        logm!("wnd_proc msg=0x{:X} hwnd={:?}", msg, hwnd);
    }
    match msg {
        WM_NCCREATE => {
            logm!("WM_NCCREATE hwnd={:?}", hwnd);
            let cs = &*(lparam as *const CREATESTRUCTW);
            G_CTX = cs.lpCreateParams as *mut AppCtx;
            (*G_CTX).hwnd = hwnd;
            TRUE_ as LRESULT
        }
        WM_CREATE => {
            logm!("WM_CREATE begin");
            refresh_layout(ctx);
            logm!("refresh_layout done");
            SetTimer(hwnd, ID_MOUSE_TIMER, MOUSE_MOVE_INTERVAL_MS, None);
            SetTimer(hwnd, ID_KEEP_TOP_TIMER, KEEP_TOP_INTERVAL_MS, None);
            SetTimer(hwnd, ID_OPACITY_TIMER, OPACITY_CHANGE_DELAY_MS, None);
            install_hook();
            logm!("hook installed");
            set_taskbar_enabled(false);
            logm!("WM_CREATE done");
            0
        }
        WM_TIMER => {
            let id = wparam as usize;
            if id == ID_MOUSE_TIMER {
                start_mouse_animation(ctx);
                if ctx.anim.active {
                    SetTimer(hwnd, ID_MOUSE_ANIM_TIMER, MOUSE_ANIM_INTERVAL_MS, None);
                }
            } else if id == ID_MOUSE_ANIM_TIMER {
                tick_mouse_animation(ctx);
                if !ctx.anim.active {
                    KillTimer(hwnd, ID_MOUSE_ANIM_TIMER);
                }
            } else if id == ID_OPACITY_TIMER {
                SetLayeredWindowAttributes(hwnd, 0, 222, LWA_ALPHA);
                KillTimer(hwnd, ID_OPACITY_TIMER);
            } else if id == ID_KEEP_TOP_TIMER {
                SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED);
                if !ctx.unlocked && !ctx.pass_dialog_open && GetForegroundWindow() != ctx.hwnd {
                    SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                    SetForegroundWindow(hwnd);
                }
            }
            0
        }
        WM_COMMAND => {
            let id = wparam as i32 & 0xFFFF;
            let code = (wparam as i32 >> 16) as i16;
            if id == ID_UNLOCK && code == BN_CLICKED as i16 {
				ctx.unlocked = true;                 // 停掉 keep-top 抢前台
				let ok = prompt_password(hwnd);      // 先弹密码框校验
				if ok {
					// 密码正确 -> 拉起 Windows 原生锁屏，随后销毁遮罩
					windows_sys::Win32::System::Shutdown::LockWorkStation();
					DestroyWindow(hwnd);
				} else {
					// 密码错误或取消 -> 保持遮罩，抢回前台
					ctx.unlocked = false;
					SetForegroundWindow(hwnd);
				}
			}
            // 新增Exit按钮点击：直接销毁主窗口退出程序
            if id == ID_EXIT && code == BN_CLICKED as i16 {
                logm!("Exit button clicked, force destroy main window");
                DestroyWindow(hwnd);
            }
            0
        }
        WM_DISPLAYCHANGE => {
            refresh_layout(ctx);
            0
        }
        WM_SETCURSOR => {
            // 全屏置顶遮罩盖住光标时，系统会问它要什么光标；不处理就会显示成
            // busy 圈。这里显式设成箭头并返回 TRUE，阻止 DefWindowProc 覆盖。
            SetCursor(LoadCursorW(null_mut(), IDC_ARROW));
            1
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let rc = ps.rcPaint;
            let brush = CreateSolidBrush(0x000000);
            FillRect(hdc, &rc, brush);
            DeleteObject(brush);
            EndPaint(hwnd, &ps);
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            G_DESTROYED = true;
            KillTimer(hwnd, ID_MOUSE_TIMER);
            KillTimer(hwnd, ID_MOUSE_ANIM_TIMER);
            KillTimer(hwnd, ID_KEEP_TOP_TIMER);
            KillTimer(hwnd, ID_OPACITY_TIMER);
            uninstall_hook();
            if G_TASKBAR_DISABLED {
                set_taskbar_enabled(true);
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

// ============================================================
// Entry
// ============================================================

fn main() {
    install_panic_hook();
    logm!("=== main start ===");
    unsafe {
        let inst = GetModuleHandleW(null_mut());
        G_INST = inst;
        logm!("module handle = {:?}", inst);
        if !register_password_class(inst) {
            logm!("register_password_class FAILED, err={}", GetLastError());
            return;
        }
        logm!("password class ok");
        let mut wc: WNDCLASSEXW = zeroed();
        wc.cbSize = size_of::<WNDCLASSEXW>() as u32;
        wc.lpfnWndProc = Some(wnd_proc);
        wc.hInstance = inst;
        let main_class = wide(MAIN_CLASS);
        wc.lpszClassName = main_class.as_ptr();
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        wc.hbrBackground = (COLOR_BTNFACE + 1) as *mut c_void;
        if RegisterClassExW(&wc) == 0 {
            logm!("RegisterClassExW FAILED, err={}", GetLastError());
            return;
        }
        logm!("main class ok");
        let mut app = AppCtx::new();
        G_CTX = &mut app as *mut AppCtx;
        let main_class2 = wide(MAIN_CLASS);
        let title = wide("Multi Monitor Overlay");
        let h_main = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST,
            main_class2.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            inst,
            &mut app as *mut AppCtx as *mut c_void,
        );
        if h_main == null_mut() {
            logm!("CreateWindowExW FAILED, err={}", GetLastError());
            return;
        }
        logm!("main window created = {:?}", h_main);
        SetLayeredWindowAttributes(h_main, 0, OPACITY, LWA_ALPHA);
        ShowWindow(h_main, SW_SHOW);
        logm!("shown, entering message loop");
        let mut msg: MSG = zeroed();
        loop {
            let ret = GetMessageW(&mut msg, null_mut(), 0, 0);
            if ret > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            } else if ret == 0 {
                // 修复 static_mut_refs：通过原始指针读取，不产生共享引用
                let g_destroyed_val = *(&raw const G_DESTROYED);
                logm!(
                    "message loop: got WM_QUIT, hwnd={:?} wparam={} destroyed={} iswindow={}",
                    msg.hwnd,
                    msg.wParam,
                    g_destroyed_val,
                    IsWindow(h_main)
                );
                if IsWindow(h_main) == FALSE_ {
                    break;
                }
                continue;
            } else {
                let e = GetLastError();
                logm!("message loop: GetMessage FAILED ret={} err={}", ret, e);
                if e == 0 {
                    continue;
                }
                break;
            }
        }
        logm!("message loop exited");
        uninstall_hook();
        if G_TASKBAR_DISABLED {
            set_taskbar_enabled(true);
        }
        let _ = GetCurrentThreadId;
    }
}
