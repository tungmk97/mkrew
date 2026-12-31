//! Windows side of [`super::Desktop`] (ADR 0064): the taskbar overlay and flash of the main
//! window and hiding / showing it, through the `windows` crate gpui's backend already builds
//! with. The tray icon lives here too, on its own thread.
#![allow(unsafe_code)]

use std::ffi::c_void;

use crate::launch::{Jump, MAX_LINK, parse_link};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, DIB_RGB_COLORS, DeleteObject, GetDC,
    GetDIBits, ReleaseDC,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::DataExchange::{
    COPYDATASTRUCT, CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW,
    SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::UI::Shell::{ITaskbarList3, TaskbarList};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyIcon, FLASHW_STOP, FLASHW_TIMERNOFG, FLASHW_TRAY, FLASHWINFO,
    FlashWindowEx, GetIconInfo, GetSystemMetrics, HICON, ICONINFO, IsIconic, SM_CXSMICON,
    SPI_GETCLIENTAREAANIMATION, SW_HIDE, SW_RESTORE, SW_SHOW, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    ShowWindow, SystemParametersInfoW,
};
use windows::core::HSTRING;

use windows::Win32::Foundation::{HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFY_ICON_MESSAGE,
    NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyMenu, DispatchMessageW, FindWindowW, GetCursorPos, GetMessageW,
    GetWindowThreadProcessId, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, MF_GRAYED, MF_SEPARATOR,
    MF_STRING, MSG, PostMessageW, RegisterClassW, RegisterWindowMessageW, SMTO_ABORTIFHUNG,
    SendMessageTimeoutW, SetForegroundWindow, TPM_BOTTOMALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    TrackPopupMenu, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_COPYDATA,
    WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WNDCLASSW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GWL_STYLE, GetWindowLongPtrW, HWND_NOTOPMOST, HWND_TOPMOST, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowDisplayAffinity,
    SetWindowLongPtrW, SetWindowPos, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WS_EX_APPWINDOW,
    WS_EX_TOOLWINDOW, WS_SYSMENU, WS_THICKFRAME,
};
use windows::core::{Owned, PCWSTR, w};

use super::escape_menu;
use crate::status;

use super::TrayEvent;
use crate::attention::{Icon, TrayMenu};
use crate::exit::Way;
use crate::glyph::{self, Bitmap};
use crate::inbox;

/// Puts `text` and its formatted form `html` on the clipboard in one go, so that a clipboard
/// history sees both. `false` when that failed: the caller copies the plain text.
pub fn copy_rich(text: &str, html: &str) -> bool {
    const CF_UNICODETEXT: u32 = 13;
    let text: Vec<u8> = (text.encode_utf16().chain(Some(0)))
        .flat_map(u16::to_ne_bytes)
        .collect();
    let mut html = crate::rich_copy::cf_html(html).into_bytes();
    html.push(0);
    // SAFETY: the clipboard is closed again whatever `set_clipboard` answers.
    let copied = unsafe {
        OpenClipboard(None).and_then(|()| {
            let set = EmptyClipboard()
                .and_then(|()| set_clipboard(CF_UNICODETEXT, &text))
                .and_then(|()| set_clipboard(RegisterClipboardFormatW(w!("HTML Format")), &html));
            let _ = CloseClipboard();
            set
        })
    };
    copied
        .inspect_err(|error| tracing::warn!("cannot copy formatted text: {error}"))
        .is_ok()
}

/// Gives the open clipboard a copy of `bytes` as `format`.
fn set_clipboard(format: u32, bytes: &[u8]) -> windows::core::Result<()> {
    // SAFETY: the block is as large as `bytes` and locked while they are written; it is freed
    // here unless the clipboard took it.
    unsafe {
        let memory = Owned::new(GlobalAlloc(GMEM_MOVEABLE, bytes.len())?);
        let at = GlobalLock(*memory);
        if at.is_null() {
            return Err(windows::core::Error::from_thread());
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), at.cast::<u8>(), bytes.len());
        let _ = GlobalUnlock(*memory);
        SetClipboardData(format, Some(HANDLE(memory.0)))?;
        std::mem::forget(memory);
    }
    Ok(())
}

/// An icon this process made; destroyed on drop.
pub struct OwnedIcon(pub HICON);

impl Drop for OwnedIcon {
    fn drop(&mut self) {
        // SAFETY: the handle came from `CreateIconIndirect` and is destroyed once.
        unsafe {
            let _ = DestroyIcon(self.0);
        }
    }
}

/// The small-icon size of the current DPI (16 px at 100 %).
pub fn small_icon_size() -> u32 {
    // SAFETY: plain query, no pointers.
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) };
    u32::try_from(size).unwrap_or(16).max(16)
}

