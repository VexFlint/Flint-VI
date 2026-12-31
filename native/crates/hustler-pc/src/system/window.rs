// VODKA Continued, 2026-12-29. Adapt rodziggy's window IME handling from 9c233531.
// VODKA Continued, 2026-12-28. Use Normal's seven F10 tabs, layout and controls in Native.
// VODKA Continued, 2026-12-28. Adapt Sanjxz's DLSS-G extent checks (626106f7) and pause on missing inputs.
// VODKA Continued, 2026-12-27. Route overlay and first-person keys from native settings.
//! The game's window (docs/PC_SYSTEM.md, "The window"): an ordinary one, or one that covers the screen it is on.
//!
//! The engine makes one window as it starts and asks Windows for its messages once a frame, on the same thread; its own procedure only hands them
//! on to Windows. So the window is made here, in the way the player wants it, and what comes for it is looked at here first: a wish to close it
//! ends the game, Alt+Enter changes its way, keys and the mouse are the input side's, and the rest is Windows'.
use std::ffi::c_void;
use std::sync::atomic::Ordering::{AcqRel, Acquire, Release};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64};
use std::sync::{Mutex, OnceLock};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BLACK_BRUSH, ClientToScreen, DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW, ExcludeClipRect, FillRect, GetMonitorInfoW,
    GetStockObject, GetWindowDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
    MONITORINFOEXW, MonitorFromRect, MonitorFromWindow, ReleaseDC,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VK_TO_VSC_EX, MapVirtualKeyW, VK_F10};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::imports::Ours;
use super::tasks::lock;
use crate::windowplace;

/// What the input side does with a message; an answer: it was for it, and nobody else sees it.
pub type Messages = fn(window: *mut c_void, message: u32, wparam: usize, lparam: isize) -> Option<isize>;
static MESSAGES: OnceLock<Messages> = OnceLock::new();

/// The game's window, once there is one.
static WINDOW: AtomicIsize = AtomicIsize::new(0);
/// It is to cover the screen when it comes.
static BEGINS_WHOLE: AtomicBool = AtomicBool::new(true);
/// It covers its screen; which that is, and where that lay when the window was put over it.
static WHOLE: AtomicBool = AtomicBool::new(false);
static SCREEN: Mutex<(isize, [i32; 4])> = Mutex::new((0, [0; 4]));
/// The screen it was on when somebody last looked, and how many pictures a second that one shows (0: not known).
static SHOWN_ON: AtomicIsize = AtomicIsize::new(0);
static REFRESH: AtomicU32 = AtomicU32::new(0);
/// The size of the pictures it shows: width, height.
static PICTURE: AtomicU64 = AtomicU64::new(0);
/// Where it was as an ordinary window.
static BEFORE: Mutex<Option<RECT>> = Mutex::new(None);

const ORDINARY: u32 = WS_OVERLAPPEDWINDOW;
const BARE: u32 = WS_POPUP;

pub(super) fn imports() -> Vec<Ours> {
    const WINDOWS: &str = "ext-ms-win-rtcore-ntuser-window-ansi-l1-1-0.dll";
    vec![
        (WINDOWS, "CreateWindowExA", create as *const () as usize),
        (WINDOWS, "DefWindowProcA", procedure as *const () as usize),
        ("ext-ms-win-rtcore-ntuser-window-l1-1-0.dll", "ShowWindow", show as *const () as usize),
    ]
}

/// Who gets the messages for keys and the mouse. Before the game runs.
pub(super) fn tell(messages: Messages) {
    let _ = MESSAGES.set(messages);
}

/// What the engine calls once a frame to say that its first thread goes on. When nobody has for half a minute, another thread of its own ends the game.
static GOES_ON: OnceLock<extern "C" fn()> = OnceLock::new();

/// # Safety
/// `base` is where the build all of this is for is mapped.
pub(super) unsafe fn watched(base: usize) {
    const SAYS_SO: usize = 0x221_59F0;
    // SAFETY: a function of the engine's without arguments, by contract.
    let _ = GOES_ON.set(unsafe { std::mem::transmute::<usize, extern "C" fn()>(base + SAYS_SO) });
}

/// Says it for a frame that takes long for a good reason. (Any thread may.)
pub(crate) fn goes_on() {
    GOES_ON.get().inspect(|says| says());
}

fn ours() -> Option<HWND> {
    let window = WINDOW.load(Acquire);
    (window != 0).then_some(window as HWND)
}

// ---- Where it stands ---------------------------------------------------------------------------------------------------------------------

/// Whether it is to cover the screen or to be an ordinary one: when it comes, or from now on. (The player's setting.)
pub(crate) fn covers(whole: bool) {
    BEGINS_WHOLE.store(whole, Release);
    if let Some(window) = ours() {
        // (Its own thread changes it.)
        // SAFETY: a message for the game's window, without anything that would have to live until it comes.
        unsafe { PostMessageA(window, COVERS, 0, 0) };
    }
}

/// A message of ours: it is to be as [`covers`] says.
const COVERS: u32 = WM_APP + 0x850;
/// The renderer changed the picture size. Recalculate the client area on the window's thread.
const REFIT: u32 = COVERS + 1;

