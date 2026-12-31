// VODKA Continued, 2026-12-29. Keep preparation keys out of IME composition (rodziggy, 9c233531).
// VODKA Continued, 2026-12-28. Adapt skuzadev's background worker limits and feedback (3b8f25be, 47fa12ac).
// VODKA Continued, 2026-12-28. Show skuzadev's worker limit warning (47fa12ac) during Native preparation.
// VODKA Continued, 2026-12-28. Adapt skuzadev's cache check and preparation stages (2c71b272, 47fa12ac).
// VODKA Continued, 2026-12-27. Use ClemEsBot1's shared overlay widgets (6ada08ad) during Native startup.
//! What the player sees while something takes minutes before the game's own window is there (docs/PC_RENDER.md, "Pipelines before play"): what is being
//! done, how far it is, how long that takes, and a button to go on without waiting.
//!
//! It is a small window of its own, painted like a panel and with a thread of its own, so that it answers while the rest works. It stays until the
//! game's window is in front. If it went before that, Windows would hand the foreground to another program, and the game would begin behind that one.
use crate::render::pipelines::Pressure;
use std::ptr::{null, null_mut};
use std::sync::atomic::Ordering::{Acquire, Release};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU8};
use std::sync::mpsc::channel;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, ScreenToClient,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_RETURN, VK_SPACE};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use larp_overlay::{Point, Rect, Size, Theme, widgets};
use larp_overlay::text::{self, Face, TextStyle};
use super::paint::Canvas;

/// What the player wants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Wish {
    Wait,
    /// To play now.
    GoOn,
    /// Not to play at all: the window was closed.
    End,
}

/// Keep startup separate from a completed meter. The player may have
/// chosen Play now before the worker reached the end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Stage {
    First,
    Checking(u64, Option<Pressure>),
    Preparing { part: f32, left: Option<Duration>, pressure: Option<Pressure> },
    Finishing,
    Starting,
}

impl Stage {
    fn eta(self) -> Option<Duration> {
        if let Self::Preparing { left, .. } = self { left } else { None }
    }

    fn update(self, next: Stage, elapsed: Option<Duration>) -> Self {
        match (self, next) {
            (Self::Starting, _) => Self::Starting,
            (Self::Preparing { left: Some(left), .. }, Self::Preparing { part, pressure, .. })
                if elapsed.is_some_and(|d| d < Duration::from_secs(3)) =>
            {
                Self::Preparing { part, left: Some(left), pressure }
            }
            _ => next,
        }
    }
}

/// What the pointer can be over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum Spot {
    None,
    Button,
    Close,
}

static WINDOW: AtomicIsize = AtomicIsize::new(0);
static WISH: AtomicU8 = AtomicU8::new(Wish::Wait as u8);
/// What stands there, and since when it says how long it takes.
static NOW: Mutex<(Stage, Option<Instant>)> = Mutex::new((Stage::Checking(0, None), None));
static OVER: AtomicU8 = AtomicU8::new(Spot::None as u8);
static DOWN: AtomicU8 = AtomicU8::new(Spot::None as u8);
/// It is to be painted anew, and has been told so.
static STALE: AtomicBool = AtomicBool::new(false);

/// Messages of ours: something in it is new; it is not needed any more.
const NEW: u32 = WM_APP + 1;
const GOES: u32 = WM_APP + 2;
/// Windows': the pointer went.
const WM_MOUSELEAVE: u32 = 0x02A3;

fn now() -> MutexGuard<'static, (Stage, Option<Instant>)> {
    NOW.lock().unwrap_or_else(PoisonError::into_inner)
}

// ---- What others say to it ---------------------------------------------------------------------------------------------------------------

/// Shows it. Whether it is there: without it all goes on the same, only nobody sees it.
pub(crate) fn open() -> bool {
    opens(Stage::Checking(0, None))
}

/// The same, to say what a first start is like. [`Wish::GoOn`]: it may begin.
pub(crate) fn open_first() -> bool {
    opens(Stage::First)
}