/// A 32-bit alpha icon from `bitmap`.
pub fn icon_from(bitmap: &Bitmap) -> Option<OwnedIcon> {
    let size = i32::try_from(bitmap.size).ok()?;
    // A 1-bit mask, rows padded to 16 bits; all zero = the colour bitmap decides (its alpha).
    let mask_bits = vec![0u8; (bitmap.size.div_ceil(16) * 2 * bitmap.size) as usize];
    // SAFETY: `bgra` holds `size * size * 4` bytes and `mask_bits` one padded row per line;
    // `CreateBitmap` copies both. The bitmaps are freed below, the icon keeps its own copy.
    unsafe {
        let color = CreateBitmap(
            size,
            size,
            1,
            32,
            Some(bitmap.bgra.as_ptr().cast::<c_void>()),
        );
        let mask = CreateBitmap(size, size, 1, 1, Some(mask_bits.as_ptr().cast::<c_void>()));
        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&info);
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        icon.map_err(|error| tracing::warn!("cannot make an icon: {error}"))
            .ok()
            .map(OwnedIcon)
    }
}

/// The pixels of `icon`, a 32-bit alpha icon of `size` px.
fn bitmap_of(icon: &OwnedIcon, size: u32) -> Option<Bitmap> {
    let side = i32::try_from(size).ok()?;
    let mut bitmap = Bitmap::new(size);
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: side,
            // Negative: rows from the top.
            biHeight: -side,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: `GetDIBits` writes at most `size` rows of `size * 4` bytes, which `bgra` holds;
    // the two bitmaps `GetIconInfo` made and the screen DC are released here.
    let lines = unsafe {
        let mut parts = ICONINFO::default();
        GetIconInfo(icon.0, &mut parts).ok()?;
        let screen = GetDC(None);
        let lines = GetDIBits(
            screen,
            parts.hbmColor,
            0,
            size,
            Some(bitmap.bgra.as_mut_ptr().cast::<c_void>()),
            &mut info,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, screen);
        let _ = DeleteObject(parts.hbmColor.into());
        let _ = DeleteObject(parts.hbmMask.into());
        lines
    };
    (lines == side).then_some(bitmap)
}

#[derive(Clone, Copy)]
struct Badge {
    count: usize,
    bg: u32,
    ink: u32,
}

/// Tray icon callback (`uCallbackMessage`); `lParam` is the mouse message.
const WM_TRAY: u32 = WM_APP + 1;
/// UI → tray thread: `wParam` icon index (0 idle, 1 working, 2 needs you), `lParam` `0xRRGGBB`.
const WM_TRAY_STATE: u32 = WM_APP + 2;
/// A second launch asks the first to show its window.
const WM_OPEN: u32 = WM_APP + 3;
/// `dwData` of the `WM_COPYDATA` a link launch sends ("MKJP"); `lpData` is [`encode_jump`].
const COPYDATA_JUMP: usize = 0x4D4B_4A50;
/// How long a link launch waits for the running UI before giving up (a hung UI).
const COPYDATA_TIMEOUT_MS: u32 = 2000;
const ICON_ID: u32 = 1;
const CMD_OPEN: i32 = 1;
const CMD_QUIT: i32 = 2;
const CMD_RESTART: i32 = 3;
const CMD_QUIT_ALL: i32 = 4;
const CMD_SESSION: i32 = 100;
/// First command id of the machine items (one per machine, `CMD_MACHINE + index`).
const CMD_MACHINE: i32 = 200;

/// What the UI thread shares with the tray thread.
struct Shared {
    menu: Mutex<TrayMenu>,
    /// Add an icon at all; `false` for a machine window (its hidden window is only the
    /// single-instance target, this computer's window owns the one icon).
    icon: bool,
    /// The icon is in the notification area.
    shown: AtomicBool,
    /// The tray window, 0 until it exists.
    hwnd: AtomicIsize,
    events: async_channel::Sender<TrayEvent>,
}

/// The tray icon: its hidden window and message loop live on the `mkrew-tray` thread.
pub struct Tray {
    shared: Arc<Shared>,
}

fn class_name(key: &str) -> Vec<u16> {
    format!("MkrewTray.{key}")
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect()
}

/// The jump as its link, in UTF-8.
fn encode_jump(jump: &Jump) -> String {
    jump.link()
}

/// A message is from another process, so only what the link parsers take is read; also the
/// 32 bytes an older build sends are refused.
fn decode_jump(bytes: &[u8]) -> Option<Jump> {
    if bytes.len() > MAX_LINK {
        return None;
    }
    parse_link(std::str::from_utf8(bytes).ok()?)
}

fn icon_index(icon: Icon) -> usize {
    match icon {
        Icon::Idle => 0,
        Icon::Working => 1,
        Icon::NeedsYou => 2,
    }
}

fn icon_of(index: usize) -> Icon {
    match index {
        1 => Icon::Working,
        2 => Icon::NeedsYou,
        _ => Icon::Idle,
    }
}