/// Presses a key and lets it go, the way Windows tells the window of it. (For scenes.)
pub(crate) fn press(vk: u8) {
    const GONE_UP: isize = 0b11 << 30;
    let Some(window) = ours() else { return };
    // SAFETY: a plain question, and messages for the game's window.
    unsafe {
        let scan = MapVirtualKeyW(vk.into(), MAPVK_VK_TO_VSC_EX);
        let key = 1 | (scan as isize & 0xff) << 16 | isize::from(scan >> 8 != 0) << 24;
        // (F10 is one of the system's keys, as those are that go down with Alt.)
        let (down, up) = if vk == VK_F10 as u8 { (WM_SYSKEYDOWN, WM_SYSKEYUP) } else { (WM_KEYDOWN, WM_KEYUP) };
        PostMessageA(window, down, vk.into(), key);
        PostMessageA(window, up, vk.into(), key | GONE_UP);
    }
}

fn size(r: &RECT) -> [i32; 2] {
    [r.right - r.left, r.bottom - r.top]
}

/// `[width, height]` made smaller to lie in `room`, its shape kept.
fn within(size: [i32; 2], room: [i32; 2]) -> [i32; 2] {
    let [w, h] = size.map(|n| i64::from(n.max(1)));
    let [across, down] = room.map(|n| i64::from(n.max(1)));
    if w <= across && h <= down {
        return size;
    }
    let made = if w * down > h * across { [across, h * across / w] } else { [w * down / h, down] };
    made.map(|n| n.max(1) as i32)
}

/// Where an ordinary window stands whose inside is as large as the pictures, or as large as `work` (what the taskbar leaves of the screen) has
/// room for: in the middle. `frame`: what its edges and its title take.
fn place(picture: [i32; 2], work: &RECT, frame: [i32; 2]) -> RECT {
    let room = size(work);
    let inside = within(picture, [room[0] - frame[0], room[1] - frame[1]]);
    let [w, h] = [inside[0] + frame[0], inside[1] + frame[1]];
    let (left, top) = (work.left + (room[0] - w) / 2, work.top + (room[1] - h) / 2);
    RECT { left, top, right: left + w, bottom: top + h }
}

/// Fits the picture inside a fullscreen window. Windows uses this rectangle both to present and to locate client mouse input.
fn fullscreen_client(outer: &RECT, [w, h]: [i32; 2]) -> RECT {
    let [across, down] = size(outer);
    if w <= 0 || h <= 0 || across <= 0 || down <= 0 {
        return *outer;
    }
    let [w, h, across, down] = [w, h, across, down].map(i64::from);
    let [width, height] = if across * h > down * w {
        [(down * w + h / 2) / h, down]
    } else {
        [across, (across * h + w / 2) / w]
    }
    .map(|n| n.max(1) as i32);
    // Bars of one hundredth or less (1366x768) are not worth a picture that covers less than its screen.
    if (across as i32 - width) * 100 <= across as i32 && (down as i32 - height) * 100 <= down as i32 {
        return *outer;
    }
    let left = outer.left + (across as i32 - width) / 2;
    let top = outer.top + (down as i32 - height) / 2;
    RECT { left, top, right: left + width, bottom: top + height }
}

/// Paints just the bars outside the client area.
fn paint_bars(window: HWND) {
    let (mut outer, mut client, mut origin) = (RECT::default(), RECT::default(), POINT::default());
    // SAFETY: geometry and a DC for the current window. The DC is released before returning.
    unsafe {
        if GetWindowRect(window, &mut outer) == 0 || GetClientRect(window, &mut client) == 0
            || size(&outer) == size(&client) || ClientToScreen(window, &mut origin) == 0
        {
            return;
        }
        let dc = GetWindowDC(window);
        if dc.is_null() {
            return;
        }
        let (x, y) = (origin.x - outer.left, origin.y - outer.top);
        if ExcludeClipRect(dc, x, y, x + client.right, y + client.bottom) != 0 {
            let [right, bottom] = size(&outer);
            let bounds = RECT { left: 0, top: 0, right, bottom };
            FillRect(dc, &bounds, GetStockObject(BLACK_BRUSH));
        }
        ReleaseDC(window, dc);
    }
}