fn opens(initial: Stage) -> bool {
    *now() = (initial, None);
    OVER.store(Spot::None as u8, Release);
    DOWN.store(Spot::None as u8, Release);
    WISH.store(Wish::Wait as u8, Release);
    let (tell, there) = channel();
    let lives = move || {
        let window = make(show);
        let _ = tell.send(window.is_some());
        if window.is_some() {
            // SAFETY: messages for this thread's window, with room for one.
            unsafe {
                let mut message: MSG = std::mem::zeroed();
                while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
        }
    };
    std::thread::Builder::new().name("pc-waiting".into()).spawn(lives).is_ok() && there.recv() == Ok(true)
}

/// Refresh a changing stage immediately and let the ETA settle for three seconds.
pub(crate) fn at(stage: Stage) {
    let mut n = now();
    let (was, since) = *n;
    let is = was.update(stage, since.map(|s| s.elapsed()));
    if is != was {
        *n = (is, if is.eta() == was.eta() { since } else { is.eta().map(|_| Instant::now()) });
        drop(n);
        anew();
    }
}

pub(crate) fn wish() -> Wish {
    match WISH.load(Acquire) {
        1 => Wish::GoOn,
        2 => Wish::End,
        _ => Wish::Wait,
    }
}

/// There is nothing to wait for any more but the game's own window.
pub(crate) fn begins() {
    at(Stage::Starting);
}

/// The game's window is in front.
pub(crate) fn over() {
    post(GOES);
}

fn post(message: u32) {
    let window = WINDOW.load(Acquire);
    if window != 0 {
        // SAFETY: a message with nothing in it, for a window of ours. (If that has gone, Windows says no.)
        unsafe { PostMessageW(window as HWND, message, 0, 0) };
    }
}

fn anew() {
    if !STALE.swap(true, Release) {
        post(NEW);
    }
}

// ---- What stands in it -------------------------------------------------------------------------------------------------------------------

/// Its size, in the height of its text; how far everything is from its edges; and where one can press.
const SIZE_OF: [f32; 2] = [36.0, 16.4];
const MARGIN: f32 = 2.2;
const BUTTON: [[f32; 2]; 2] = [[MARGIN, 12.2], [8.6, 2.5]];
const CLOSE: [[f32; 2]; 2] = [[SIZE_OF[0] - 3.4, 0.6], [2.8, 2.2]];

/// The height of its text on a screen that shows everything as large as it is.
const EM: f32 = 16.0;

/// Native can also offer to start before the work is finished.
struct Prompt {
    title: &'static str,
    detail: &'static str,
    progress: Option<f32>,
    warning: Option<String>,
    status: String,
    eta: String,
    action: Option<(&'static str, &'static str)>,
}

fn page(stage: Stage) -> Prompt {
    let play = Some(("Play now", "New areas may stutter. The rest of the shaders will be prepared next time."));
    match stage {
        Stage::First => Prompt {
            title: "Before you play for the first time",
            detail: "The game opens once to find the shaders it needs. Start the story from the menu. When the world starts to load, the game closes by itself.",
            progress: None,
            warning: None,
            status: "The game opens again once the shaders are ready.".into(),
            eta: String::new(),
            action: Some(("Open the game", "Your settings are kept. This happens only once.")),
        },
        Stage::Checking(seconds, pressure) => Prompt {
            title: "Checking the shader cache",
            detail: "The game checks which shaders are ready for your graphics driver and which ones still need work.",
            progress: None,
            warning: pressure.map(Pressure::warning),
            status: format!("{}:{:02}, this can take over a minute", seconds / 60, seconds % 60),
            eta: String::new(),
            action: play,
        },
        Stage::Preparing { part, left, pressure } => Prompt {
            title: "Preparing shaders",
            detail: "This happens on first start and after a graphics driver update. It helps prevent stutters while you play.",
            progress: Some(part),
            warning: pressure.map(Pressure::warning),
            status: format!("{} %", (part * 100.0) as u32),
            eta: how_long(left),
            action: play,
        },
        Stage::Finishing => Prompt {
            title: "Finishing up",
            detail: "Waiting for the graphics driver to finish its work.",
            progress: Some(1.0),
            warning: None,
            status: String::new(),
            eta: String::new(),
            action: Some(("Play now", "Skip the wait for the graphics driver.")),
        },
        Stage::Starting => Prompt {
            title: "The game is starting\u{2026}",
            detail: "This window will close when the game opens.",
            progress: None,
            warning: None,
            status: String::new(),
            eta: String::new(),
            action: None,
        },
    }
}

fn design([[x, y], [w, h]]: [[f32; 2]; 2]) -> Rect {
    Rect::new(x * EM, y * EM, w * EM, h * EM)
}

fn draw(prompt: &Prompt, over: Spot, em: f32, theme: &Theme) -> super::Pane {
    const BODY: TextStyle = TextStyle::new(Face::Regular, 16.0);
    const SMALL: TextStyle = TextStyle::new(Face::Regular, 14.5);
    const HEADING: TextStyle = TextStyle::new(Face::Heading, 24.0);
    const STATUS: TextStyle = TextStyle::new(Face::SemiBold, 16.0);
    let area = design([[0.0; 2], SIZE_OF]);
    let left = MARGIN * EM;
    let room = area.width - left * 2.0;
    let mut c = larp_overlay::Canvas::new(Size::new(area.width, area.height), em / EM, theme.bg);
    c.outline(area, 16.0, 1.0, theme.line);
    widgets::logo(&mut c, theme, Point::new(left, 15.0), 24.0);
    let at = |x, mid, style| Point::new(x, text::baseline(mid, style));
    c.text(at(left + 32.0, 27.0, STATUS), "Flint", STATUS, theme.fg);
    let close = design(CLOSE);
    if over == Spot::Close {
        c.rounded(close, 16.0, theme.hover);
    }
    let Point { x, y } = close.center();
    for d in [-5.0, 5.0] {
        c.line(&[Point::new(x - d, y - 5.0), Point::new(x + d, y + 5.0)], 2.0, theme.fg);
    }
    c.text(at(left, 62.0, HEADING), prompt.title, HEADING, theme.fg);
    for (i, line) in text::wrap(prompt.detail, BODY, room, 3).iter().enumerate() {
        c.text(at(left, 90.0 + 20.0 * i as f32, BODY), line, BODY, theme.muted);
    }
    if let Some(warning) = &prompt.warning {
        c.text(at(left, 129.0, SMALL), warning, SMALL, theme.fg);
    }
    if let Some(fraction) = prompt.progress {
        widgets::meter(&mut c, theme, Rect::new(left, 143.0, room, 6.0), fraction, true);
    }
    c.text(at(left, 168.0, STATUS), &prompt.status, STATUS, theme.fg);
    let right = left + room - text::measure(&prompt.eta, SMALL);
    c.text(at(right, 168.0, SMALL), &prompt.eta, SMALL, theme.muted);
    if let Some((label, detail)) = prompt.action {
        let button = design(BUTTON);
        widgets::button(&mut c, theme, button, label, widgets::ButtonLook::Key, over == Spot::Button, false);
        let x = button.right() + 18.0;
        let lines = text::wrap(detail, SMALL, left + room - x, 2);
        let top = button.center().y - 9.0 * lines.len().saturating_sub(1) as f32;
        for (i, line) in lines.iter().enumerate() {
            c.text(at(x, top + 18.0 * i as f32, SMALL), line, SMALL, theme.muted);
        }
    }
    super::pane(c.finish(16.0), [0, 0])
}

fn paint(stage: Stage, over: Spot, em: f32) -> super::Pane {
    draw(&page(stage), over, em, super::theme())
}

fn how_long(left: Option<Duration>) -> String {
    match left.map(|l| l.as_secs()) {
        None => "working out how long it takes".into(),
        Some(0..60) => "less than a minute left".into(),
        Some(seconds) => {
            let minutes = seconds.div_ceil(60);
            format!("about {minutes} minute{} left", if minutes == 1 { "" } else { "s" })
        }
    }
}

/// What of it a place in the window belongs to.
fn spot(at: [f32; 2], em: f32, begins: bool) -> Spot {
    let on = |[[x, y], [w, h]]: [[f32; 2]; 2]| at[0] >= x * em && at[0] < (x + w) * em && at[1] >= y * em && at[1] < (y + h) * em;
    if on(CLOSE) {
        Spot::Close
    } else if on(BUTTON) && !begins {
        Spot::Button
    } else {
        Spot::None
    }
}

// ---- The window --------------------------------------------------------------------------------------------------------------------------

fn em(window: HWND) -> f32 {
    // SAFETY: a plain question.
    EM * unsafe { GetDpiForWindow(window) }.max(96) as f32 / 96.0
}

fn make(first_paint: impl FnOnce(HWND) -> bool) -> Option<HWND> {
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (class, name) = (wide("hustler-waiting"), wide("Flint"));
    // SAFETY: plain creations, with texts that have an end; the window belongs to this thread.
    unsafe {
        let module = GetModuleHandleW(null());
        let of = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(procedure),
            hInstance: module,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hIcon: crate::system::window::icon(),
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        // (It may be there from the last time.)
        RegisterClassExW(&of);
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut screen: MONITORINFO = std::mem::zeroed();
        screen.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(monitor, &mut screen);
        let r = screen.rcWork;
        let (more, style) = (WS_EX_LAYERED | WS_EX_APPWINDOW, WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX);
        // (How large everything is shown is the screen's: the window is there first, and then as large as that makes it.)
        let window = CreateWindowExW(more, class.as_ptr(), name.as_ptr(), style, r.left, r.top, 1, 1, null_mut(), null_mut(), module, null());
        if window.is_null() {
            return None;
        }
        crate::system::window::disable_ime(window);
        let size = SIZE_OF.map(|n| (n * em(window)).round() as i32);
        let at = [(r.left + r.right - size[0]) / 2, (r.top + r.bottom - size[1]) / 2];
        SetWindowPos(window, null_mut(), at[0], at[1], 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        WINDOW.store(window as isize, Release);
        if !first_paint(window) {
            DestroyWindow(window);
            return None;
        }
        ShowWindow(window, SW_SHOW);
        SetForegroundWindow(window);
        Some(window)
    }
}

/// Paints it, and makes it as large as that is.
fn show(window: HWND) -> bool {
    STALE.store(false, Release);
    let is = now().0;
    let over = [Spot::None, Spot::Button, Spot::Close][usize::from(OVER.load(Acquire).min(2))];
    let super::Pane { size, texels, .. } = paint(is, over, em(window));
    let Ok(mut canvas) = Canvas::new(size.map(|n| n as usize)) else { return false };
    canvas.texels().copy_from_slice(&texels);
    let size = SIZE { cx: size[0] as i32, cy: size[1] as i32 };
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
    // SAFETY: a window of this thread and a picture as large as is said.
    unsafe { UpdateLayeredWindow(window, null_mut(), null(), &size, canvas.dc(), &POINT { x: 0, y: 0 }, 0, &blend, ULW_ALPHA) != 0 }
}

/// The pointer is over something else.
fn over_is(window: HWND, spot: Spot) {
    if OVER.swap(spot as u8, Release) != spot as u8 {
        show(window);
    }
}

fn wants(what: Wish) {
    // Input queued before Close must not undo it while the worker is stopping.
    WISH.fetch_max(what as u8, Release);
}

extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    const STILL_DOWN: isize = 1 << 30;
    let place = |lparam: LPARAM| POINT { x: i32::from(lparam as i16), y: i32::from((lparam >> 16) as i16) };
    let on = |at: POINT| spot([at.x as f32, at.y as f32], em(window), now().0 == Stage::Starting);
    match message {
        NEW => _ = show(window),
        // SAFETY: this thread's window.
        GOES => _ = unsafe { DestroyWindow(window) },
        WM_DESTROY => {
            let _ = WINDOW.compare_exchange(window as isize, 0, Release, Acquire);
            // SAFETY: a plain call: this thread is done.
            unsafe { PostQuitMessage(0) };
        }
        WM_CLOSE => {
            wants(Wish::End);
            // (What is begun comes to its end first; nobody has to look at that.)
            // SAFETY: this thread's window.
            unsafe { ShowWindow(window, SW_HIDE) };
        }
        // Everywhere but where one can press it is held like by its title.
        WM_NCHITTEST => {
            let mut at = place(lparam);
            // SAFETY: a plain conversion.
            unsafe { ScreenToClient(window, &mut at) };
            return if on(at) == Spot::None { HTCAPTION } else { HTCLIENT } as LRESULT;
        }
        WM_MOUSEMOVE => {
            let mut leaves = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: window, dwHoverTime: 0 };
            // SAFETY: a plain request.
            unsafe { TrackMouseEvent(&mut leaves) };
            over_is(window, on(place(lparam)));
        }
        WM_MOUSELEAVE => over_is(window, Spot::None),
        WM_LBUTTONDOWN => DOWN.store(on(place(lparam)) as u8, Release),
        WM_LBUTTONUP => {
            let was = DOWN.swap(Spot::None as u8, Release);
            match on(place(lparam)) {
                Spot::Button if was == Spot::Button as u8 => wants(Wish::GoOn),
                // SAFETY: a message for this thread's window.
                Spot::Close if was == Spot::Close as u8 => _ = unsafe { PostMessageW(window, WM_CLOSE, 0, 0) },
                _ => {}
            }
        }
        WM_KEYDOWN if lparam & STILL_DOWN == 0 && [VK_RETURN, VK_SPACE].contains(&(wparam as u16)) && now().0 != Stage::Starting => wants(Wish::GoOn),
        WM_DPICHANGED if lparam != 0 => {
            // SAFETY: Windows sends the place it proposes along.
            let r = unsafe { *(lparam as *const RECT) };
            // SAFETY: this thread's window.
            unsafe { SetWindowPos(window, null_mut(), r.left, r.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
            show(window);
        }
        // SAFETY: as Windows gave them.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Prompt {
        fn text(&self) -> Vec<&str> {
            let mut labels: Vec<&str> = vec![self.title, self.detail, &self.status, &self.eta];
            if let Some((label, detail)) = self.action {
                labels.extend([label, detail]);
            }
            labels
        }
    }

    #[test]
    fn it_says_how_far_it_is_and_how_long_it_takes() {
        let is = Stage::Preparing { part: 0.439, left: Some(Duration::from_secs(341)), pressure: None };
        let text = page(is).text().join("|");
        for part in ["43 %", "about 6 minutes left", "Play now"] {
            assert!(text.contains(part), "{part}: {text}");
        }
        let long = |s| how_long(Some(Duration::from_secs(s)));
        assert_eq!([long(0), long(59), long(60), long(61)], ["less than a minute left", "less than a minute left", "about 1 minute left", "about 2 minutes left"]);
        let text = page(Stage::Starting).text().join("|");
        assert!(text.contains("is starting") && !text.contains("Play now") && !text.contains('%'), "{text}");
        assert!(page(Stage::Starting).progress.is_none());
        assert!(page(Stage::Preparing { part: 0.0, left: None, pressure: None }).text().contains(&"0 %"));
        let text = page(Stage::First).text().join("|");
        assert!(text.contains("closes by itself") && text.contains("Open the game") && !text.contains('%'), "{text}");
        let checking = page(Stage::Checking(67, None));
        assert!(checking.progress.is_none() && checking.eta.is_empty());
        assert_eq!(checking.status, "1:07, this can take over a minute");
        let finishing = page(Stage::Finishing);
        assert_eq!(finishing.progress, Some(1.0));
        assert!(finishing.eta.is_empty());
        assert_eq!(finishing.action, Some(("Play now", "Skip the wait for the graphics driver.")));
    }

    #[test]
    fn eta_settles_without_holding_back_progress_or_reviving_a_skipped_batch() {
        let sample = |part, seconds| Stage::Preparing { part, left: Some(Duration::from_secs(seconds)), pressure: None };
        let initial = sample(0.1, 300);
        let later = sample(0.2, 250);
        let recent = Some(Duration::from_secs(2));
        assert_eq!(initial.update(later, recent), sample(0.2, 300));
        assert_eq!(initial.update(later, Some(Duration::from_secs(3))), later);
        assert_eq!(later.update(Stage::Finishing, recent), Stage::Finishing);
        for stage in [Stage::Checking(8, None), later, Stage::Finishing] {
            assert_eq!(Stage::Starting.update(stage, recent), Stage::Starting);
        }
    }

    #[test]
    fn startup_limit_changes_without_waiting_for_a_new_eta() {
        let mut limit = Pressure { commit: true, slots: 1, workers: 8 };
        let check = page(Stage::Checking(71, Some(limit)));
        assert_eq!(check.warning.as_deref(), Some("Low on virtual memory, 1 of 8 workers"));
        limit.commit = false;
        limit.slots = 2;
        let phase = |seconds, pressure| Stage::Preparing { part: 0.43, left: Some(Duration::from_secs(seconds)), pressure };
        let within = Some(Duration::from_secs(1));
        let limited = phase(40, None).update(phase(20, Some(limit)), within);
        assert_eq!(limited, phase(40, Some(limit)));
        assert_eq!(page(limited).warning.as_deref(), Some("Low on free RAM, 2 of 8 workers"));
        assert_eq!(limited.update(phase(20, None), within), phase(40, None));
        assert!(page(Stage::Starting.update(limited, within)).warning.is_none());
    }

    #[test]
    fn startup_draws_at_the_windows_scale_with_the_same_hit_targets() {
        let part = Stage::Preparing { part: 0.43, left: None, pressure: None };
        for state in [Stage::First, Stage::Checking(67, None), part, Stage::Finishing, Stage::Starting] {
            let prompt = page(state);
            let room = (SIZE_OF[0] - 2.0 * MARGIN) * EM;
            assert_eq!(text::wrap(prompt.detail, TextStyle::new(Face::Regular, 16.0), room, 3).join(" "), prompt.detail);
            if let Some((label, detail)) = prompt.action {
                let button = design(BUTTON);
                assert!(text::measure(label, TextStyle::new(Face::SemiBold, 15.5)) <= button.width - 24.0);
                let width = room - button.width - 18.0;
                assert_eq!(text::wrap(detail, TextStyle::new(Face::Regular, 14.5), width, 2).join(" "), detail);
            }
            for (em, theme) in [(16.0, Theme::EMBER), (24.0, Theme::parse("paper"))] {
                let pane = draw(&prompt, Spot::Button, em, &theme);
                assert_eq!(pane.size, SIZE_OF.map(|n| (n * em).round() as u32));
                assert_eq!(pane.texels[0], 0);
                let [r, g, b] = theme.bg.0;
                assert_eq!(pane.texels[12 * pane.size[0] as usize + 22], u32::from_le_bytes([b, g, r, 255]));
                for (rect, target) in [(BUTTON, if state == Stage::Starting { Spot::None } else { Spot::Button }), (CLOSE, Spot::Close)] {
                    let Point { x, y } = design(rect).center();
                    assert_eq!(spot([x * em / EM, y * em / EM], em, state == Stage::Starting), target);
                }
            }
        }
    }

    #[test]
    fn one_can_press_the_button_and_the_cross() {
        let at = |x: f32, y: f32| spot([x * 20.0, y * 20.0], 20.0, false);
        assert_eq!((at(5.0, 13.0), at(5.0, 11.0), at(34.0, 1.5), at(20.0, 3.0)), (Spot::Button, Spot::None, Spot::Close, Spot::None));
        assert_eq!(spot([100.0, 260.0], 20.0, true), Spot::None);
    }

    /// The window itself, as Windows has it: what is pressed on it is heard, and it goes when it is told to. (With `HUSTLER_TEST_PICTURE` it is
    /// written into that file, to be looked at.)
    #[test]
    fn the_window_hears_what_is_pressed_and_goes_when_it_is_told_to() {
        std::thread::spawn(|| {
            let mut failed = null_mut();
            let result = make(|window| {
                failed = window;
                false
            });
            assert!(result.is_none());
            assert!(!failed.is_null() && WINDOW.load(Acquire) == 0);
            // SAFETY: check that a failed first paint has destroyed the window.
            assert_eq!(unsafe { IsWindow(failed) }, 0);
        })
        .join()
        .unwrap();
        assert!(open());
        let window = WINDOW.load(Acquire) as HWND;
        assert!(!window.is_null() && wish() == Wish::Wait);
        at(Stage::Preparing { part: 0.43, left: Some(Duration::from_secs(341)), pressure: None });
        let em = em(window);
        let middle = |[[x, y], [w, h]]: [[f32; 2]; 2]| (((y + h / 2.0) * em) as isize) << 16 | ((x + w / 2.0) * em) as isize;
        // SAFETY: messages for a window of this process; they are answered before this goes on.
        let send = |message, wparam, lparam| unsafe { SendMessageW(window, message, wparam, lparam) };
        if let Ok(path) = std::env::var("HUSTLER_TEST_PICTURE") {
            for (file, is) in [(path.clone(), now().0), (format!("{path}.first"), Stage::First)] {
                let super::super::Pane { size: [w, h], texels, .. } = paint(is, Spot::Button, em);
                let rgb: Vec<u8> = texels.iter().flat_map(|t| [(t >> 16) as u8, (t >> 8) as u8, *t as u8]).collect();
                std::fs::write(file, [format!("P6 {w} {h} 255\n").as_bytes(), &rgb].concat()).unwrap();
            }
        }
        // Pressed beside the button and let go on it: that is nothing.
        send(WM_LBUTTONDOWN, 0, 0);
        send(WM_LBUTTONUP, 0, middle(BUTTON));
        assert_eq!(wish(), Wish::Wait);
        send(WM_LBUTTONDOWN, 0, middle(BUTTON));
        send(WM_LBUTTONUP, 0, middle(BUTTON));
        assert_eq!(wish(), Wish::GoOn);
        WISH.store(Wish::Wait as u8, Release);
        // A key that was down before the window came is not for it.
        send(WM_KEYDOWN, usize::from(VK_RETURN), 1 << 30);
        assert_eq!(wish(), Wish::Wait);
        send(WM_CLOSE, 0, 0);
        assert_eq!(wish(), Wish::End);
        send(WM_KEYDOWN, usize::from(VK_SPACE), 0);
        assert_eq!(wish(), Wish::End);
        send(WM_LBUTTONDOWN, 0, middle(BUTTON));
        send(WM_LBUTTONUP, 0, middle(BUTTON));
        assert_eq!(wish(), Wish::End);
        // SAFETY: plain questions.
        let there = || unsafe { IsWindow(window) } != 0;
        assert!(there());
        begins();
        over();
        let began = Instant::now();
        while there() && began.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!there() && WINDOW.load(Acquire) == 0);
        // (Nobody is there to hear it.)
        at(Stage::Preparing { part: 0.5, left: None, pressure: None });
        over();
    }
}