impl Tray {
    /// Starts the tray thread; `None` if its window could not be made.
    pub fn start(key: &str, icon: bool) -> Option<(Tray, async_channel::Receiver<TrayEvent>)> {
        let (events, receiver) = async_channel::unbounded();
        let shared = Arc::new(Shared {
            icon,
            menu: Mutex::new(TrayMenu::default()),
            shown: AtomicBool::new(false),
            hwnd: AtomicIsize::new(0),
            events,
        });
        let (ready, started) = std::sync::mpsc::sync_channel(1);
        let (class, thread) = (class_name(key), Arc::clone(&shared));
        std::thread::Builder::new()
            .name("mkrew-tray".into())
            .spawn(move || run(&class, &thread, &ready))
            .ok()?;
        started.recv_timeout(Duration::from_secs(2)).ok()?;
        (shared.hwnd.load(Ordering::Acquire) != 0).then_some((Tray { shared }, receiver))
    }

    /// The icon is in the notification area (a failed `NIM_ADD` leaves it false).
    pub fn shown(&self) -> bool {
        self.shared.shown.load(Ordering::Relaxed)
    }

    /// New menu data and icon; the tray thread applies them.
    pub fn set(&self, icon: Icon, rgb: u32, menu: TrayMenu) {
        *self
            .shared
            .menu
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = menu;
        let hwnd = HWND(self.shared.hwnd.load(Ordering::Acquire) as *mut c_void);
        // SAFETY: posting to a window of this process; a dead window just fails.
        let posted = unsafe {
            PostMessageW(
                Some(hwnd),
                WM_TRAY_STATE,
                WPARAM(icon_index(icon)),
                LPARAM(rgb as isize),
            )
        };
        if let Err(error) = posted {
            tracing::warn!("cannot update the tray icon: {error}");
        }
    }

    /// Takes the icon out of the notification area (the process is about to exit).
    pub fn remove(&self) {
        let hwnd = HWND(self.shared.hwnd.load(Ordering::Acquire) as *mut c_void);
        let data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: ICON_ID,
            ..Default::default()
        };
        // SAFETY: `data` is initialised and names the icon `run` added.
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &data);
        }
        self.shared.shown.store(false, Ordering::Relaxed);
    }
}

/// The icon goes with the `Tray` (dropped when the window closes or the app shuts down), so no
/// ghost is left in the notification area; [`Tray::remove`] again is harmless.
impl Drop for Tray {
    fn drop(&mut self) {
        self.remove();
    }
}

/// Tray-thread state, reached from the window procedure.
struct State {
    shared: Arc<Shared>,
    /// `RegisterWindowMessageW("TaskbarCreated")`: Explorer restarted, add the icon again.
    taskbar_created: u32,
    /// The icon currently in the notification area.
    current: RefCell<Option<OwnedIcon>>,
    /// The last (icon, color), for the re-add.
    kind: Cell<(Icon, u32)>,
}

thread_local! {
    static STATE: RefCell<Option<Rc<State>>> = const { RefCell::new(None) };
}

fn app_icon(size: u32) -> Option<OwnedIcon> {
    let side = i32::try_from(size).ok()?;
    // SAFETY: resource id 1 of this exe is the app icon (`mkrew.rc`); the handle is ours to destroy.
    unsafe {
        let module = GetModuleHandleW(PCWSTR::null()).ok()?;
        let handle = LoadImageW(
            Some(HINSTANCE(module.0)),
            PCWSTR(std::ptr::without_provenance::<u16>(1)),
            IMAGE_ICON,
            side,
            side,
            LR_DEFAULTCOLOR,
        )
        .ok()?;
        Some(OwnedIcon(HICON(handle.0)))
    }
}

impl State {
    fn send(&self, event: TrayEvent) {
        let _ = self.shared.events.try_send(event);
    }