fn refit(window: HWND) {
    // SAFETY: the game's window, on its own thread. Only the client area needs to be recalculated.
    unsafe {
        SetWindowPos(window, std::ptr::null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    }
}

fn fullscreen_area(outer: &RECT, picture: [i32; 2], stretch: bool) -> RECT {
    if stretch { *outer } else { fullscreen_client(outer, picture) }
}

fn fullscreen_frame(window: HWND, message: u32, lparam: LPARAM, picture: [i32; 2]) -> Option<LRESULT> {
    match message {
        WM_NCCALCSIZE if lparam != 0 => {
            // SAFETY: Windows supplies a RECT, or NCCALCSIZE_PARAMS with the proposed RECT first.
            let area = unsafe { &mut *(lparam as *mut RECT) };
            *area = fullscreen_area(area, picture, crate::ultrawide::stretch());
            Some(0)
        }
        WM_NCPAINT => {
            paint_bars(window);
            Some(0)
        }
        WM_NCACTIVATE => Some(1),
        _ => None,
    }
}

/// A screen: all of it, and what the taskbar leaves of it.
fn screen(of: HWND, otherwise: u32) -> (HMONITOR, RECT, RECT) {
    // SAFETY: plain questions; the answer goes into a structure that says its size.
    unsafe {
        let monitor = MonitorFromWindow(of, otherwise);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(monitor, &mut info);
        (monitor, info.rcMonitor, info.rcWork)
    }
}

/// The same device name as DXGI gives its output.
pub(crate) fn display_name(window: usize) -> Option<[u16; 32]> {
    // SAFETY: Windows identifies the monitor nearest this window.
    monitor_name(unsafe { MonitorFromWindow(window as HWND, MONITOR_DEFAULTTONEAREST) })
}

fn monitor_name(monitor: HMONITOR) -> Option<[u16; 32]> {
    // SAFETY: a query into a structure that says its size.
    unsafe {
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        (GetMonitorInfoW(monitor, (&raw mut info).cast()) != 0).then_some(info.szDevice)
    }
}

/// What a screen shows now, if Windows knows.
fn mode_of(monitor: HMONITOR) -> Option<DEVMODEW> {
    device_mode(&monitor_name(monitor)?)
}

fn device_mode(device: &[u16; 32]) -> Option<DEVMODEW> {
    let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
    // SAFETY: the device name is NUL terminated and the buffer declares its size.
    (unsafe { EnumDisplaySettingsW(device.as_ptr(), ENUM_CURRENT_SETTINGS, &mut mode) } != 0).then_some(mode)
}

fn device_name(name: &str) -> Option<[u16; 32]> {
    let mut device = [0; 32];
    for (i, unit) in name.encode_utf16().enumerate() {
        if unit == 0 {
            return None;
        }
        *device.get_mut(i)? = unit;
    }
    (device[0] != 0 && device[31] == 0).then_some(device)
}

fn opening_device(selected: Option<&str>, primary: impl FnOnce() -> Option<[u16; 32]>) -> Option<[u16; 32]> {
    selected.and_then(device_name).or_else(primary)
}

pub(crate) fn first_display() -> Option<[u16; 32]> {
    opening_device(windowplace::target().as_ref().map(|t| t.device.as_str()), || {
        monitor_name(screen(std::ptr::null_mut(), MONITOR_DEFAULTTOPRIMARY).0)
    })
}

/// How many pictures a second a screen shows, if Windows knows.
fn refresh_of(monitor: HMONITOR) -> Option<u32> {
    // (0 and 1 are Windows' names for whatever the screen likes.)
    mode_of(monitor).map(|mode| mode.dmDisplayFrequency).filter(|&hz| hz > 1)
}

/// The size of the opening display in physical pixels, whatever Windows enlarges.
pub(crate) fn first_screen() -> Option<(u32, u32)> {
    if let Some(target) = windowplace::target() {
        return Some(target.size);
    }
    let mode = mode_of(screen(std::ptr::null_mut(), MONITOR_DEFAULTTOPRIMARY).0)?;
    Some((mode.dmPelsWidth, mode.dmPelsHeight)).filter(|&(w, h)| w > 0 && h > 0)
}

/// Looks whether it is on another screen than before; `anew`: the screens themselves have changed.
fn look_at_screen(window: HWND, anew: bool) {
    // SAFETY: a plain question.
    let monitor = unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) };
    if SHOWN_ON.swap(monitor as isize, AcqRel) == monitor as isize && !anew {
        return;
    }
    crate::render::hdr::changed();
    let hz = refresh_of(monitor).unwrap_or(0);
    // (As it comes, it is on the screen the settings were told of before.)
    if REFRESH.swap(hz, AcqRel) != hz && ours().is_some() {
        crate::settings::screen_changed();
    }
}

fn picture() -> [i32; 2] {
    let packed = PICTURE.load(Acquire);
    [(packed >> 32) as i32, packed as u32 as i32]
}

fn frame_size() -> [i32; 2] {
    let mut frame = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: a plain question.
    unsafe { AdjustWindowRectEx(&mut frame, ORDINARY, 0, 0) };
    size(&frame)
}

fn ordinary_place(of: HWND) -> RECT {
    place(picture(), &screen(of, MONITOR_DEFAULTTOPRIMARY).2, frame_size())
}

/// A borderless window covers the same display as its restored frame. Keep the frame for Alt+Enter.
fn restored_place(
    whole: bool,
    (left, top, w, h): (i32, i32, i32, i32),
    monitor: impl FnOnce(&RECT) -> Option<RECT>,
) -> Option<(RECT, Option<RECT>)> {
    let rect = RECT { left, top, right: left.checked_add(w)?, bottom: top.checked_add(h)? };
    if whole { Some((monitor(&rect)?, Some(rect))) } else { Some((rect, None)) }
}

