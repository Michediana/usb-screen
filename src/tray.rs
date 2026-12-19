//! Icona nell'area di notifica finché la dashboard è in esecuzione.
//!
//! Doppio clic: apre il pannello. Tasto destro: menu con "Apri pannello", "Riavvia dashboard"
//! e "Ferma dashboard". L'icona vive su un thread proprio con una finestra nascosta che
//! riceve i clic; il ciclo principale della dashboard non ne è toccato e l'arresto passa
//! dallo stesso evento di `usb-screen stop`, quindi avviene sempre tra un fotogramma e l'altro.

use std::mem::{size_of, zeroed};
use std::process::{Command, Stdio};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;
use usb_screen::shutdown;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::core::PCWSTR;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, FindWindowW, GetCursorPos, GetMessageW, GetSystemMetrics, HICON, IDI_APPLICATION, IMAGE_ICON, IsIconic, LR_DEFAULTCOLOR, LoadIconW, LoadImageW, MF_SEPARATOR,
    MF_STRING, MSG, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SM_CXSMICON, SM_CYSMICON,
    SW_RESTORE, SetForegroundWindow, ShowWindow, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu,
    TranslateMessage, WM_APP, WM_CLOSE, WM_DESTROY, WM_LBUTTONDBLCLK, WM_NULL, WM_RBUTTONUP, WNDCLASSW,
};

/// Messaggio con cui Explorer segnala i clic sull'icona.
const WM_TRAY: u32 = WM_APP + 1;
const CMD_OPEN: usize = 1;
const CMD_RESTART: usize = 2;
const CMD_STOP: usize = 3;
/// Titolo della finestra del pannello (vedi `pannello::main`), per riportarla in primo piano.
const PANEL_TITLE: &str = "USB Screen";
const TOOLTIP: &str = "USB Screen: dashboard attiva";

/// Explorer, quando riparte, manda questo messaggio a tutte le finestre: l'icona va rimessa.
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
static ICON: AtomicUsize = AtomicUsize::new(0);
static RESTART: AtomicBool = AtomicBool::new(false);

pub struct Tray {
    hwnd: usize,
    thread: JoinHandle<()>,
}

impl Tray {
    /// `None` se la finestra non si può creare: la dashboard funziona lo stesso, senza icona.
    pub fn install() -> Option<Self> {
        let (tx, rx) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            let hwnd = unsafe { create_window() };
            tx.send(hwnd as usize).ok();
            if hwnd.is_null() {
                return;
            }
            unsafe {
                add_icon(hwnd);
                let mut msg: MSG = zeroed();
                while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        });
        let hwnd = rx.recv().ok().filter(|&h| h != 0)?;
        Some(Self { hwnd, thread })
    }

    /// Toglie l'icona e chiude il thread.
    pub fn remove(self) {
        unsafe { PostMessageW(self.hwnd as HWND, WM_CLOSE, 0, 0) };
        self.thread.join().ok();
    }
}

/// `true` se l'arresto è stato chiesto con "Riavvia dashboard".
pub fn restart_requested() -> bool {
    RESTART.load(Ordering::SeqCst)
}

unsafe fn create_window() -> HWND {
    unsafe {
        let instance = GetModuleHandleW(null());
        let class = wide("usb-screen-tray");
        let wc = WNDCLASSW { lpfnWndProc: Some(wnd_proc), hInstance: instance, lpszClassName: class.as_ptr(), ..zeroed() };
        RegisterClassW(&wc);
        TASKBAR_CREATED.store(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()), Ordering::SeqCst);
        ICON.store(load_icon() as usize, Ordering::SeqCst);
        // Finestra di primo livello mai mostrata: a differenza di una "message-only" riceve
        // anche il messaggio TaskbarCreated, che Explorer manda in broadcast.
        CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 0, 0, null_mut(), null_mut(), instance, null())
    }
}

fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut nid: NOTIFYICONDATAW = unsafe { zeroed() };
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid
}

unsafe fn add_icon(hwnd: HWND) {
    let mut nid = icon_data(hwnd);
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_TRAY;
    nid.hIcon = ICON.load(Ordering::SeqCst) as HICON;
    for (dst, src) in nid.szTip.iter_mut().zip(TOOLTIP.encode_utf16().take(127)) {
        *dst = src;
    }
    unsafe { Shell_NotifyIconW(NIM_ADD, &nid) };
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_TRAY => match lparam as u32 {
                WM_LBUTTONDBLCLK => open_panel(),
                WM_RBUTTONUP => show_menu(hwnd),
                _ => {}
            },
            WM_CLOSE => {
                DestroyWindow(hwnd);
            }
            WM_DESTROY => {
                Shell_NotifyIconW(NIM_DELETE, &icon_data(hwnd));
                PostQuitMessage(0);
            }
            m if m != 0 && m == TASKBAR_CREATED.load(Ordering::SeqCst) => add_icon(hwnd),
            _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
        }
        0
    }
}

unsafe fn show_menu(hwnd: HWND) {
    unsafe {
        let menu = CreatePopupMenu();
        AppendMenuW(menu, MF_STRING, CMD_OPEN, wide("Apri pannello").as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, CMD_RESTART, wide("Riavvia dashboard").as_ptr());
        AppendMenuW(menu, MF_STRING, CMD_STOP, wide("Ferma dashboard").as_ptr());
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        // Senza questi due passaggi il menu non si chiude cliccando altrove (documentato da Microsoft).
        SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, null()) as usize;
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        match cmd {
            CMD_OPEN => open_panel(),
            CMD_RESTART => {
                RESTART.store(true, Ordering::SeqCst);
                shutdown::request_stop();
            }
            CMD_STOP => {
                shutdown::request_stop();
            }
            _ => {}
        }
    }
}

/// Riporta in primo piano il pannello se è già aperto, altrimenti lo avvia.
fn open_panel() {
    unsafe {
        let panel = FindWindowW(null(), wide(PANEL_TITLE).as_ptr());
        if !panel.is_null() {
            if IsIconic(panel) != 0 {
                ShowWindow(panel, SW_RESTORE);
            }
            SetForegroundWindow(panel);
            return;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        Command::new(exe).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok();
    }
}

/// L'icona dell'app (risorsa 1 dell'exe, vedi `build.rs`) alla dimensione delle icone
/// piccole: Windows sceglie l'immagine più adatta alla scala dello schermo.
unsafe fn load_icon() -> HICON {
    unsafe {
        let (w, h) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
        let icon = LoadImageW(GetModuleHandleW(null()), 1 as PCWSTR, IMAGE_ICON, w, h, LR_DEFAULTCOLOR);
        if icon.is_null() { LoadIconW(null_mut(), IDI_APPLICATION) } else { icon as HICON }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