    /// `NIM_ADD` or `NIM_MODIFY` with the icon for `icon` / `rgb` and the current tooltip.
    fn apply(&self, hwnd: HWND, message: NOTIFY_ICON_MESSAGE, icon: Icon, rgb: u32) {
        self.kind.set((icon, rgb));
        let size = small_icon_size();
        let made = match icon {
            Icon::Idle => app_icon(size),
            Icon::Working | Icon::NeedsYou => {
                let app = app_icon(size).and_then(|app| bitmap_of(&app, size));
                icon_from(
                    &app.map_or_else(|| glyph::dot(size, rgb), |app| glyph::with_dot(app, rgb)),
                )
            }
        };
        let tip = (self.shared.menu.lock())
            .unwrap_or_else(PoisonError::into_inner)
            .tip();
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: ICON_ID,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_TRAY,
            hIcon: made
                .as_ref()
                .map_or(HICON(std::ptr::null_mut()), |icon| icon.0),
            ..Default::default()
        };
        for (slot, unit) in data.szTip.iter_mut().zip(tip.encode_utf16().take(127)) {
            *slot = unit;
        }
        // SAFETY: `data` is fully initialised and `cbSize` is set.
        let ok = unsafe { Shell_NotifyIconW(message, &data) }.as_bool();
        if message == NIM_ADD {
            self.shared.shown.store(ok, Ordering::Relaxed);
            if !ok {
                tracing::warn!("the tray icon could not be added; ✕ will quit");
            }
        }
        if ok {
            // The shell has the new icon: the old one can go.
            *self.current.borrow_mut() = made;
        }
    }

    /// The right-click menu: sessions that need you, `● N working`, one line per machine, Open,
    /// Quit UI, Restart, Quit.
    fn show_menu(&self, hwnd: HWND) {
        let menu = (self.shared.menu.lock())
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let now = status::now_ms();
        // SAFETY: a popup menu made, shown and destroyed on this thread; `hwnd` is our window.
        let picked = unsafe {
            let Ok(popup) = CreatePopupMenu() else {
                return;
            };
            for (index, item) in menu.items.iter().enumerate() {
                let text = HSTRING::from(escape_menu(&item.text(now)));
                let _ = AppendMenuW(popup, MF_STRING, CMD_SESSION as usize + index, &text);
            }
            if !menu.items.is_empty() {
                let _ = AppendMenuW(popup, MF_SEPARATOR, 0, PCWSTR::null());
            }
            let working = HSTRING::from(format!("● {} working", menu.working));
            let _ = AppendMenuW(popup, MF_STRING | MF_GRAYED, 0, &working);
            let _ = AppendMenuW(popup, MF_SEPARATOR, 0, PCWSTR::null());
            for (index, (name, state)) in menu.machines.iter().enumerate().take(256) {
                let text = HSTRING::from(escape_menu(&format!("{name} - {state}")));
                let _ = AppendMenuW(popup, MF_STRING, CMD_MACHINE as usize + index, &text);
            }
            if !menu.machines.is_empty() {
                let _ = AppendMenuW(popup, MF_SEPARATOR, 0, PCWSTR::null());
            }
            let _ = AppendMenuW(popup, MF_STRING, CMD_OPEN as usize, w!("Open Mkrew"));
            let _ = AppendMenuW(
                popup,
                MF_STRING,
                CMD_QUIT as usize,
                w!("Quit UI (agents keep running)"),
            );
            let _ = AppendMenuW(popup, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(popup, MF_STRING, CMD_RESTART as usize, w!("Restart Mkrew"));
            let _ = AppendMenuW(popup, MF_STRING, CMD_QUIT_ALL as usize, w!("Quit Mkrew"));
            let mut at = POINT::default();
            let _ = GetCursorPos(&mut at);
            // A tray menu only closes when its owner is the foreground window; the WM_NULL
            // after it lets the menu go away (the documented tray-menu recipe).
            let _ = SetForegroundWindow(hwnd);
            let picked = TrackPopupMenu(
                popup,
                TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
                at.x,
                at.y,
                None,
                hwnd,
                None,
            );
            let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(popup);
            picked.0
        };
        match picked {
            0 => {}
            CMD_OPEN => self.send(TrayEvent::Open),
            CMD_QUIT => self.send(TrayEvent::Quit),
            CMD_RESTART => self.send(TrayEvent::Leave(Way::Restart)),
            CMD_QUIT_ALL => self.send(TrayEvent::Leave(Way::Quit)),
            id if id >= CMD_MACHINE => {
                if let Ok(index) = u8::try_from(id - CMD_MACHINE)
                    && usize::from(index) < menu.machines.len()
                {
                    self.send(TrayEvent::Machine(index));
                }
            }
            id if id >= CMD_SESSION => {
                let index = usize::try_from(id - CMD_SESSION).unwrap_or(usize::MAX);
                if let Some(item) = menu.items.get(index) {
                    self.send(TrayEvent::Session(item.session_id));
                }
            }
            _ => {}
        }
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // Cloned out so no borrow is held while a menu pumps messages back into this procedure.
    let state = STATE.with(|state| state.borrow().clone());
    let Some(state) = state else {
        // SAFETY: forwarding the unchanged message.
        return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
    };
    match message {
        WM_TRAY => match lparam.0 as u32 {
            WM_LBUTTONUP => state.send(TrayEvent::Open),
            WM_RBUTTONUP => state.show_menu(hwnd),
            _ => {}
        },
        WM_TRAY_STATE => state.apply(hwnd, NIM_MODIFY, icon_of(wparam.0), lparam.0 as u32),
        WM_OPEN => state.send(TrayEvent::Open),
        WM_COPYDATA => {
            // SAFETY: for WM_COPYDATA `lParam` points to a COPYDATASTRUCT, and `lpData` to its
            // `cbData` bytes, both valid for this call.
            let jump = unsafe {
                let data = &*(lparam.0 as *const COPYDATASTRUCT);
                (data.dwData == COPYDATA_JUMP && !data.lpData.is_null())
                    .then(|| {
                        std::slice::from_raw_parts(data.lpData.cast::<u8>(), data.cbData as usize)
                    })
                    .and_then(decode_jump)
            };
            let Some(jump) = jump else {
                return LRESULT(0);
            };
            state.send(TrayEvent::Jump(jump));
            return LRESULT(1);
        }
        other if other == state.taskbar_created => {
            let (icon, rgb) = state.kind.get();
            if state.shared.icon {
                state.apply(hwnd, NIM_ADD, icon, rgb);
            }
            // The new taskbar button has no overlay either.
            state.send(TrayEvent::TaskbarRestarted);
        }
        // SAFETY: forwarding the unchanged message.
        _ => return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
    LRESULT(0)
}

/// The tray thread: register the class, make the hidden window, add the icon, pump messages.
fn run(class: &[u16], shared: &Arc<Shared>, ready: &SyncSender<()>) {
    // SAFETY: Win32 window creation on this thread; `class` outlives every call that reads it.
    unsafe {
        let Ok(module) = GetModuleHandleW(PCWSTR::null()) else {
            let _ = ready.send(());
            return;
        };
        let hinstance = HINSTANCE(module.0);
        let class_name = PCWSTR(class.as_ptr());
        let window_class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: hinstance,
            lpszClassName: class_name,
            ..Default::default()
        };
        if RegisterClassW(&window_class) == 0 {
            tracing::warn!("cannot register the tray window class");
            let _ = ready.send(());
            return;
        }
        // A plain hidden top-level window (never shown): only top-level windows get the
        // `TaskbarCreated` broadcast, and `FindWindowW` of a second launch finds only those.
        let Ok(hwnd) = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class_name,
            w!("Mkrew tray"),
            WINDOW_STYLE::default(),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinstance),
            None,
        ) else {
            tracing::warn!("cannot make the tray window");
            let _ = ready.send(());
            return;
        };
        let state = Rc::new(State {
            shared: Arc::clone(shared),
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
            current: RefCell::new(None),
            kind: Cell::new((Icon::Idle, 0)),
        });
        STATE.with(|slot| *slot.borrow_mut() = Some(Rc::clone(&state)));
        if shared.icon {
            state.apply(hwnd, NIM_ADD, Icon::Idle, 0);
        }
        shared.hwnd.store(hwnd.0 as isize, Ordering::Release);
        let _ = ready.send(());
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

/// Another running Mkrew of the same exe was asked to show its window, on `jump`
/// when given. A running UI that does not take the jump (an older build, or hung) is still
/// asked to show its window: this launch ends either way, never a second UI.
pub fn raise(key: &str, jump: Option<&Jump>) -> bool {
    let class = class_name(key);
    // SAFETY: `class` is NUL-terminated and outlives `FindWindowW`; `bytes` and `data` outlive
    // the synchronous `SendMessageTimeoutW`, which copies them into the other process.
    unsafe {
        let Ok(hwnd) = FindWindowW(PCWSTR(class.as_ptr()), PCWSTR::null()) else {
            return false;
        };
        let open = || PostMessageW(Some(hwnd), WM_OPEN, WPARAM(0), LPARAM(0)).is_ok();
        let Some(jump) = jump else {
            return open();
        };
        // The toast click let this launch come to the front; pass that right to the running UI.
        let mut pid = 0u32;
        if GetWindowThreadProcessId(hwnd, Some(&mut pid)) != 0 {
            let _ = AllowSetForegroundWindow(pid);
        }
        let bytes = encode_jump(jump);
        let data = COPYDATASTRUCT {
            dwData: COPYDATA_JUMP,
            cbData: bytes.len() as u32,
            lpData: bytes.as_ptr() as *mut c_void,
        };
        let mut result = 0usize;
        let sent = SendMessageTimeoutW(
            hwnd,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM(&raw const data as isize),
            SMTO_ABORTIFHUNG,
            COPYDATA_TIMEOUT_MS,
            Some(&mut result),
        );
        if sent.0 != 0 && result == 1 {
            return true;
        }
        tracing::warn!("the running Mkrew did not take the link; showing its window only");
        open()
    }
}

/// Whether a tray window of this `key` exists: a Mkrew of the same exe and instance runs.
pub fn running(key: &str) -> bool {
    let class = class_name(key);
    // SAFETY: `class` is NUL-terminated and outlives `FindWindowW`.
    unsafe { FindWindowW(PCWSTR(class.as_ptr()), PCWSTR::null()) }.is_ok()
}

/// Whether the OS asks for reduced motion: the call worked and "Animation effects" is off
/// (Windows Settings, Accessibility, Visual effects). A failed call keeps motion on.
fn reduce_from(read_ok: bool, animations_on: bool) -> bool {
    read_ok && !animations_on
}

/// Windows' "Animation effects" setting, as `SPI_GETCLIENTAREAANIMATION` reports it.
pub fn reduce_motion() -> bool {
    let mut animations_on = windows::core::BOOL(1);
    // SAFETY: `SPI_GETCLIENTAREAANIMATION` writes one BOOL through `pvparam`; it points at
    // `animations_on`, which outlives the call, and `uiparam` is 0 as the action requires.
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(std::ptr::from_mut(&mut animations_on).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    reduce_from(read.is_ok(), animations_on.as_bool())
}

/// The Windows-only extras of the Space windows (ADR 0115): taskbar badge, flash, tray.
pub struct Os {
    /// Every open Space window (`attach` / `detach`).
    hwnds: Vec<HWND>,
    list: Option<ITaskbarList3>,
    flashing: bool,
    badge: Option<Badge>,
    tray: Option<Tray>,
    /// Off in a machine window: the hidden tray window stays (it is the single-instance
    /// target) but no icon shows.
    tray_icon: bool,
}

/// The HWND of a gpui window.
fn hwnd_of(window: &gpui::Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
        Ok(RawWindowHandle::Win32(handle)) => Some(HWND(handle.hwnd.get() as *mut c_void)),
        _ => None,
    }
}

impl Os {
    pub fn new(id: &str, tray_icon: bool) -> (Self, async_channel::Receiver<TrayEvent>) {
        // gpui initialised OLE (an STA) on this thread, so the shell's taskbar list can be made.
        // SAFETY: plain COM activation; no pointers are passed in.
        let made: windows::core::Result<ITaskbarList3> =
            unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER) };
        // SAFETY: `HrInit` takes no arguments.
        let list = made
            .and_then(|list| unsafe { list.HrInit() }.map(|()| list))
            .inspect_err(|error| tracing::warn!("taskbar badge unavailable: {error}"))
            .ok();
        let (tray, events) = match Tray::start(&super::current_key(id), tray_icon) {
            Some((tray, events)) => (Some(tray), events),
            None => (None, async_channel::unbounded::<TrayEvent>().1),
        };
        let this = Self {
            hwnds: Vec::new(),
            list,
            flashing: false,
            badge: None,
            tray,
            tray_icon,
        };
        (this, events)
    }

    /// A Space window opened: it gets the badge, the flash and the tray's hide / show.
    pub fn attach(&mut self, window: &gpui::Window) {
        if let Some(hwnd) = hwnd_of(window)
            && !self.hwnds.contains(&hwnd)
        {
            self.hwnds.push(hwnd);
            self.reapply_badge();
        }
    }

    /// A Space window is closing: nothing touches its HWND any more.
    pub fn detach(&mut self, window: &gpui::Window) {
        if let Some(hwnd) = hwnd_of(window) {
            self.hwnds.retain(|known| *known != hwnd);
        }
    }

    /// The overlay icon with `count` (cleared at 0).
    pub fn set_badge(&mut self, count: usize, bg: u32, ink: u32) {
        self.badge = (count > 0).then_some(Badge { count, bg, ink });
        self.reapply_badge();
    }

    /// Sets the overlay again: a button Explorer made after `show_window` or a restart has none.
    pub fn reapply_badge(&self) {
        let Some(list) = &self.list else {
            return;
        };
        let icon = self
            .badge
            .and_then(|b| icon_from(&glyph::badge(b.count, small_icon_size(), b.bg, b.ink)));
        let description = self
            .badge
            .map_or_else(HSTRING::new, |b| HSTRING::from(inbox::label(b.count)));
        let handle = icon
            .as_ref()
            .map_or(HICON(std::ptr::null_mut()), |icon| icon.0);
        for &hwnd in &self.hwnds {
            // SAFETY: each `hwnd` is a live Space window (detached before it closes); the
            // shell copies the icon during the call; a null icon clears the overlay.
            if let Err(error) = unsafe { list.SetOverlayIcon(hwnd, handle, &description) } {
                tracing::warn!("cannot set the taskbar badge: {error}");
            }
        }
    }

    /// Starts or stops flashing the taskbar buttons (until the window is in front).
    pub fn flash(&mut self, on: bool) {
        if std::mem::replace(&mut self.flashing, on) == on {
            return;
        }
        for &hwnd in &self.hwnds {
            let info = FLASHWINFO {
                cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
                hwnd,
                dwFlags: if on {
                    FLASHW_TRAY | FLASHW_TIMERNOFG
                } else {
                    FLASHW_STOP
                },
                uCount: 0,
                dwTimeout: 0,
            };
            // SAFETY: `info` is fully initialised and `cbSize` is set; each `hwnd` is a live
            // Space window (detached before it closes).
            unsafe {
                let _ = FlashWindowEx(&info);
            }
        }
    }

    pub fn has_tray(&self) -> bool {
        self.tray_icon && self.tray.as_ref().is_some_and(Tray::shown)
    }

    pub fn set_tray(&self, icon: Icon, rgb: u32, menu: TrayMenu) {
        if let Some(tray) = self.tray.as_ref().filter(|_| self.tray_icon) {
            tray.set(icon, rgb, menu);
        }
    }

    pub fn remove_tray(&self) {
        if let Some(tray) = &self.tray {
            tray.remove();
        }
    }

    /// Hides the Space windows (and their taskbar buttons); gpui reports each as
    /// `WindowVisibility::Hidden`.
    pub fn hide_window(&mut self) {
        for &hwnd in &self.hwnds {
            // SAFETY: each `hwnd` is a live Space window (detached before it closes).
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }

    /// Shows the hidden or minimized Space windows; the caller raises one with
    /// `Window::activate_window`.
    pub fn show_window(&mut self) {
        for &hwnd in &self.hwnds {
            // SAFETY: each `hwnd` is a live Space window (detached before it closes).
            unsafe {
                let command = if IsIconic(hwnd).as_bool() {
                    SW_RESTORE
                } else {
                    SW_SHOW
                };
                let _ = ShowWindow(hwnd, command);
            }
        }
        // The taskbar buttons come back asynchronously, without their overlay: the UI calls
        // `reapply_badge` shortly after (`Shell::restore_window`).
    }
}