fn initial_place(whole: bool, width: i32, height: i32) -> RECT {
    let [fw, fh] = frame_size();
    let restored = windowplace::restore_own(width, height, (fw, fh));
    let monitor = |rect: &RECT| {
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        // SAFETY: the restored rectangle uses the window thread's coordinates. The buffer declares its size.
        (unsafe { GetMonitorInfoW(MonitorFromRect(rect, MONITOR_DEFAULTTONULL), &mut info) } != 0).then_some(info.rcMonitor)
    };
    if let Some((at, before)) = restored.and_then(|rect| restored_place(whole, rect, monitor)) {
        *lock(&BEFORE) = before;
        return at;
    }
    *lock(&BEFORE) = None;
    let (_, screen, work) = screen(std::ptr::null_mut(), MONITOR_DEFAULTTOPRIMARY);
    if whole { screen } else { place([width, height], &work, [fw, fh]) }
}

fn move_to(window: HWND, r: &RECT, more: SET_WINDOW_POS_FLAGS) {
    let [w, h] = size(r);
    // SAFETY: the game's window, on its thread or asked of it.
    unsafe { SetWindowPos(window, std::ptr::null_mut(), r.left, r.top, w, h, SWP_NOZORDER | SWP_NOOWNERZORDER | more) };
}

/// The screen it is on, and where that lies.
fn its_screen(window: HWND) -> (isize, [i32; 4]) {
    let (monitor, r, _) = screen(window, MONITOR_DEFAULTTONEAREST);
    (monitor as isize, [r.left, r.top, r.right, r.bottom])
}

/// Lets it cover the screen it is on.
fn cover(window: HWND, more: SET_WINDOW_POS_FLAGS) {
    let on = its_screen(window);
    // (Before it moves: that brings messages which ask for it.)
    *lock(&SCREEN) = on;
    let [left, top, right, bottom] = on.1;
    move_to(window, &RECT { left, top, right, bottom }, more);
}

/// (Nothing can be done about where it stands then: Windows brings it back as it was.)
fn is_small(window: HWND) -> bool {
    // SAFETY: a plain question.
    unsafe { IsIconic(window) != 0 }
}

/// Whether some of a place is on a screen there is.
fn on_a_screen(r: &RECT) -> bool {
    // SAFETY: a plain question.
    unsafe { !MonitorFromRect(r, MONITOR_DEFAULTTONULL).is_null() }
}

/// From the one way to the other. On the window's thread.
fn change(window: HWND, whole: bool) {
    windowplace::placing(windows::Win32::Foundation::HWND(window), |_| switch(window, whole), |_| WHOLE.load(Acquire));
}

fn switch(window: HWND, whole: bool) {
    let style = |style: u32| {
        // SAFETY: the game's window, on its own thread.
        unsafe { SetWindowLongPtrA(window, GWL_STYLE, (style | WS_VISIBLE) as isize) };
    };
    WHOLE.store(whole, Release);
    if whole {
        let mut now = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        // SAFETY: as above.
        let known = unsafe { IsZoomed(window) == 0 && IsIconic(window) == 0 && GetWindowRect(window, &mut now) != 0 };
        *lock(&BEFORE) = known.then_some(now);
        style(BARE);
        cover(window, SWP_FRAMECHANGED);
    } else {
        // (The screen it was on may have gone since.)
        let before = lock(&BEFORE).take().filter(on_a_screen);
        style(ORDINARY);
        move_to(window, &before.unwrap_or_else(|| ordinary_place(window)), SWP_FRAMECHANGED);
    }
    tracing::info!("window: {}", if whole { "it covers its screen" } else { "an ordinary one" });
}

// ---- What the engine calls ---------------------------------------------------------------------------------------------------------------

/// The game and the preparation window take keys without text composition.
/// Detach only the new window. Its thread still owns the default input context.
pub(crate) fn disable_ime(window: HWND) {
    #[link(name = "imm32")]
    unsafe extern "system" {
        fn ImmAssociateContext(window: HWND, context: *mut c_void) -> *mut c_void;
    }
    detach_context(window, |window, context| {
        // SAFETY: the calling thread just created this window. The null context detaches it.
        unsafe { ImmAssociateContext(window, context) };
    });
}

fn detach_context(window: HWND, associate: impl FnOnce(HWND, *mut c_void)) {
    if !window.is_null() {
        associate(window, std::ptr::null_mut());
    }
}

/// The program's own icon ([`super::program`]); none in a program without one.
pub(crate) fn icon() -> HICON {
    // SAFETY: the process's program, and the number of its icon.
    unsafe { LoadIconW(windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null()), std::ptr::without_provenance(1)) }
}