/// Shows or hides any Mkrew window (detached windows follow the main one to the tray).
pub fn set_window_shown(window: &gpui::Window, shown: bool) {
    if let Ok(RawWindowHandle::Win32(handle)) =
        HasWindowHandle::window_handle(window).map(|handle| handle.as_raw())
    {
        let hwnd = HWND(handle.hwnd.get() as *mut c_void);
        // SAFETY: `hwnd` is the live window gpui just handed us.
        unsafe {
            let command = match (shown, IsIconic(hwnd).as_bool()) {
                (false, _) => SW_HIDE,
                (true, true) => SW_RESTORE,
                (true, false) => SW_SHOW,
            };
            let _ = ShowWindow(hwnd, command);
        }
    }
}

/// Keeps `window` above every other window, or stops that; it does not take the keyboard.
pub fn set_topmost(window: &gpui::Window, on: bool) {
    let Some(hwnd) = hwnd_of(window) else {
        return;
    };
    let after = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    // SAFETY: `hwnd` is the live window gpui just handed us.
    if let Err(error) = unsafe { SetWindowPos(hwnd, Some(after), 0, 0, 0, 0, flags) } {
        tracing::warn!("cannot change a window's place in the stack: {error}");
    }
}

/// Leaves `window` out of screen sharing and screenshots (Windows 10 2004 or later), or shows it
/// there again. `false` when Windows refused.
pub fn set_hidden_from_capture(window: &gpui::Window, hidden: bool) -> bool {
    let Some(hwnd) = hwnd_of(window) else {
        return false;
    };
    let affinity = if hidden {
        WDA_EXCLUDEFROMCAPTURE
    } else {
        WDA_NONE
    };
    // SAFETY: `hwnd` is the live window gpui just handed us.
    unsafe { SetWindowDisplayAffinity(hwnd, affinity) }
        .inspect_err(|error| tracing::warn!("cannot hide a window from capture: {error}"))
        .is_ok()
}