/// The engine asks for a window as large as its pictures. (The name it gives is the one the game had while it was made.)
extern "system" fn create(
    more: u32,
    class: *const u8,
    _name: *const u8,
    _style: u32,
    _x: i32,
    _y: i32,
    width: i32,
    height: i32,
    _parent: HWND,
    _menu: HMENU,
    instance: *mut c_void,
    _own: *const c_void,
) -> HWND {
    PICTURE.store(u64::from(width as u32) << 32 | u64::from(height as u32), Release);
    let whole = BEGINS_WHOLE.load(Acquire);
    let at = initial_place(whole, width, height);
    let [w, h] = size(&at);
    let style = if whole { BARE } else { ORDINARY };
    let none = std::ptr::null_mut();
    // SAFETY: the engine's class; a window of the thread that asks for it.
    let window = unsafe { CreateWindowExA(more, class, c"Flint".as_ptr().cast(), style, at.left, at.top, w, h, none, none, instance, std::ptr::null()) };
    disable_ime(window);
    if !window.is_null() {
        WHOLE.store(whole, Release);
        *lock(&SCREEN) = its_screen(window);
        // (Before anybody can ask for it.)
        look_at_screen(window, true);
        WINDOW.store(window as isize, Release);
        windowplace::begin(windows::Win32::Foundation::HWND(window), whole);
        if whole {
            refit(window);
        }
        let icon = icon();
        if !icon.is_null() {
            for which in [ICON_BIG, ICON_SMALL] {
                // SAFETY: a window of this thread, and an icon that stays as long as the program.
                unsafe { SendMessageW(window, WM_SETICON, which as WPARAM, icon as LPARAM) };
            }
        }
        tracing::info!("window: {w}x{h} at {},{} for pictures of {width}x{height}; {}", at.left, at.top, if whole { "it covers its screen" } else { "an ordinary one" });
    }
    window
}

/// (It is shown, and comes to the front, however the engine wishes to show it.)
extern "system" fn show(window: HWND, _how: i32) -> i32 {
    // SAFETY: the engine's window.
    unsafe {
        let was = ShowWindow(window, SW_SHOW);
        SetForegroundWindow(window);
        crate::panels::waiting::over();
        was
    }
}

/// All messages for windows of the engine's.
extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let answer = if ours() == Some(window) { looked_at(window, message, wparam, lparam) } else { None };
    // SAFETY: as Windows gave them.
    answer.unwrap_or_else(|| unsafe { DefWindowProcA(window, message, wparam, lparam) })
}

/// What a message asks for that Windows would not do, or not so.
#[derive(Debug, PartialEq)]
enum Wish {
    End,
    /// Alt+Enter, and what else comes of that key while it is down.
    Change,
    /// It would do harm: Alt or F10 alone, or a click on the title's right or left end, opens a menu and holds the thread until something closes it. The
    /// engine takes a thread that is held for half a minute for a dead one ([`GOES_ON`]).
    Nothing,
}

/// In what comes with a key: it was down already.
const STILL_DOWN: isize = 1 << 30;
/// The name of a timer.
const HELD: usize = 0x850;

fn wish(message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<Wish> {
    const ALT: isize = 1 << 29;
    const ENTER: usize = 13;
    const SC_SCREENSAVE: u32 = 0xF140;
    /// (Windows' own name for what a click on the taskbar asks for.)
    const WM_POPUPSYSTEMMENU: u32 = 0x0313;
    match message {
        WM_CLOSE | WM_DESTROY => Some(Wish::End),
        WM_SYSCOMMAND => match (wparam & 0xFFF0) as u32 {
            SC_CLOSE => Some(Wish::End),
            SC_KEYMENU | SC_MOUSEMENU | SC_SCREENSAVE | SC_MONITORPOWER => Some(Wish::Nothing),
            _ => None,
        },
        // (Two clicks on the icon close a window; one opens that menu.)
        WM_NCLBUTTONDOWN if wparam as u32 == HTSYSMENU => Some(Wish::Nothing),
        WM_NCRBUTTONDOWN | WM_NCRBUTTONUP | WM_POPUPSYSTEMMENU => Some(Wish::Nothing),
        WM_SYSKEYDOWN if wparam == ENTER && lparam & (ALT | STILL_DOWN) == ALT => Some(Wish::Change),
        WM_SYSKEYDOWN | WM_SYSCHAR if wparam == ENTER && lparam & ALT != 0 => Some(Wish::Nothing),
        _ => None,
    }
}

fn looked_at(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    windowplace::message(windows::Win32::Foundation::HWND(window), message, |_| WHOLE.load(Acquire));
    match wish(message, wparam, lparam) {
        Some(Wish::End) => {
            super::ending::end("the window was closed");
            return Some(0);
        }
        Some(Wish::Change) => {
            change(window, !WHOLE.load(Acquire));
            return Some(0);
        }
        Some(Wish::Nothing) => return Some(0),
        None => {}
    }
    if message == COVERS {
        let whole = BEGINS_WHOLE.load(Acquire);
        if whole != WHOLE.load(Acquire) {
            change(window, whole);
        }
        return Some(0);
    }
    let whole = WHOLE.load(Acquire);
    if message == REFIT {
        if whole && !is_small(window) {
            refit(window);
        }
        return Some(0);
    }
    if whole && let Some(answer) = fullscreen_frame(window, message, lparam, picture()) {
        return Some(answer);
    }
    if crate::panels::open() {
        match message {
            WM_KILLFOCUS | WM_CANCELMODE => crate::panels::suspend(),
            WM_SETCURSOR if (lparam & 0xffff) as u32 == HTCLIENT => {
                // SAFETY: shared system cursor, on the thread owning the client area.
                unsafe { SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_ARROW)) };
                return Some(1);
            }
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_MOUSEWHEEL
                if !hustler_input::mnk::capturing_rebind() => {
                crate::panels::pointer::window_message(window, message, wparam, lparam);
                return Some(0);
            }
            _ => {}
        }
    }
    if crate::panels::message(message, wparam, lparam) {
        return Some(0);
    }
    if message == WM_KEYDOWN && wparam != 0 && wparam == usize::from(hustler_input::mnk::first_person_key()) && lparam & STILL_DOWN == 0 {
        crate::settings::change_first_person();
    }
    if let Some(answer) = MESSAGES.get().and_then(|messages| messages(window, message, wparam, lparam)) {
        return Some(answer);
    }
    if matches!(message, WM_DISPLAYCHANGE | WM_WINDOWPOSCHANGED) && !is_small(window) {
        look_at_screen(window, message == WM_DISPLAYCHANGE);
    }
    match message {
        // (The client area is painted anew with every frame.)
        WM_ERASEBKGND => return Some(1),
        WM_DISPLAYCHANGE | WM_DPICHANGED if whole && !is_small(window) => cover(window, SWP_NOACTIVATE),
        // SAFETY: Windows sends the place it proposes along.
        WM_DPICHANGED if !whole && lparam != 0 => move_to(window, unsafe { &*(lparam as *const RECT) }, SWP_NOACTIVATE),
        // Somebody moved it to another screen; or it comes back, and its screen is as large as that no longer.
        WM_WINDOWPOSCHANGED if whole && !is_small(window) => {
            let before = *lock(&SCREEN);
            if its_screen(window) != before {
                cover(window, SWP_NOACTIVATE);
            }
        }
        // Windows holds this thread for as long as somebody moves an ordinary window or pulls at its edge. Meanwhile it says that it goes on.
        // SAFETY: plain calls for the game's window, on its own thread.
        WM_ENTERSIZEMOVE => _ = unsafe { SetTimer(window, HELD, 1000, None) },
        // SAFETY: as above.
        WM_EXITSIZEMOVE => _ = unsafe { KillTimer(window, HELD) },
        WM_TIMER if wparam == HELD => {
            goes_on();
            return Some(0);
        }
        _ => {}
    }
    None
}