/// Gives a popup `window` edges that resize it and a taskbar button. Without a maximize box a
/// double click on its title bar does nothing.
pub fn add_resize_border(window: &gpui::Window) {
    let Some(hwnd) = hwnd_of(window) else {
        return;
    };
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;
    // SAFETY: `hwnd` is the live window gpui just handed us; only its style bits change.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        SetWindowLongPtrW(
            hwnd,
            GWL_STYLE,
            style | (WS_THICKFRAME | WS_SYSMENU).0 as isize,
        );
        let more = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & !(WS_EX_TOOLWINDOW.0 as isize);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, more | WS_EX_APPWINDOW.0 as isize);
        if let Err(error) = SetWindowPos(hwnd, None, 0, 0, 0, 0, flags) {
            tracing::warn!("cannot give a window its frame: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use mkrew_core::link::PrLink;
    use mkrew_protocol::PrRef;
    use ulid::Ulid;

    use super::*;

    #[test]
    fn a_failed_read_keeps_motion_on() {
        assert!(!reduce_from(false, false), "the call failed: animate");
        assert!(!reduce_from(true, true), "animations are on: animate");
        assert!(reduce_from(true, false), "animations are off: reduce");
    }

    #[test]
    fn a_second_launch_reaches_the_tray_window() {
        let key = format!("test-{}", std::process::id());
        assert!(!raise(&key, None), "nobody listens yet");
        let (tray, events) = Tray::start(&key, true).expect("the tray window");
        assert!(raise(&key, None));
        let started = std::time::Instant::now();
        let event = loop {
            if let Ok(event) = events.try_recv() {
                break Some(event);
            }
            if started.elapsed() > std::time::Duration::from_secs(2) {
                break None;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        assert_eq!(event, Some(TrayEvent::Open));
        tray.remove();
    }

    fn pr_link_to(thread: Option<String>) -> PrLink {
        PrLink {
            project: Ulid::from_parts(1, 1),
            pr: Some(PrRef {
                account_id: Ulid::from_parts(1, 9),
                path: "acme/shop".into(),
                number: 12,
            }),
            thread,
        }
    }

    fn session_jump() -> Jump {
        Jump::Session {
            session: Ulid::from_parts(1, 1),
            project: Ulid::from_parts(1, 2),
        }
    }

    #[test]
    fn a_jump_survives_the_message_between_two_processes() {
        for jump in [session_jump(), Jump::Pr(pr_link_to(None))] {
            assert_eq!(
                decode_jump(encode_jump(&jump).as_bytes()),
                Some(jump.clone())
            );
        }
        assert_eq!(decode_jump(b"mkrew://pr?project=x"), None);
        assert_eq!(decode_jump(&[0xff; 8]), None);
    }

    /// What an older launch sends: two ULIDs, 16 bytes each.
    #[test]
    fn the_old_32_byte_message_is_refused() {
        let mut old = Vec::from(Ulid::from_parts(1, 1).to_bytes());
        old.extend(Ulid::from_parts(1, 2).to_bytes());
        assert_eq!(decode_jump(&old), None);
        // Also when every byte of it is text.
        assert_eq!(decode_jump(&[b'0'; 32]), None);
    }

    #[test]
    fn an_over_long_link_is_refused() {
        let long = Jump::Pr(pr_link_to(Some("x".repeat(crate::launch::MAX_LINK))));
        assert_eq!(decode_jump(encode_jump(&long).as_bytes()), None);
    }

    #[test]
    fn a_link_launch_reaches_the_tray_window_with_its_session() {
        let key = format!("test-jump-{}", std::process::id());
        let jump = session_jump();
        assert!(!raise(&key, Some(&jump)), "nobody listens yet");
        let (tray, events) = Tray::start(&key, true).expect("the tray window");
        // `SendMessageTimeoutW` returns once the tray thread handled it: no polling needed.
        assert!(raise(&key, Some(&jump)));
        assert_eq!(events.try_recv().ok(), Some(TrayEvent::Jump(jump)));
        let jump = Jump::Pr(pr_link_to(Some("d1".into())));
        assert!(raise(&key, Some(&jump)));
        assert_eq!(events.try_recv().ok(), Some(TrayEvent::Jump(jump)));
        tray.remove();
    }

    #[test]
    fn a_machine_window_adds_no_icon_but_still_answers_a_second_launch() {
        let key = format!("test-noicon-{}", std::process::id());
        let (tray, _events) = Tray::start(&key, false).expect("the tray window");
        assert!(!tray.shown());
        assert!(raise(&key, None));
        assert!(!tray.shown());
        tray.remove();
    }

    /// Set by [`older_ui_proc`] when the "show the window" message arrives.
    static OLDER_UI_OPENED: AtomicBool = AtomicBool::new(false);

    /// A tray window of a Mkrew without links: `WM_COPYDATA` goes to `DefWindowProcW` (0).
    unsafe extern "system" fn older_ui_proc(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if message == WM_OPEN {
            OLDER_UI_OPENED.store(true, Ordering::SeqCst);
        }
        // SAFETY: forwarding the unchanged message.
        unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
    }

    /// After an update the running UI may be an older build: the link launch must still raise
    /// it and end, not start a second UI on the same daemon.
    #[test]
    fn an_older_ui_that_ignores_the_jump_is_still_raised() {
        let key = format!("test-older-{}", std::process::id());
        let class = class_name(&key);
        let (ready, created) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            // SAFETY: Win32 window creation and a message loop on this thread; `class` lives
            // as long as the thread.
            unsafe {
                let module = GetModuleHandleW(PCWSTR::null()).unwrap();
                let hinstance = HINSTANCE(module.0);
                let window_class = WNDCLASSW {
                    lpfnWndProc: Some(older_ui_proc),
                    hInstance: hinstance,
                    lpszClassName: PCWSTR(class.as_ptr()),
                    ..Default::default()
                };
                assert_ne!(RegisterClassW(&window_class), 0);
                CreateWindowExW(
                    WINDOW_EX_STYLE::default(),
                    PCWSTR(class.as_ptr()),
                    w!("older Mkrew tray"),
                    WINDOW_STYLE::default(),
                    0,
                    0,
                    0,
                    0,
                    None,
                    None,
                    Some(hinstance),
                    None,
                )
                .unwrap();
                ready.send(()).unwrap();
                let mut message = MSG::default();
                while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                    DispatchMessageW(&message);
                }
            }
        });
        created.recv().unwrap();
        assert!(raise(&key, Some(&session_jump())));
        let started = std::time::Instant::now();
        while !OLDER_UI_OPENED.load(Ordering::SeqCst) {
            assert!(
                started.elapsed() < std::time::Duration::from_secs(2),
                "never asked to show its window"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    #[test]
    fn an_icon_gives_its_pixels_back() {
        let bitmap = glyph::badge(3, 16, 0xF5A623, 0x141519);
        let icon = icon_from(&bitmap).unwrap();
        assert_eq!(bitmap_of(&icon, 16), Some(bitmap));
    }

    #[test]
    fn a_badge_bitmap_becomes_an_icon() {
        let bitmap = glyph::badge(3, 16, 0xF5A623, 0x141519);
        assert!(icon_from(&bitmap).is_some());
        assert!(icon_from(&glyph::dot(16, 0xF5A623)).is_some());
    }
}