// ---- What the renderer asks --------------------------------------------------------------------------------------------------------------

/// The game's window, if there is one yet.
pub(crate) fn handle() -> Option<usize> {
    ours().map(|window| window as usize)
}

pub(crate) fn lives(window: usize) -> bool {
    // SAFETY: Windows takes any number for a window.
    unsafe { IsWindow(window as HWND) != 0 }
}

/// A minimized window can keep its old client rectangle. Neither that
/// rectangle nor a temporarily empty client can show interpolated pictures.
pub(crate) fn drawable(window: usize) -> bool {
    let window = window as HWND;
    let mut client = RECT::default();
    // SAFETY: Windows checks the handle and writes into our rectangle.
    !is_small(window) && unsafe { GetClientRect(window, &mut client) != 0 } && size(&client).into_iter().all(|n| n > 0)
}

/// It shows pictures of this size from here on.
pub(crate) fn shows(window: usize, [width, height]: [u32; 2]) {
    if handle() != Some(window) {
        return;
    }
    let size = u64::from(width) << 32 | u64::from(height);
    if PICTURE.swap(size, AcqRel) != size && WHOLE.load(Acquire) {
        // SAFETY: an asynchronous message without borrowed data for the game's window.
        unsafe { PostMessageA(window as HWND, REFIT, 0, 0) };
    }
}

/// How many pictures a second the screen it is on shows; before there is a window, the one it will be on.
pub(crate) fn refresh() -> Option<u32> {
    match ours() {
        Some(_) => Some(REFRESH.load(Acquire)).filter(|&hz| hz > 0),
        None => first_display()
            .and_then(|name| device_mode(&name))
            .map(|mode| mode.dmDisplayFrequency)
            .filter(|&hz| hz > 1)
            .or_else(|| refresh_of(screen(std::ptr::null_mut(), MONITOR_DEFAULTTOPRIMARY).0)),
    }
}

/// Whether pictures of this size are larger than its screen. (Windows then has to make them smaller itself.)
pub(crate) fn larger_than_screen([width, height]: [u32; 2]) -> bool {
    let Some(window) = ours() else { return false };
    let [w, h] = size(&screen(window, MONITOR_DEFAULTTONEAREST).1).map(|n| n.max(0) as u32);
    w > 0 && h > 0 && (width > w || height > h)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }

    #[test]
    fn opening_falls_back_to_the_primary_device_before_hdr_detection() {
        let primary = device_name("A");
        assert_eq!(opening_device(None, || primary), primary);
        assert_eq!(opening_device(Some("B"), || primary), device_name("B"));
        assert!(opening_device(None, || None).is_none());
    }

    #[test]
    fn opening_uses_a_terminated_device_name() {
        let name = r"\\.\DISPLAY2";
        let device = device_name(name).unwrap();
        assert_eq!(String::from_utf16(&device[..name.len()]).unwrap(), name);
        assert_eq!(device[name.len()], 0);
        assert!(device_name("").is_none() && device_name("a\0b").is_none());
        assert!(device_name(&"x".repeat(31)).is_some() && device_name(&"x".repeat(32)).is_none());
    }

    #[test]
    fn opening_on_another_monitor_keeps_the_frame_for_alt_enter() {
        let bounds = |r: RECT| [r.left, r.top, r.right, r.bottom];
        for left in [-3840, -1920, 0, 1920, 3840] {
            for top in [-1080, 0, 1080] {
                let display = rect(left, top, left + 1920, top + 1080);
                let saved = (left + 26, top + 41, 1280, 720);
                let frame = [left + 26, top + 41, left + 1306, top + 761];
                let (at, before) = restored_place(false, saved, |_| None).unwrap();
                assert_eq!(bounds(at), frame);
                assert!(before.is_none());
                let (at, before) = restored_place(true, saved, |r| (bounds(*r) == frame).then_some(display)).unwrap();
                assert_eq!(bounds(at), bounds(display));
                assert_eq!(bounds(before.unwrap()), frame);
                assert!(restored_place(true, saved, |_| None).is_none());
            }
        }
    }

    #[test]
    fn an_ordinary_window_has_room_for_the_picture_or_for_as_much_as_there_is() {
        assert_eq!(within([1280, 720], [2560, 1440]), [1280, 720]);
        assert_eq!(within([3840, 2160], [2560, 1400]), [2488, 1400]);
        assert_eq!(within([3840, 2160], [1000, 1400]), [1000, 562]);
        assert_eq!(within([0, 0], [100, 100]), [0, 0]);
        let at = |r: RECT| [r.left, r.top, r.right, r.bottom];
        // In the middle of what the taskbar leaves; the frame comes on top of the picture.
        assert_eq!(at(place([1280, 720], &rect(0, 0, 2560, 1400), [16, 40])), [632, 320, 1928, 1080]);
        // As large as the screen: smaller, with its shape kept.
        assert_eq!(at(place([2560, 1440], &rect(100, 0, 2660, 1400), [16, 40])), [163, 0, 2596, 1400]);
    }

    #[test]
    fn fullscreen_fits_the_picture_to_the_monitor() {
        let of = |outer, picture| {
            let client = fullscreen_client(&outer, picture);
            [client.left, client.top, client.right, client.bottom]
        };
        let picture = [2560, 1440];
        assert_eq!(of(rect(0, 0, 2560, 1440), picture), [0, 0, 2560, 1440]);
        assert_eq!(of(rect(0, 0, 3440, 1440), picture), [440, 0, 3000, 1440]);
        assert_eq!(of(rect(-5120, 0, 0, 1440), picture), [-3840, 0, -1280, 1440]);
        assert_eq!(of(rect(0, 0, 2560, 1600), picture), [0, 80, 2560, 1520]);
        assert_eq!(of(rect(0, 0, 3440, 1440), [1280, 720]), [440, 0, 3000, 1440]);
        assert_eq!(of(rect(0, 0, 1920, 1080), picture), [0, 0, 1920, 1080]);
        assert_eq!(of(rect(0, 0, 1366, 768), picture), [0, 0, 1366, 768]);
        assert_eq!(of(rect(0, 0, 3440, 1440), [0, 0]), [0, 0, 3440, 1440]);
    }

    #[test]
    fn matching_presets_use_the_entire_client_including_wide_monitors() {
        use larp_game::settings::{RESOLUTIONS, size_of};
        for preset in RESOLUTIONS {
            let (width, height) = size_of(preset.value);
            let (w, h) = (width as i32, height as i32);
            let screen = rect(-w, 0, 0, h);
            let client = fullscreen_client(&screen, [w, h]);
            assert_eq!([client.left, client.top, client.right, client.bottom], [-w, 0, 0, h], "{}", preset.text);
        }
        let wide = fullscreen_client(&rect(0, 0, 5120, 1440), [3840, 1080]);
        assert_eq!(size(&wide), [5120, 1440]);
        let normal = fullscreen_client(&rect(0, 0, 1920, 1080), [5120, 1440]);
        assert_eq!([normal.left, normal.top, normal.right, normal.bottom], [0, 270, 1920, 810]);
    }

    #[test]
    fn only_explicit_stretch_fills_a_different_shape() {
        let monitor = rect(-1920, 0, 0, 1080);
        let bounds = |stretch| {
            let area = fullscreen_area(&monitor, [5120, 1440], stretch);
            [area.left, area.top, area.right, area.bottom]
        };
        assert_eq!(bounds(false), [-1920, 270, 0, 810]);
        assert_eq!(bounds(true), [-1920, 0, 0, 1080]);
    }

    #[test]
    fn interpolation_requires_a_nonempty_unminimized_client() {
        use windows_sys::w;
        for (style, width, height, expected) in [
            (WS_POPUP, 640, 480, true),
            (WS_POPUP, 0, 480, false),
            (WS_POPUP, 640, 0, false),
            (WS_POPUP | WS_MINIMIZE, 640, 480, false),
        ] {
            // SAFETY: a hidden system control created and destroyed on this thread.
            let drawable_now = unsafe {
                let null = std::ptr::null_mut();
                let window = CreateWindowExW(0, w!("STATIC"), w!(""), style, 0, 0, width, height, null, null, null, null);
                assert!(!window.is_null());
                let result = drawable(window as usize);
                DestroyWindow(window);
                result
            };
            assert_eq!(drawable_now, expected, "style {style:x}, {width} by {height}");
        }
    }

    #[test]
    fn windows_maps_the_cursor_to_the_fitted_client_area() {
        use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows_sys::w;

        extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
            fullscreen_frame(window, message, lparam, [2560, 1440])
                // SAFETY: the original message for this test window.
                .unwrap_or_else(|| unsafe { DefWindowProcW(window, message, wparam, lparam) })
        }

        // SAFETY: a private class and a hidden test window on this thread, destroyed before the class is unregistered.
        let (measured, cursor) = unsafe {
            let class = w!("hustler-fullscreen-client-test");
            let instance = GetModuleHandleW(std::ptr::null());
            let registered = RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(procedure), hInstance: instance, lpszClassName: class, ..Default::default() });
            assert_ne!(registered, 0);
            let window = CreateWindowExW(0, class, w!(""), BARE, 0, 0, 3440, 1440, std::ptr::null_mut(), std::ptr::null_mut(), instance, std::ptr::null());
            assert!(!window.is_null());
            let mut client = RECT::default();
            let measured = (GetClientRect(window, &mut client), size(&client));
            let cursor = [0, 440, 1720, 3000].map(|x| {
                let mut at = POINT { x, y: 720 };
                (ScreenToClient(window, &mut at), [at.x, at.y])
            });
            DestroyWindow(window);
            UnregisterClassW(class, instance);
            (measured, cursor)
        };
        assert_eq!(measured, (1, [2560, 1440]));
        assert_eq!(cursor, [(1, [-440, 720]), (1, [0, 720]), (1, [1280, 720]), (1, [2560, 720])]);
    }

    #[test]
    fn a_screen_says_how_many_pictures_a_second_it_shows() {
        // (Which number that is, is the PC's; a screen that does not say it, or none, is nothing to count on.)
        assert!(refresh().is_none_or(|hz| (2..=1000).contains(&hz)), "{:?}", refresh());
        assert_eq!(refresh_of(std::ptr::null_mut()), None);
    }

    #[test]
    fn a_place_no_screen_shows_is_none_to_go_back_to() {
        let all = screen(std::ptr::null_mut(), MONITOR_DEFAULTTOPRIMARY).1;
        assert!(on_a_screen(&rect(all.left + 10, all.top + 10, all.left + 700, all.top + 500)));
        assert!(!on_a_screen(&rect(-30_000, -30_000, -29_000, -29_500)));
    }

    #[test]
    fn keyboard_windows_detach_only_their_own_input_context() {
        detach_context(std::ptr::null_mut(), |_, _| panic!("creation failed"));
        let mut token = 0u32;
        let window = (&raw mut token).cast();
        let mut called = None;
        detach_context(window, |target, context| called = Some((target, context)));
        assert_eq!(called, Some((window, std::ptr::null_mut())));
    }

    #[test]
    fn messages_are_told_apart() {
        const ALT: isize = 1 << 29;
        let of = |message, wparam: u32, lparam| wish(message, wparam as usize, lparam);
        assert_eq!(of(WM_CLOSE, 0, 0), Some(Wish::End));
        assert_eq!(of(WM_DESTROY, 0, 0), Some(Wish::End));
        // (Windows uses the lowest four bits itself.)
        assert_eq!(of(WM_SYSCOMMAND, SC_CLOSE | 3, 0), Some(Wish::End));
        assert_eq!(of(WM_SYSCOMMAND, SC_KEYMENU, 0), Some(Wish::Nothing));
        assert_eq!(of(WM_SYSCOMMAND, SC_MINIMIZE, 0), None);
        // What holds the thread until a key or a click ends it.
        assert_eq!(of(WM_SYSCOMMAND, SC_MOUSEMENU | 3, 0), Some(Wish::Nothing));
        assert_eq!((of(WM_NCRBUTTONUP, HTCAPTION, 0), of(WM_NCLBUTTONDOWN, HTSYSMENU, 0)), (Some(Wish::Nothing), Some(Wish::Nothing)));
        assert_eq!((of(WM_NCLBUTTONDOWN, HTCAPTION, 0), of(WM_NCLBUTTONDOWN, HTCLOSE, 0)), (None, None));
        assert_eq!(of(WM_SYSKEYDOWN, 13, ALT), Some(Wish::Change));
        assert_eq!(of(WM_SYSKEYDOWN, 13, ALT | 1 << 30), Some(Wish::Nothing));
        assert_eq!(of(WM_SYSCHAR, 13, ALT), Some(Wish::Nothing));
        assert_eq!(of(WM_SYSKEYDOWN, 13, 0), None);
        assert_eq!(of(WM_KEYDOWN, 13, ALT), None);
    }
}
