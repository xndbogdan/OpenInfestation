//! The launcher's classic Win32 controls, after the V2000 port's. The file
//! check runs on a worker thread and reports through a channel; only the UI
//! thread touches window handles.

use std::cell::RefCell;
use std::ffi::{OsStr, OsString};
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use inf_game::disc_image::DiscImage;
use inf_game::display_selection::{DisplayMode, DisplaySelection, MonitorModes};
use inf_game::frontend_assets::FrontendAssets;
use inf_game::frontend_settings::{repair, reset, FrontendSettings, SettingsHealth};
use inf_game::launcher_setup::{validate_installation, InstallationReport};
use inf_game::presentation::RendererChoice;

use super::choices::*;
use super::header_animation::HeaderAnimation;
use super::win32::*;
use super::LauncherRequest;

const WM_CREATE: u32 = 0x0001;
const WM_DESTROY: u32 = 0x0002;
const WM_PAINT: u32 = 0x000f;
const WM_CLOSE: u32 = 0x0010;
const WM_SETFONT: u32 = 0x0030;
const WM_COMMAND: u32 = 0x0111;
const WM_TIMER: u32 = 0x0113;
const DM_GETDEFID: u32 = 0x0400;
const DC_HASDEFID: u32 = 0x534b;
const BM_GETCHECK: u32 = 0x00f0;
const BM_SETCHECK: u32 = 0x00f1;
const CB_ADDSTRING: u32 = 0x0143;
const CB_GETCURSEL: u32 = 0x0147;
const CB_RESETCONTENT: u32 = 0x014b;
const CB_SETCURSEL: u32 = 0x014e;
const CBN_SELCHANGE: usize = 1;
const TBM_GETPOS: u32 = 0x0400;
const TBM_SETPOS: u32 = 0x0405;
const TBM_SETRANGE: u32 = 0x0406;
const TBS_AUTOTICKS: u32 = 0x0001;
const TBS_TOOLTIPS: u32 = 0x0100;
const ICC_BAR_CLASSES: u32 = 0x0004;
const ICC_LISTVIEW_CLASSES: u32 = 0x0001;
const WM_NOTIFY: u32 = 0x004e;
const WS_BORDER: u32 = 0x0080_0000;
const WS_VSCROLL: u32 = 0x0020_0000;
/// `LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS | LVS_NOCOLUMNHEADER`.
const FIX_LIST_STYLE: u32 = 0x4000 | 0x0004 | 0x0008 | 0x0001;
const LVM_SETCOLUMNWIDTH: u32 = 0x101e;
const LVM_SETITEMSTATE: u32 = 0x102b;
const LVM_GETITEMSTATE: u32 = 0x102c;
const LVM_SETEXTENDEDLISTVIEWSTYLE: u32 = 0x1036;
const LVM_INSERTITEMW: u32 = 0x104d;
const LVM_INSERTCOLUMNW: u32 = 0x1061;
/// `LVS_EX_CHECKBOXES | LVS_EX_FULLROWSELECT`.
const FIX_LIST_EX_STYLE: usize = 0x0004 | 0x0020;
const LVIF_TEXT: u32 = 0x0001;
const LVIS_STATEIMAGEMASK: u32 = 0xf000;
const LVSCW_AUTOSIZE_USEHEADER: isize = -2;
const LVN_ITEMCHANGED: i32 = -101;
const NM_CUSTOMDRAW: i32 = -12;
const CDDS_PREPAINT: u32 = 1;
const CDDS_ITEMPREPAINT: u32 = 0x10001;
const CDRF_NEWFONT: isize = 2;
const CDRF_NOTIFYITEMDRAW: isize = 0x20;
const COLOR_GRAYTEXT: i32 = 17;

/// `LVITEMW` up to `lParam`.
#[repr(C)]
struct ListItem {
    mask: u32,
    item: i32,
    sub_item: i32,
    state: u32,
    state_mask: u32,
    text: *mut u16,
    text_max: i32,
    image: i32,
    param: isize,
}

/// `LVCOLUMNW` up to `iSubItem`.
#[repr(C)]
struct ListColumn {
    mask: u32,
    format: i32,
    width: i32,
    text: *mut u16,
    text_max: i32,
    sub_item: i32,
}

/// `NMHDR`.
#[repr(C)]
struct NotifyHeader {
    from: Handle,
    id: usize,
    code: i32,
}

/// `NMLVCUSTOMDRAW` through `clrTextBk`.
#[repr(C)]
struct ListDraw {
    header: NotifyHeader,
    stage: u32,
    dc: Handle,
    rect: Rect,
    item: usize,
    item_state: u32,
    item_param: isize,
    text: u32,
    background: u32,
}
const WS_POPUP: u32 = 0x8000_0000;
const EX_TOPMOST: u32 = 0x0000_0008;
/// `TTS_ALWAYSTIP | TTS_NOPREFIX`: shown over an inactive window too.
const TIP_STYLE: u32 = 0x0003;
const TTF_IDISHWND: u32 = 0x0001;
const TTF_SUBCLASS: u32 = 0x0010;
const TTM_SETDELAYTIME: u32 = 0x0403;
const TTM_SETMAXTIPWIDTH: u32 = 0x0418;
const TTM_ADDTOOLW: u32 = 0x0432;
const TTM_NEWTOOLRECTW: u32 = 0x0434;
const TTDT_AUTOPOP: usize = 2;
const IDCANCEL: usize = 2;
const WS_CHILD: u32 = 0x4000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_TABSTOP: u32 = 0x0001_0000;
/// Caption, system menu and a fixed border.
const WINDOW_STYLE: u32 = 0x00c8_0000;
const EX_CONTROL_PARENT: u32 = 0x0001_0000;
const EX_CLIENT_EDGE: u32 = 0x0000_0200;
const BS_DEFPUSHBUTTON: u32 = 0x0001;
const BS_AUTOCHECKBOX: u32 = 0x0003;
const BS_GROUPBOX: u32 = 0x0007;
/// `CBS_DROPDOWNLIST | CBS_HASSTRINGS | WS_VSCROLL`.
const COMBO_STYLE: u32 = 0x0020_0203;
/// `ES_AUTOHSCROLL | ES_READONLY`.
const PATH_STYLE: u32 = 0x0880;
/// `ES_MULTILINE | ES_AUTOVSCROLL | ES_READONLY | WS_VSCROLL`.
const DETAILS_STYLE: u32 = 0x0020_0844;
const DPI_AWARENESS_CONTEXT_SYSTEM_AWARE: isize = -2;
const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: isize = -4;
const ENUM_CURRENT_SETTINGS: u32 = u32::MAX;
const MONITOR_DEFAULTTOPRIMARY: u32 = 1;
const SW_SHOW: i32 = 5;
const SW_HIDE: i32 = 0;
/// `SetWindowPos` flags: keep the size, the Z order and the activation.
const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_NOZORDER: u32 = 0x0004;
const SWP_NOACTIVATE: u32 = 0x0010;
const GWLP_USERDATA: i32 = -21;
const GW_OWNER: u32 = 4;
const MB_ICONERROR: u32 = 0x10;
const MB_ICONWARNING: u32 = 0x30;
const MB_ICONINFORMATION: u32 = 0x40;
const MB_ICONQUESTION: u32 = 0x20;
const MB_YESNO: u32 = 0x04;
const IDYES: i32 = 6;
/// `HALFTONE`: averages the downscaled banner instead of dropping pixels.
const HALFTONE: i32 = 4;
const SRCCOPY: u32 = 0x00cc_0020;
const DIB_RGB_COLORS: u32 = 0;

const TITLE: &str = "Infestation";
const MAIN_CLASS: &str = "InfestationPortLauncher";
const OPTIONS_CLASS: &str = "InfestationPortLauncherOptions";
const ID_PLAY: usize = 101;
const ID_OPTIONS: usize = 102;
const ID_QUIT: usize = 103;
const ID_CHANGE: usize = 104;
const ID_VERIFY: usize = 105;
const ID_SAVE: usize = 106;
const ID_CANCEL: usize = 107;
const ID_SETTINGS_FIX: usize = 108;
const ID_EXTRACT: usize = 109;
const ID_INSTALL: usize = 110;
const ID_DISPLAY: usize = 201;
const ID_RESOLUTION: usize = 202;
const ID_RENDERER: usize = 203;
const ID_SCALING: usize = 204;
const ID_EFFECTS: usize = 205;
const ID_MUSIC: usize = 206;
const ID_SKIP: usize = 207;
const ID_CONTROLLER: usize = 208;
const ID_CONTROLLER_HINTS: usize = 229;
const ID_CONTROLS_HINT: usize = 230;
const ID_CAMERA: usize = 228;
const ID_FILTERING: usize = 209;
const ID_RAY_TRACING: usize = 220;
const ID_UPSCALER: usize = 221;
const ID_UPSCALING: usize = 222;
const ID_ANTI_ALIASING: usize = 223;
const ID_LIGHTING: usize = 224;
const ID_AMBIENCE: usize = 226;
const ID_HEADPHONES: usize = 227;
const ID_CRASH_REPORTS: usize = 240;
const ID_DISCORD: usize = 241;
const ID_FIXES: usize = 210;
const WORKER_TIMER: usize = 1;
/// The banner's flipbook: one baked frame a 20 ms frontend clock tick.
const HEADER_TIMER: usize = 2;
/// Logical sizes of the two windows' client areas.
const MAIN_SIZE: [i32; 2] = [660, 439];
const OPTIONS_SIZE: [i32; 2] = [RIGHT_X + RIGHT_WIDTH + 12, BUTTON_TOP + 40];
/// The Vulkan group's height: hiding it lifts everything below by this,
/// and the Options window shrinks by it.
const VULKAN_GROUP_LIFT: i32 = 178;
/// The right column holds the fix boxes beside the left column's groups:
/// from the top to the Sound group's bottom, the Cheats box below the Fixes
/// box. Hiding the Vulkan group shortens both lists by its lift, so each
/// list scrolls by itself only when it must.
const RIGHT_X: i32 = 560;
const RIGHT_WIDTH: i32 = 480;
const COLUMN_TOP: i32 = 12;
const COLUMN_BOTTOM: i32 = 532;
/// A list sits inside its box, clear of the box's title.
const FIX_LIST_OFFSET: i32 = 18;
const FIX_LIST_MARGIN: i32 = 8;
const GROUP_GAP: i32 = 8;
const CHEATS_BOX_HEIGHT: i32 = 128;
const SKIP_TOP: i32 = COLUMN_BOTTOM + 8;
const SKIP_NOTE_TOP: i32 = SKIP_TOP + 20;
const CRASH_REPORTS_TOP: i32 = SKIP_NOTE_TOP + 20;
/// The crash reports row's left half; the Discord row has the right one.
const CRASH_REPORTS_WIDTH: i32 = 260;
const DISCORD_X: i32 = 290;
const PROGRESS_TOP: i32 = CRASH_REPORTS_TOP + 24;
const BUTTON_TOP: i32 = PROGRESS_TOP + 24;

struct WindowHost(RefCell<WindowState>);

#[derive(Default)]
struct MainControls {
    root: Handle,
    change: Handle,
    details: Handle,
    progress: Handle,
    play: Handle,
    options: Handle,
    /// Repair or Reset settings, in Play's and Options' place while only the
    /// settings file stops the game.
    settings_fix: Handle,
    /// Install from disc image, in their place while game files are missing.
    install: Handle,
}

#[derive(Default)]
struct OptionControls {
    display: Handle,
    resolution: Handle,
    renderer: Handle,
    filtering: Handle,
    ray_tracing: Handle,
    upscaler: Handle,
    upscaling: Handle,
    anti_aliasing: Handle,
    lighting: Handle,
    scaling: Handle,
    effects: Handle,
    music: Handle,
    ambience: Handle,
    headphones: Handle,
    controller: Handle,
    controller_hints: Handle,
    controls_hint: Handle,
    camera: Handle,
    /// The fix rows: the bug fixes' list, then the Cheats and extras'.
    fixes: [Handle; 2],
    fixes_group: Handle,
    cheats_group: Handle,
    skip: Handle,
    crash_reports: Handle,
    discord: Handle,
    /// The crash reports row's tooltip over its place, while this build
    /// cannot send them; none while it can (the row holds its own).
    crash_tip: Handle,
    progress: Handle,
    verify: Handle,
    /// Extract music: always shown, as OpenV2K's; enabled while some music
    /// track is missing.
    extract: Handle,
    save: Handle,
    cancel: Handle,
    /// The Vulkan group box, its note and its six row labels: hidden unless
    /// Vulkan runs. The combos stay in their fields above.
    vulkan_group: Handle,
    vulkan_note: Handle,
    vulkan_labels: [Handle; 5],
    /// Everything the lift moves: the Sound, Fixes and Cheats groups, their
    /// rows' labels, and the window's bottom rows.
    sound_group: Handle,
    effects_label: Handle,
    music_label: Handle,
    headphones_label: Handle,
    controller_label: Handle,
    controller_hints_label: Handle,
    ambience_label: Handle,
    camera_label: Handle,
    skip_note: Handle,
}

/// Options' choices while it is open: the game's settings as loaded, the
/// primary monitor's modes and the pending Display and Resolution.
struct PendingOptions {
    settings: FrontendSettings,
    modes: MonitorModes,
    display: DisplaySelection,
    /// Settings `+3C`'s Filtering as last chosen: kept through a Renderer
    /// change that cannot draw it, so a Vulkan choice survives a look at
    /// OpenGL.
    filtering: u32,
    /// The Upscaler as last chosen: Ray Reconstruction shows as DLSS while
    /// Ray Tracing is Off and stays chosen, as the Video menu's row keeps it.
    upscaler: inf_game::modern_settings::Upscaler,
    /// What this machine's Vulkan device runs: its rows list only that.
    support: inf_game::modern_settings::ModernSupport,
}

enum WorkerEvent {
    Checked {
        report: InstallationReport,
        show_result: bool,
    },
    Failure(String),
    /// Extract music's progress line, then its summary or error.
    Progress(String),
    Extracted(Result<String, String>),
    /// Install from disc image's installation and summary, or its error.
    Installed(Result<(PathBuf, String), String>),
}

struct WindowState {
    request: LauncherRequest,
    window: Handle,
    options_window: Handle,
    host: *mut WindowHost,
    controls: MainControls,
    option_controls: OptionControls,
    /// [`inf_game::vk_device::VkDevice::probe_modern_support`], asked when
    /// Options first opens (a Vulkan start); everything without Vulkan.
    modern_support: Option<inf_game::modern_settings::ModernSupport>,
    font: Handle,
    banner_brush: Handle,
    header_animation: HeaderAnimation,
    header_last_tick: Instant,
    scale: f64,
    root: PathBuf,
    report: Option<InstallationReport>,
    options: Option<PendingOptions>,
    worker: Option<JoinHandle<()>>,
    sender: Sender<WorkerEvent>,
    receiver: Receiver<WorkerEvent>,
    busy: bool,
    close_requested: bool,
    selection: Option<PathBuf>,
    started: Instant,
}

fn wide(value: impl AsRef<OsStr>) -> Vec<u16> {
    value.as_ref().encode_wide().chain(Some(0)).collect()
}

unsafe fn text(window: Handle, value: &str) {
    SetWindowTextW(window, wide(value).as_ptr());
}

unsafe fn redraw_after_dialog(owner: Handle) {
    if owner != 0 {
        InvalidateRect(owner, null(), 1);
        let parent = GetWindow(owner, GW_OWNER);
        if parent != 0 {
            InvalidateRect(parent, null(), 1);
        }
    }
}

unsafe fn notice(owner: Handle, title: &str, message: &str, flags: u32) -> i32 {
    let result = MessageBoxW(owner, wide(message).as_ptr(), wide(title).as_ptr(), flags);
    // A modal dialog pumps paint messages while the state borrow is held;
    // queue a fresh paint for after it is released.
    redraw_after_dialog(owner);
    result
}

unsafe fn show_interactive_window(window: Handle) {
    // Windows applies STARTUPINFO's show mode to the first ShowWindow call,
    // even SW_SHOW: a host may start the process hidden, but the launcher
    // is always an interactive window.
    ShowWindow(window, SW_SHOW);
    ShowWindow(window, SW_SHOW);
    UpdateWindow(window);
}

/// Shows an error message to the player.
pub fn show_error(message: &str) {
    unsafe {
        notice(0, TITLE, message, MB_ICONERROR);
    }
}

/// Runs the launcher; returns the chosen data folder, or none if cancelled.
pub fn run(request: LauncherRequest) -> Result<Option<PathBuf>, String> {
    unsafe { run_native(request) }
}

pub(super) fn attach_parent_console() {
    unsafe {
        // A GUI-subsystem executable has no console of its own. Attach only
        // to a caller's (Explorer has none), never allocate one.
        // https://learn.microsoft.com/en-us/windows/console/attachconsole
        let redirected = [(-10_i32) as u32, (-11_i32) as u32, (-12_i32) as u32].map(|identifier| {
            let handle = GetStdHandle(identifier);
            let kind = if handle.is_null() || handle as isize == -1 {
                0
            } else {
                GetFileType(handle) & 0xffff
            };
            // A disk file or a pipe: the caller redirected this stream.
            (identifier, matches!(kind, 1 | 3).then_some(handle))
        });
        AttachConsole(u32::MAX); // ATTACH_PARENT_PROCESS
                                 // AttachConsole may replace the standard handles; keep redirections
                                 // with their owner (Command::output, pipelines, files).
        for (identifier, handle) in redirected {
            if let Some(handle) = handle {
                SetStdHandle(identifier, handle);
            }
        }
    }
}

pub(super) fn declare_dpi_awareness() {
    unsafe {
        let user32 = wide("user32.dll");
        let module = GetModuleHandleW(user32.as_ptr());
        let set = if module == 0 {
            null_mut()
        } else {
            GetProcAddress(module, c"SetProcessDpiAwarenessContext".as_ptr().cast())
        };
        if !set.is_null() {
            // Windows 10 1703 and later.
            let set: unsafe extern "system" fn(isize) -> i32 = std::mem::transmute(set);
            if set(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) != 0 {
                return;
            }
        }
        // Older Windows: aware of the system DPI at least.
        SetProcessDPIAware();
    }
}

unsafe fn run_native(request: LauncherRequest) -> Result<Option<PathBuf>, String> {
    let header_animation = HeaderAnimation::load()?;
    // The volume sliders are comctl32's trackbars.
    InitCommonControlsEx(&InitCommonControls {
        size: std::mem::size_of::<InitCommonControls>() as u32,
        classes: ICC_BAR_CLASSES | ICC_LISTVIEW_CLASSES,
    });
    // The process is per-monitor aware for the game; the launcher lays out
    // at the system DPI, scaled by GetDpiForSystem.
    let dpi_context = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
    // The folder chooser needs an apartment-threaded COM.
    let com_result = CoInitializeEx(null_mut(), 2);
    let dpi = GetDpiForSystem().max(96);
    // Every control and font shares one scale, fitted to the screen.
    let scale = (f64::from(dpi) / 96.0)
        .min(f64::from((GetSystemMetrics(0) - 32).max(1)) / f64::from(MAIN_SIZE[0]))
        .min(f64::from((GetSystemMetrics(1) - 80).max(1)) / f64::from(OPTIONS_SIZE[1]));
    let font = CreateFontW(
        -(13.0 * scale).round() as i32,
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        1,
        0,
        0,
        0,
        0,
        wide("MS Sans Serif").as_ptr(),
    );
    let root = request.root.clone();
    let (sender, receiver) = mpsc::channel();
    let host = Box::new(WindowHost(RefCell::new(WindowState {
        request,
        window: 0,
        options_window: 0,
        host: null_mut(),
        controls: MainControls::default(),
        option_controls: OptionControls::default(),
        modern_support: None,
        font,
        banner_brush: CreateSolidBrush(0),
        header_animation,
        header_last_tick: Instant::now(),
        scale,
        root,
        report: None,
        options: None,
        worker: None,
        sender,
        receiver,
        busy: false,
        close_requested: false,
        selection: None,
        started: Instant::now(),
    })));
    let host_pointer = (&*host as *const WindowHost).cast_mut();
    host.0.borrow_mut().host = host_pointer;
    let result = (|| {
        register_class(MAIN_CLASS, main_procedure)?;
        register_class(OPTIONS_CLASS, options_procedure)?;
        let window = create_top_window(MAIN_CLASS, TITLE, MAIN_SIZE, 0, host_pointer, scale)?;
        {
            let mut state = host.0.borrow_mut();
            state.window = window;
            state.create_main_controls();
            state.check_files(false);
        }
        show_interactive_window(window);
        host.0.borrow_mut().header_last_tick = Instant::now();
        SetTimer(window, WORKER_TIMER, 100, null());
        SetTimer(window, HEADER_TIMER, 20, null());
        let mut message = Message::default();
        loop {
            let status = GetMessageW(&mut message, 0, 0, 0);
            if status == 0 {
                break;
            }
            if status < 0 {
                return Err(format!("Windows message loop failed ({})", GetLastError()));
            }
            let options = host.0.borrow().options_window;
            let dialog = if options != 0 { options } else { window };
            if IsDialogMessageW(dialog, &mut message) == 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        Ok(host.0.borrow_mut().selection.take())
    })();
    let mut state = host.0.borrow_mut();
    if IsWindow(state.options_window) != 0 {
        DestroyWindow(state.options_window);
    }
    if IsWindow(state.window) != 0 {
        DestroyWindow(state.window);
    }
    if let Some(worker) = state.worker.take() {
        let _ = worker.join();
    }
    DeleteObject(state.font);
    DeleteObject(state.banner_brush);
    if com_result >= 0 {
        CoUninitialize();
    }
    if dpi_context != 0 {
        SetThreadDpiAwarenessContext(dpi_context);
    }
    result
}

unsafe fn register_class(name: &str, procedure: WindowProc) -> Result<(), String> {
    let name = wide(name);
    let instance = GetModuleHandleW(null());
    let class = WindowClass {
        size: size_of::<WindowClass>() as u32,
        style: 3,
        procedure: Some(procedure),
        class_extra: 0,
        window_extra: 0,
        instance,
        // The port's icon, embedded by build.rs as IDI_ICON1.
        icon: LoadIconW(instance, wide("IDI_ICON1").as_ptr()),
        cursor: LoadCursorW(0, 32512usize as *const u16),
        background: 16,
        menu_name: null(),
        class_name: name.as_ptr(),
        // NULL lets Windows pick the small image from the icon's group.
        small_icon: 0,
    };
    // 1410: the class is already registered.
    if RegisterClassExW(&class) == 0 && GetLastError() != 1410 {
        Err(format!(
            "Cannot register the launcher window ({})",
            GetLastError()
        ))
    } else {
        Ok(())
    }
}

unsafe fn create_top_window(
    class: &str,
    title: &str,
    size: [i32; 2],
    owner: Handle,
    host: *mut WindowHost,
    scale: f64,
) -> Result<Handle, String> {
    let mut bounds = Rect {
        left: 0,
        top: 0,
        right: (f64::from(size[0]) * scale).round() as i32,
        bottom: (f64::from(size[1]) * scale).round() as i32,
    };
    AdjustWindowRectEx(&mut bounds, WINDOW_STYLE, 0, EX_CONTROL_PARENT);
    let width = bounds.right - bounds.left;
    let height = bounds.bottom - bounds.top;
    let window = CreateWindowExW(
        EX_CONTROL_PARENT,
        wide(class).as_ptr(),
        wide(title).as_ptr(),
        WINDOW_STYLE,
        (GetSystemMetrics(0) - width) / 2,
        (GetSystemMetrics(1) - height) / 2,
        width,
        height,
        owner,
        0,
        GetModuleHandleW(null()),
        host.cast(),
    );
    if window == 0 {
        Err(format!(
            "Cannot create the launcher window ({})",
            GetLastError()
        ))
    } else {
        Ok(window)
    }
}

unsafe fn host_for_message(window: Handle, message: u32, lparam: isize) -> *mut WindowHost {
    if message == WM_CREATE {
        let create = &*(lparam as *const CreateStruct);
        SetWindowLongPtrW(window, GWLP_USERDATA, create.parameter as isize);
    }
    GetWindowLongPtrW(window, GWLP_USERDATA) as *mut WindowHost
}

unsafe extern "system" fn main_procedure(
    window: Handle,
    message: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    if message == WM_DESTROY {
        KillTimer(window, WORKER_TIMER);
        KillTimer(window, HEADER_TIMER);
        PostQuitMessage(0);
        return 0;
    }
    if message == DM_GETDEFID {
        return ((DC_HASDEFID << 16) | ID_PLAY as u32) as isize;
    }
    let host = host_for_message(window, message, lparam);
    if !host.is_null() {
        // Native dialogs pump nested messages. Skipping them while the state
        // is borrowed avoids aliasing it; the timer catches up afterwards.
        if let Ok(mut state) = (*host).0.try_borrow_mut() {
            match message {
                WM_COMMAND if wparam >> 16 == 0 => {
                    state.command(wparam & 0xffff);
                    return 0;
                }
                WM_TIMER if wparam == WORKER_TIMER => {
                    state.poll_worker();
                    return 0;
                }
                WM_TIMER if wparam == HEADER_TIMER => {
                    state.animate_header();
                    return 0;
                }
                WM_CLOSE => {
                    state.quit();
                    return 0;
                }
                WM_PAINT => {
                    state.paint_banner(window);
                    return 0;
                }
                _ => {}
            }
        }
    }
    DefWindowProcW(window, message, wparam, lparam)
}

unsafe extern "system" fn options_procedure(
    window: Handle,
    message: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    if message == DM_GETDEFID {
        return ((DC_HASDEFID << 16) | ID_SAVE as u32) as isize;
    }
    let host = host_for_message(window, message, lparam);
    if !host.is_null() {
        if let Ok(mut state) = (*host).0.try_borrow_mut() {
            match message {
                WM_COMMAND if wparam >> 16 == 0 => {
                    state.command(wparam & 0xffff);
                    return 0;
                }
                WM_COMMAND if wparam >> 16 == CBN_SELCHANGE => {
                    state.display_choice_changed(wparam & 0xffff);
                    return 0;
                }
                WM_NOTIFY => return fix_list_notify(&state, lparam),
                WM_CLOSE => {
                    state.close_options();
                    return 0;
                }
                _ => {}
            }
        }
    }
    DefWindowProcW(window, message, wparam, lparam)
}

impl WindowState {
    fn pixel(&self, logical: i32) -> i32 {
        pixel(self.scale, logical)
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn control(
        &self,
        parent: Handle,
        class: &str,
        label: &str,
        style: u32,
        id: usize,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) -> Handle {
        let child = CreateWindowExW(
            if class == "EDIT" { EX_CLIENT_EDGE } else { 0 },
            wide(class).as_ptr(),
            wide(label).as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            self.pixel(x),
            self.pixel(y),
            self.pixel(width),
            self.pixel(height),
            parent,
            id as Handle,
            GetModuleHandleW(null()),
            null_mut(),
        );
        // The classic look: no visual style.
        let empty = [0u16];
        SetWindowTheme(child, empty.as_ptr(), empty.as_ptr());
        SendMessageW(child, WM_SETFONT, self.font as usize, 1);
        child
    }

    /// A tooltip saying `text` over `control` in `window`, or with no
    /// control over a place in `window` that [`place_tip`] sets. The window
    /// holds that one, so it shows over a disabled control there, which
    /// takes no mouse input.
    unsafe fn tooltip(&self, window: Handle, control: Handle, text: &str) -> Handle {
        let tip = CreateWindowExW(
            EX_TOPMOST,
            wide("tooltips_class32").as_ptr(),
            null(),
            WS_POPUP | TIP_STYLE,
            0,
            0,
            0,
            0,
            window,
            0,
            GetModuleHandleW(null()),
            null_mut(),
        );
        SendMessageW(tip, WM_SETFONT, self.font as usize, 0);
        SendMessageW(tip, TTM_SETMAXTIPWIDTH, 0, self.pixel(380) as isize);
        SendMessageW(tip, TTM_SETDELAYTIME, TTDT_AUTOPOP, 30_000);
        let mut text = wide(text);
        let mut tool = tool_info(window, Rect::default(), text.as_mut_ptr());
        if control != 0 {
            tool.flags |= TTF_IDISHWND;
            tool.id = control as usize;
        }
        SendMessageW(tip, TTM_ADDTOOLW, 0, &tool as *const ToolInfo as isize);
        tip
    }

    unsafe fn label(
        &self,
        parent: Handle,
        label: &str,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) -> Handle {
        self.control(parent, "STATIC", label, 0, 0, x, y, width, height)
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn button(
        &self,
        parent: Handle,
        label: &str,
        id: usize,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) -> Handle {
        let default = if id == ID_PLAY || id == ID_SAVE {
            BS_DEFPUSHBUTTON
        } else {
            0
        };
        self.control(
            parent,
            "BUTTON",
            label,
            WS_TABSTOP | default,
            id,
            x,
            y,
            width,
            height,
        )
    }

    unsafe fn group(
        &self,
        parent: Handle,
        label: &str,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) -> Handle {
        self.control(parent, "BUTTON", label, BS_GROUPBOX, 0, x, y, width, height)
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn checkbox(
        &self,
        parent: Handle,
        label: &str,
        id: usize,
        x: i32,
        y: i32,
        width: i32,
        checked: bool,
    ) -> Handle {
        let control = self.control(
            parent,
            "BUTTON",
            label,
            WS_TABSTOP | BS_AUTOCHECKBOX,
            id,
            x,
            y,
            width,
            23,
        );
        SendMessageW(control, BM_SETCHECK, usize::from(checked), 0);
        control
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn combo(
        &self,
        parent: Handle,
        values: &[String],
        selection: usize,
        id: usize,
        x: i32,
        y: i32,
        width: i32,
    ) -> Handle {
        let control = self.control(
            parent,
            "COMBOBOX",
            "",
            WS_TABSTOP | COMBO_STYLE,
            id,
            x,
            y,
            width,
            280,
        );
        for value in values {
            SendMessageW(control, CB_ADDSTRING, 0, wide(value).as_ptr() as isize);
        }
        SendMessageW(control, CB_SETCURSEL, selection, 0);
        control
    }

    /// A trackbar over `0..=maximum` at `value`, with a tick at each step
    /// and a tooltip that shows the value while it is dragged.
    #[allow(clippy::too_many_arguments)]
    unsafe fn slider(
        &self,
        parent: Handle,
        value: u32,
        maximum: u32,
        id: usize,
        x: i32,
        y: i32,
        width: i32,
    ) -> Handle {
        let control = self.control(
            parent,
            "msctls_trackbar32",
            "",
            WS_TABSTOP | TBS_AUTOTICKS | TBS_TOOLTIPS,
            id,
            x,
            y,
            width,
            30,
        );
        SendMessageW(control, TBM_SETRANGE, 1, (maximum << 16) as isize);
        SendMessageW(control, TBM_SETPOS, 1, value.min(maximum) as isize);
        control
    }

    unsafe fn create_main_controls(&mut self) {
        let window = self.window;
        self.group(window, " Installation ", 16, 132, 628, 58);
        let root = self.control(
            window,
            "EDIT",
            &self.root.display().to_string(),
            WS_TABSTOP | PATH_STYLE,
            0,
            26,
            155,
            498,
            22,
        );
        let change = self.button(window, "&Change...", ID_CHANGE, 534, 154, 100, 24);
        self.group(window, " Game files ", 16, 200, 628, 141);
        let details = self.control(
            window,
            "EDIT",
            "Checking files...",
            WS_TABSTOP | DETAILS_STYLE,
            0,
            26,
            223,
            608,
            106,
        );
        let progress = self.label(window, "", 16, 351, 628, 20);
        let play = self.button(window, "&Play", ID_PLAY, 16, 381, 192, 42);
        let options = self.button(window, "&Options...", ID_OPTIONS, 234, 381, 192, 42);
        let settings_fix = self.button(window, "", ID_SETTINGS_FIX, 16, 381, 410, 42);
        let install = self.button(
            window,
            "&Install from disc image...",
            ID_INSTALL,
            16,
            381,
            410,
            42,
        );
        self.button(window, "&Quit", ID_QUIT, 452, 381, 192, 42);
        self.controls = MainControls {
            root,
            change,
            details,
            progress,
            play,
            options,
            settings_fix,
            install,
        };
        EnableWindow(play, 0);
        EnableWindow(options, 0);
        ShowWindow(settings_fix, SW_HIDE);
        ShowWindow(install, SW_HIDE);
    }

    /// What fixes the settings file, while it is all that stops the game.
    fn settings_fix(&self) -> Option<&SettingsHealth> {
        self.report
            .as_ref()
            .filter(|report| report.only_settings_broken())
            .map(|report| &report.settings)
    }

    /// Game files are missing or damaged: the disc can install them.
    fn install_needed(&self) -> bool {
        self.report
            .as_ref()
            .is_some_and(|report| !report.is_ready() && !report.only_settings_broken())
    }

    /// Play and Options give way to Repair settings, or Reset settings when
    /// nothing can be read from the file: never both (2026-10-28). While
    /// game files are missing they give way to Install from disc image.
    unsafe fn show_settings_fix(&self) {
        let fix = self.settings_fix();
        if let Some(health) = fix {
            let label = match health {
                SettingsHealth::Unreadable { .. } => "&Reset settings",
                _ => "&Repair settings",
            };
            text(self.controls.settings_fix, label);
        }
        let install = self.install_needed();
        let shown = |shown: bool| if shown { SW_SHOW } else { SW_HIDE };
        ShowWindow(self.controls.play, shown(fix.is_none() && !install));
        ShowWindow(self.controls.options, shown(fix.is_none() && !install));
        ShowWindow(self.controls.settings_fix, shown(fix.is_some()));
        ShowWindow(self.controls.install, shown(install));
        EnableWindow(self.controls.settings_fix, i32::from(!self.busy));
        EnableWindow(self.controls.install, i32::from(!self.busy));
    }

    /// Repairs or resets the settings file, then checks the files again. The
    /// old file is kept as `settings.json.broken`, so nothing is asked first.
    unsafe fn fix_settings(&mut self) {
        let Some(health) = self.settings_fix().cloned() else {
            return;
        };
        let path = FrontendSettings::default_path();
        let (done, result) = match health {
            SettingsHealth::Unreadable { .. } => ("reset", reset(&path)),
            _ => (
                "repaired",
                FrontendAssets::open(&self.root)
                    .map_err(|error| error.to_string())
                    .and_then(|assets| repair(&path, &assets).map(drop)),
            ),
        };
        if let Err(error) = result {
            notice(
                self.window,
                TITLE,
                &format!("{} could not be {done}:\n\n{error}", path.display()),
                MB_ICONERROR,
            );
        }
        self.check_files(false);
    }

    fn banner_bounds(&self) -> Rect {
        Rect {
            left: self.pixel(16),
            top: self.pixel(16),
            right: self.pixel(644),
            bottom: self.pixel(118),
        }
    }

    unsafe fn animate_header(&mut self) {
        let now = Instant::now();
        let elapsed_micros = now.duration_since(self.header_last_tick).as_micros() as u64;
        self.header_last_tick = now;
        if self.header_animation.advance(elapsed_micros) {
            // The opaque frame repaints only the banner, without erasing the
            // background or invalidating any control.
            InvalidateRect(self.window, &self.banner_bounds(), 0);
        }
    }

    /// The banner, composed off screen and copied to the window in one blit.
    /// Drawn straight onto the window, the compositor could show the black
    /// fill before the frame landed on it, and the lettering flickered.
    unsafe fn paint_banner(&self, window: Handle) {
        let mut paint: PaintStruct = zeroed();
        let dc = BeginPaint(window, &mut paint);
        let banner = self.banner_bounds();
        let width = banner.right - banner.left;
        let height = banner.bottom - banner.top;
        let memory = CreateCompatibleDC(dc);
        let surface = if memory != 0 {
            CreateCompatibleBitmap(dc, width, height)
        } else {
            0
        };
        if surface != 0 {
            let previous = SelectObject(memory, surface);
            self.draw_banner(
                memory,
                Rect {
                    left: 0,
                    top: 0,
                    right: width,
                    bottom: height,
                },
            );
            BitBlt(
                dc,
                banner.left,
                banner.top,
                width,
                height,
                memory,
                0,
                0,
                SRCCOPY,
            );
            SelectObject(memory, previous);
            DeleteObject(surface);
        } else {
            self.draw_banner(dc, banner);
        }
        if memory != 0 {
            DeleteDC(memory);
        }
        EndPaint(window, &paint);
    }

    /// The current baked frame on black inside `banner`, its aspect kept.
    unsafe fn draw_banner(&self, dc: Handle, mut banner: Rect) {
        FillRect(dc, &banner, self.banner_brush);
        let image = self.header_animation.frame();
        let height = self.pixel(image.height);
        let width = height * image.width / image.height;
        let bitmap = BitmapInfo {
            header: BitmapInfoHeader {
                size: size_of::<BitmapInfoHeader>() as u32,
                width: image.width,
                // Negative: top-down rows, as the PNG stores them.
                height: -image.height,
                planes: 1,
                bit_count: 32,
                ..BitmapInfoHeader::default()
            },
            colors: [0],
        };
        SetStretchBltMode(dc, HALFTONE);
        SetBrushOrgEx(dc, 0, 0, null_mut());
        StretchDIBits(
            dc,
            (banner.left + banner.right - width) / 2,
            (banner.top + banner.bottom - height) / 2,
            width,
            height,
            0,
            0,
            image.width,
            image.height,
            image.bgra.as_ptr().cast(),
            &bitmap,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
        // EDGE_SUNKEN on every side.
        DrawEdge(dc, &mut banner, 0x000a, 0x000f);
    }

    fn can_play(&self) -> bool {
        !self.busy
            && self
                .report
                .as_ref()
                .is_some_and(InstallationReport::is_ready)
    }

    unsafe fn command(&mut self, id: usize) {
        match id {
            IDCANCEL => {
                if self.options_window != 0 {
                    self.close_options();
                } else {
                    self.quit();
                }
            }
            ID_PLAY if self.can_play() => self.play(),
            ID_OPTIONS if self.can_play() => self.open_options(),
            ID_QUIT => self.quit(),
            ID_SETTINGS_FIX if !self.busy => self.fix_settings(),
            ID_INSTALL if !self.busy && self.install_needed() => self.install_from_disc(),
            ID_CHANGE if !self.busy => self.choose_installation(),
            ID_VERIFY if !self.busy => self.check_files(true),
            ID_EXTRACT if self.can_extract_music() => self.extract_music(),
            ID_SAVE if !self.busy => self.save_options(),
            ID_CANCEL => self.close_options(),
            _ => {}
        }
    }

    /// Pelagia's rework needs its gate: while the gate row is off, the
    /// rework row stays off (and draws dark, [`fix_list_notify`]).
    unsafe fn refresh_pelagia_row(lists: [Handle; 2]) {
        if lists[1] != 0 && !fix_checked(lists, FIX_PROTOTYPE_WORLD) {
            set_fix_checked(lists, FIX_PELAGIA_REWORK, false);
        }
    }

    unsafe fn play(&mut self) {
        self.request.preferences.data_root = Some(self.root.clone());
        if let Err(error) = self
            .request
            .preferences
            .save(&self.request.preferences_path)
        {
            notice(
                self.window,
                TITLE,
                &format!(
                    "The game can start, but the launcher could not remember this installation:\n\n{error}"
                ),
                MB_ICONWARNING,
            );
        }
        self.selection = Some(self.root.clone());
        DestroyWindow(self.window);
    }

    unsafe fn quit(&mut self) {
        if self.busy {
            self.close_requested = true;
            self.set_progress("Finishing the file check before closing...");
        } else {
            DestroyWindow(self.window);
        }
    }

    /// The game files are ready and some music track is missing.
    fn can_extract_music(&self) -> bool {
        self.can_play()
            && self
                .report
                .as_ref()
                .is_some_and(InstallationReport::music_incomplete)
    }

    unsafe fn set_busy(&mut self, busy: bool) {
        self.busy = busy;
        let ready = self.can_play();
        EnableWindow(self.controls.play, i32::from(ready));
        EnableWindow(self.controls.options, i32::from(ready));
        EnableWindow(self.controls.change, i32::from(!busy));
        self.show_settings_fix();
        for control in [self.option_controls.verify, self.option_controls.save] {
            if control != 0 {
                EnableWindow(control, i32::from(!busy));
            }
        }
        if self.option_controls.extract != 0 {
            EnableWindow(
                self.option_controls.extract,
                i32::from(self.can_extract_music()),
            );
        }
    }

    /// Installs the game files and music off a disc image into a folder the
    /// player picks, on the worker thread; the launcher then opens that
    /// installation and remembers it.
    unsafe fn install_from_disc(&mut self) {
        let image = match choose_image(self.window) {
            Ok(Some(image)) => image,
            Ok(None) => return,
            Err(error) => {
                notice(self.window, "Install from disc image", &error, MB_ICONERROR);
                return;
            }
        };
        let Some(destination) = choose_folder(
            self.window,
            "Choose where to install Infestation. You can make a new folder here.",
            Some(&self.root),
        ) else {
            return;
        };
        let question = format!(
            "Install Infestation's game files and music from:\n{}\n\ninto:\n{}\n\nFiles it \
             replaces are kept in infestation-backups. Continue?",
            image.display(),
            destination.display()
        );
        if notice(
            self.window,
            "Install from disc image",
            &question,
            MB_ICONQUESTION | MB_YESNO,
        ) != IDYES
        {
            return;
        }
        self.set_busy(true);
        self.set_progress("Reading the disc image...");
        let sender = self.sender.clone();
        self.worker = Some(thread::spawn(move || {
            let installed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                DiscImage::open(&image).and_then(|disc| {
                    disc.install(&destination, &FrontendSettings::default_path(), |line| {
                        let _ = sender.send(WorkerEvent::Progress(line.to_string()));
                    })
                })
            }));
            let result = match installed {
                Ok(result) => result.map(|done| (done.root.clone(), done.summary())),
                Err(_) => Err("Installing stopped unexpectedly.".to_string()),
            };
            let _ = sender.send(WorkerEvent::Installed(result));
        }));
    }

    /// Copies the music off a disc image the player picks into
    /// `cdaudio/`, on the worker thread, then checks the files again.
    unsafe fn extract_music(&mut self) {
        let image = match choose_image(self.dialog_owner()) {
            Ok(Some(image)) => image,
            Ok(None) => return,
            Err(error) => {
                notice(self.dialog_owner(), "Extract music", &error, MB_ICONERROR);
                return;
            }
        };
        let root = self.root.clone();
        self.set_busy(true);
        self.set_progress("Reading the disc image...");
        let sender = self.sender.clone();
        self.worker = Some(thread::spawn(move || {
            let extracted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                DiscImage::open(&image).and_then(|disc| {
                    disc.extract_music(&root, |track| {
                        let line = format!("Extracting music track {track:02}...");
                        let _ = sender.send(WorkerEvent::Progress(line));
                    })
                })
            }));
            let result = match extracted {
                Ok(result) => result.map(|done| done.summary()),
                Err(_) => Err("Extracting the music stopped unexpectedly.".to_string()),
            };
            let _ = sender.send(WorkerEvent::Extracted(result));
        }));
    }

    unsafe fn set_progress(&self, message: &str) {
        text(self.controls.progress, message);
        if self.options_window != 0 {
            text(self.option_controls.progress, message);
        }
    }

    unsafe fn check_files(&mut self, show_result: bool) {
        let root = self.root.clone();
        self.set_busy(true);
        self.set_progress(
            "Checking Infest.exe, PreLoad.dat, every overlay, the settings, the title video and the music...",
        );
        let sender = self.sender.clone();
        self.worker = Some(thread::spawn(move || {
            let checked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                validate_installation(&root, &FrontendSettings::default_path())
            }));
            let event = match checked {
                Ok(report) => WorkerEvent::Checked {
                    report,
                    show_result,
                },
                Err(_) => WorkerEvent::Failure("The file check stopped unexpectedly.".to_string()),
            };
            let _ = sender.send(event);
        }));
    }

    unsafe fn poll_worker(&mut self) {
        while let Ok(event) = self.receiver.try_recv() {
            if !matches!(event, WorkerEvent::Progress(_)) {
                if let Some(worker) = self.worker.take() {
                    let _ = worker.join();
                }
            }
            match event {
                WorkerEvent::Progress(line) => self.set_progress(&line),
                WorkerEvent::Extracted(result) => {
                    self.set_busy(false);
                    self.set_progress("");
                    if !self.close_requested {
                        let (text, flags) = match result {
                            Ok(summary) => (summary, MB_ICONINFORMATION),
                            Err(error) => (error, MB_ICONWARNING),
                        };
                        notice(self.dialog_owner(), "Extract music", &text, flags);
                    }
                    self.check_files(false);
                }
                WorkerEvent::Installed(result) => {
                    self.set_busy(false);
                    self.set_progress("");
                    match result {
                        Ok((root, summary)) => {
                            self.root = root;
                            text(self.controls.root, &self.root.display().to_string());
                            self.request.preferences.data_root = Some(self.root.clone());
                            let remembered = self
                                .request
                                .preferences
                                .save(&self.request.preferences_path);
                            if !self.close_requested {
                                let mut summary = summary;
                                if let Err(error) = remembered {
                                    summary.push_str(&format!(
                                        "\n\nThe launcher could not remember this folder: {error}"
                                    ));
                                }
                                notice(
                                    self.window,
                                    "Install from disc image",
                                    &summary,
                                    MB_ICONINFORMATION,
                                );
                            }
                        }
                        Err(error) => {
                            if !self.close_requested {
                                notice(
                                    self.window,
                                    "Install from disc image",
                                    &error,
                                    MB_ICONWARNING,
                                );
                            }
                        }
                    }
                    self.check_files(false);
                }
                WorkerEvent::Checked {
                    report,
                    show_result,
                } => {
                    let ready = report.is_ready();
                    let summary = popup_description(&report);
                    text(
                        self.controls.details,
                        &report.description().replace('\n', "\r\n"),
                    );
                    let progress = match &report.settings {
                        _ if ready => "",
                        _ if !report.only_settings_broken() => {
                            "Choose the folder holding Infest.exe, PreLoad.dat and Overlay."
                        }
                        SettingsHealth::Unreadable { .. } => {
                            "settings.json cannot be read. Reset it to start from the original settings."
                        }
                        _ => "settings.json is malformed. Repair it to play.",
                    };
                    self.report = Some(report);
                    self.set_busy(false);
                    self.set_progress(progress);
                    if show_result && !self.close_requested {
                        let flags = if ready {
                            MB_ICONINFORMATION
                        } else {
                            MB_ICONWARNING
                        };
                        notice(
                            self.dialog_owner(),
                            "Infestation file check",
                            &summary,
                            flags,
                        );
                    }
                    if self.options_window == 0 {
                        if ready {
                            SetFocus(self.controls.play);
                        } else if self.settings_fix().is_some() {
                            SetFocus(self.controls.settings_fix);
                        }
                    }
                }
                WorkerEvent::Failure(error) => {
                    self.report = None;
                    text(self.controls.details, &error);
                    self.set_busy(false);
                    self.set_progress("");
                }
            }
        }
        if self
            .request
            .smoke_timeout
            .is_some_and(|timeout| self.started.elapsed() >= timeout)
        {
            self.close_requested = true;
        }
        if self.close_requested && !self.busy {
            self.close_options();
            DestroyWindow(self.window);
        }
    }

    fn dialog_owner(&self) -> Handle {
        if self.options_window != 0 {
            self.options_window
        } else {
            self.window
        }
    }

    unsafe fn choose_installation(&mut self) {
        let Some(root) = choose_folder(
            self.window,
            "Select the Infestation folder holding Infest.exe, PreLoad.dat and Overlay.",
            Some(&self.root),
        ) else {
            return;
        };
        self.root = root;
        text(self.controls.root, &self.root.display().to_string());
        text(self.controls.details, "Checking files...");
        self.report = None;
        self.check_files(false);
    }

    unsafe fn open_options(&mut self) {
        if self.options_window != 0 {
            SetFocus(self.options_window);
            return;
        }
        let settings = FrontendAssets::open(&self.root)
            .map_err(|error| error.to_string())
            .and_then(|assets| {
                FrontendSettings::load_or_defaults(FrontendSettings::default_path(), &assets)
                    .map_err(|error| error.to_string())
            });
        let settings = match settings {
            Ok(settings) => settings,
            Err(error) => {
                notice(
                    self.window,
                    "Infestation Options",
                    &format!("The game's settings cannot be read:\n\n{error}"),
                    MB_ICONERROR,
                );
                return;
            }
        };
        let window = match create_top_window(
            OPTIONS_CLASS,
            "Infestation Options",
            OPTIONS_SIZE,
            self.window,
            self.host,
            self.scale,
        ) {
            Ok(window) => window,
            Err(error) => {
                notice(self.window, "Infestation Options", &error, MB_ICONERROR);
                return;
            }
        };
        self.options_window = window;
        let modes = primary_monitor_modes();
        let display = settings.display_selection();
        self.group(window, " Display ", 12, 12, 536, 166);
        self.label(window, "&Display:", 24, 38, 106, 20);
        let display_combo = self.combo(
            window,
            &strings(&DISPLAY_LABELS),
            display.mode.index() as usize,
            ID_DISPLAY,
            136,
            34,
            194,
        );
        self.label(window, "&Resolution:", 24, 72, 106, 20);
        let resolution = self.combo(window, &[], 0, ID_RESOLUTION, 136, 68, 194);
        fill_resolutions(resolution, &modes, display);
        self.label(window, "Re&nderer:", 24, 106, 106, 20);
        let renderer = self.combo(
            window,
            &strings(&RENDERERS.map(|(_, label)| label)),
            RENDERERS
                .iter()
                .position(|&(choice, _)| choice == settings.renderer())
                .unwrap_or(0),
            ID_RENDERER,
            136,
            102,
            194,
        );
        self.label(window, "Image &scaling:", 24, 140, 106, 20);
        let scaling = self.combo(
            window,
            &strings(&SCALINGS.map(|(_, label)| label)),
            SCALINGS
                .iter()
                .position(|&(choice, _)| choice == settings.scaling())
                .unwrap_or(0),
            ID_SCALING,
            136,
            136,
            194,
        );
        self.label(window, "&Filtering:", 346, 38, 70, 20);
        let filtering = self.combo(window, &[], 0, ID_FILTERING, 420, 34, 112);
        let saved_filtering = settings.words()[inf_game::frontend_video::FILTERING_CELL];
        fill_filtering(filtering, settings.renderer(), saved_filtering);
        self.label(
            window,
            "Display settings apply when Play starts the game. Widescreen shows more of the world at the sides.",
            346,
            72,
            186,
            96,
        );
        // The Vulkan renderer's modern mode.
        let modern = settings.modern();
        let support = *self.modern_support.get_or_insert_with(|| {
            inf_game::vk_device::VkDevice::probe_modern_support()
                .unwrap_or(inf_game::modern_settings::ModernSupport::NONE)
        });
        let vulkan_group = self.group(window, " Vulkan ", 12, 186, 536, 178);
        let vulkan_note = self.label(
            window,
            "Vanilla (OpenGL) draws Infestation as the original did. Remastered (Vulkan) \
             adds traced light, reflections, water, fog and thermal vision, as your \
             graphics card allows; these rows apply to it only. Ray tracing switched in \
             game affects gameplay from the next session.",
            24,
            206,
            512,
            52,
        );
        let ray_tracing_label = self.label(window, "Ray &tracing:", 24, 268, 106, 20);
        let ray_tracing = self.combo(
            window,
            &strings(&["Off", "Path tracing"][..if support.ray_tracing { 2 } else { 1 }]),
            usize::from(modern.ray_tracing && support.ray_tracing),
            ID_RAY_TRACING,
            136,
            264,
            130,
        );
        let upscaler_label = self.label(window, "&Upscaler:", 286, 268, 96, 20);
        let upscaler = self.combo(window, &[], 0, ID_UPSCALER, 386, 264, 146);
        fill_upscalers(upscaler, modern.ray_tracing, modern.upscaler, support);
        let upscaling_label = self.label(window, "Upscal&ing:", 24, 302, 106, 20);
        let upscaling = self.combo(
            window,
            &strings(&UPSCALE_QUALITIES.map(|(_, label)| label)),
            UPSCALE_QUALITIES
                .iter()
                .position(|&(quality, _)| quality == modern.quality)
                .unwrap_or(0),
            ID_UPSCALING,
            136,
            298,
            130,
        );
        let anti_aliasing_label = self.label(window, "&Anti-aliasing:", 286, 302, 96, 20);
        let anti_aliasing = self.combo(
            window,
            &strings(&ANTI_ALIASINGS.map(|(_, label)| label)),
            ANTI_ALIASINGS
                .iter()
                .position(|&(choice, _)| choice == modern.anti_aliasing)
                .unwrap_or(0),
            ID_ANTI_ALIASING,
            386,
            298,
            146,
        );
        let lighting_label = self.label(window, "&Lighting:", 24, 336, 106, 20);
        let lighting = self.combo(
            window,
            &strings(&LIGHTINGS.map(|(_, label)| label)),
            LIGHTINGS
                .iter()
                .position(|&(preset, _)| preset == modern.lighting)
                .unwrap_or(0),
            ID_LIGHTING,
            136,
            332,
            130,
        );
        // Words +00 and +04: the effects and music volumes, 0..15.
        let words = settings.words();
        let sound_group = self.group(window, " Sound, controller and camera ", 12, 372, 536, 160);
        let effects_label = self.label(window, "&Effects volume:", 24, 398, 106, 20);
        let effects = self.slider(window, words[0], 15, ID_EFFECTS, 130, 392, 84);
        let music_label = self.label(window, "&Music volume:", 222, 398, 92, 20);
        let music = self.slider(window, words[1], 15, ID_MUSIC, 314, 392, 84);
        // The placed sounds for each ear (Vulkan).
        let headphones_label = self.label(window, "&Headphones:", 400, 398, 90, 20);
        let headphones = self.combo(
            window,
            &strings(&["Off", "On"]),
            usize::from(modern.headphones),
            ID_HEADPHONES,
            492,
            392,
            48,
        );
        let controller_label = self.label(window, "&Controller layout:", 24, 432, 106, 20);
        let controller = self.combo(
            window,
            &strings(&CONTROLLER_LAYOUTS.map(|(_, label)| label)),
            CONTROLLER_LAYOUTS
                .iter()
                .position(|&(layout, _)| layout == settings.controller_layout())
                .unwrap_or(0),
            ID_CONTROLLER,
            136,
            428,
            240,
        );
        let controller_hints_label = self.label(window, "Controller &hints:", 24, 466, 106, 20);
        let controller_hints = self.combo(
            window,
            &strings(&CONTROLLER_HINTS.map(|(_, label)| label)),
            CONTROLLER_HINTS
                .iter()
                .position(|&(hints, _)| hints == settings.controller_hints())
                .unwrap_or(0),
            ID_CONTROLLER_HINTS,
            136,
            462,
            240,
        );
        let controls_hint = self.checkbox(
            window,
            CONTROLS_HINT_LABEL,
            ID_CONTROLS_HINT,
            390,
            461,
            150,
            settings.controls_hint(),
        );
        // The sound the port adds, on Vulkan only.
        let ambience_label = self.label(window, "Am&bience:", 390, 432, 64, 20);
        let ambience = self.slider(
            window,
            u32::from(modern.ambience),
            u32::from(inf_game::modern_settings::MOST_AMBIENCE),
            ID_AMBIENCE,
            454,
            426,
            86,
        );
        // Retail's Normal and Cinematic, and the port's Remastered: the camera
        // that rises over what blocks it, swings round while reversing and
        // sees wider (on every renderer).
        let camera_label = self.label(window, "Camera st&yle:", 24, 496, 106, 20);
        let camera = self.combo(
            window,
            &strings(&CAMERA_STYLES),
            (words[inf_game::camera_clearance::CAMERA_STYLE_CELL] as usize)
                .min(CAMERA_STYLES.len() - 1),
            ID_CAMERA,
            136,
            492,
            240,
        );
        let fixes_group = self.group(
            window,
            " Fixes for retail bugs (off restores retail) ",
            RIGHT_X,
            COLUMN_TOP,
            RIGHT_WIDTH,
            100,
        );
        let cheats_group = self.group(
            window,
            " Cheats and extras (off is retail) ",
            RIGHT_X,
            COLUMN_TOP,
            RIGHT_WIDTH,
            CHEATS_BOX_HEIGHT,
        );
        let values = fix_values(settings.fixes());
        let mut fixes = [0; 2];
        // `layout_modern_rows` places and sizes the boxes and lists.
        for (which, (first, last)) in [(0, BUG_FIX_ROWS), (BUG_FIX_ROWS, FIXES)]
        .into_iter()
        .enumerate()
        {
            let list = self.control(
                window,
                "SysListView32",
                "",
                WS_TABSTOP | WS_BORDER | WS_VSCROLL | FIX_LIST_STYLE,
                ID_FIXES + which,
                RIGHT_X + 10,
                COLUMN_TOP,
                RIGHT_WIDTH - 20,
                50,
            );
            SendMessageW(
                list,
                LVM_SETEXTENDEDLISTVIEWSTYLE,
                FIX_LIST_EX_STYLE,
                FIX_LIST_EX_STYLE as isize,
            );
            let mut column = ListColumn {
                mask: 0,
                format: 0,
                width: 0,
                text: null_mut(),
                text_max: 0,
                sub_item: 0,
            };
            SendMessageW(list, LVM_INSERTCOLUMNW, 0, &mut column as *mut ListColumn as isize);
            for index in first..last {
                insert_fix_item(list, (index - first) as i32, FIX_LABELS[index]);
                set_state_image(list, index - first, if values[index] { 2 } else { 1 });
            }
            SendMessageW(list, LVM_SETCOLUMNWIDTH, 0, LVSCW_AUTOSIZE_USEHEADER);
            fixes[which] = list;
        }
        let skip = self.checkbox(
            window,
            "S&kip the launcher when this installation is ready",
            ID_SKIP,
            16,
            SKIP_TOP,
            528,
            self.request.preferences.skip_launcher,
        );
        let skip_note = self.label(
            window,
            "Start with --launcher to open it again. Missing game files still open it.",
            34,
            SKIP_NOTE_TOP,
            510,
            20,
        );
        let reporting = inf_game::crash_reports::available();
        let crash_reports = self.checkbox(
            window,
            CRASH_REPORTS_LABEL,
            ID_CRASH_REPORTS,
            16,
            CRASH_REPORTS_TOP,
            CRASH_REPORTS_WIDTH,
            reporting && self.request.preferences.send_crash_reports,
        );
        let discord = self.checkbox(
            window,
            DISCORD_LABEL,
            ID_DISCORD,
            DISCORD_X,
            CRASH_REPORTS_TOP,
            254,
            settings.discord_presence(),
        );
        let crash_tip = if reporting {
            self.tooltip(window, crash_reports, CRASH_REPORTS_DETAIL);
            0
        } else {
            EnableWindow(crash_reports, 0);
            self.tooltip(window, 0, CRASH_REPORTS_UNAVAILABLE)
        };
        let progress = self.label(window, "", 16, PROGRESS_TOP, 528, 20);
        let verify = self.button(window, "&Verify files", ID_VERIFY, 12, BUTTON_TOP, 160, 32);
        let extract = self.button(
            window,
            "E&xtract music...",
            ID_EXTRACT,
            180,
            BUTTON_TOP,
            120,
            32,
        );
        let save = self.button(
            window,
            "Save",
            ID_SAVE,
            RIGHT_X + RIGHT_WIDTH - 232,
            BUTTON_TOP,
            112,
            32,
        );
        let cancel = self.button(
            window,
            "Cancel",
            ID_CANCEL,
            RIGHT_X + RIGHT_WIDTH - 112,
            BUTTON_TOP,
            112,
            32,
        );
        self.option_controls = OptionControls {
            display: display_combo,
            resolution,
            renderer,
            filtering,
            ray_tracing,
            upscaler,
            upscaling,
            anti_aliasing,
            lighting,
            scaling,
            effects,
            music,
            ambience,
            headphones,
            controller,
            controller_hints,
            controls_hint,
            camera,
            fixes,
            fixes_group,
            cheats_group,
            skip,
            crash_reports,
            discord,
            crash_tip,
            progress,
            verify,
            extract,
            save,
            cancel,
            vulkan_group,
            vulkan_note,
            vulkan_labels: [
                ray_tracing_label,
                upscaler_label,
                upscaling_label,
                anti_aliasing_label,
                lighting_label,
            ],
            sound_group,
            effects_label,
            music_label,
            headphones_label,
            controller_label,
            controller_hints_label,
            ambience_label,
            camera_label,
            skip_note,
        };
        Self::refresh_pelagia_row(self.option_controls.fixes);
        layout_modern_rows(&self.option_controls, window, self.scale);
        self.options = Some(PendingOptions {
            settings,
            modes,
            display,
            filtering: saved_filtering,
            upscaler: modern.upscaler,
            support,
        });
        self.set_busy(self.busy);
        EnableWindow(self.window, 0);
        show_interactive_window(window);
        SetFocus(self.option_controls.display);
    }

    /// Display or Resolution changed: update the pending choice. A new
    /// Display lists its own resolutions, as the Video menu's row does.
    unsafe fn display_choice_changed(&mut self, id: usize) {
        let controls = &self.option_controls;
        let (window, scale) = (self.options_window, self.scale);
        let Some(pending) = self.options.as_mut() else {
            return;
        };
        match id {
            ID_DISPLAY => {
                let mode = DisplayMode::from_index(combo_selection(controls.display) as u32);
                pending.display = pending.modes.select_mode(pending.display, mode);
                fill_resolutions(controls.resolution, &pending.modes, pending.display);
            }
            ID_RESOLUTION => {
                let sizes = pending.modes.menu_sizes(pending.display.mode);
                // The combo lists largest first; the ascending row underneath
                // stays as the game steps it.
                if let Some(&size) = sizes.iter().rev().nth(combo_selection(controls.resolution)) {
                    pending.display.adopt(pending.display.mode, size);
                }
            }
            // The Filtering list follows the renderer; the choice stays.
            ID_RENDERER => {
                // First sight of Vulkan: SMAA and Anisotropic 8x, unless the
                // player already picked Vulkan levels (2026-10-27).
                // Path tracing and Remaster lighting are already the fresh
                // defaults, and a saved Off stays saved.
                if renderer_choice(controls.renderer) == RendererChoice::Vulkan {
                    if pending.filtering <= inf_game::frontend_video::FILTERING_RETAIL_MOST {
                        pending.filtering = inf_game::frontend_video::FILTERING_FRESH_DEFAULT;
                    }
                    let smaa = ANTI_ALIASINGS
                        .iter()
                        .position(|&(choice, _)| {
                            choice == inf_game::modern_settings::AntiAliasing::Smaa
                        })
                        .unwrap_or(0);
                    if ANTI_ALIASINGS
                        .get(combo_selection(controls.anti_aliasing))
                        .is_none_or(|&(choice, _)| {
                            choice == inf_game::modern_settings::AntiAliasing::Off
                        })
                    {
                        SendMessageW(controls.anti_aliasing, CB_SETCURSEL, smaa, 0);
                    }
                }
                fill_filtering(
                    controls.filtering,
                    renderer_choice(controls.renderer),
                    pending.filtering,
                );
                layout_modern_rows(controls, window, scale);
            }
            // Ray Reconstruction is listed only while Ray Tracing is on.
            ID_RAY_TRACING => {
                fill_upscalers(
                    controls.upscaler,
                    combo_selection(controls.ray_tracing) != 0,
                    pending.upscaler,
                    pending.support,
                );
                layout_modern_rows(controls, window, scale);
            }
            ID_UPSCALER => {
                let listed =
                    listed_upscalers(combo_selection(controls.ray_tracing) != 0, pending.support);
                pending.upscaler =
                    listed[combo_selection(controls.upscaler).min(listed.len() - 1)].0;
                layout_modern_rows(controls, window, scale);
            }
            ID_FILTERING => pending.filtering = combo_selection(controls.filtering) as u32,
            _ => {}
        }
    }

    unsafe fn close_options(&mut self) {
        if self.options_window != 0 {
            // Enable the owner first, so Windows activates it rather than
            // another application when the owned window goes.
            EnableWindow(self.window, 1);
            DestroyWindow(self.options_window);
            self.options_window = 0;
            self.option_controls = OptionControls::default();
            self.options = None;
            SetFocus(self.controls.options);
        }
    }

    unsafe fn save_options(&mut self) {
        let controls = &self.option_controls;
        let Some(pending) = self.options.as_mut() else {
            return;
        };
        let settings = &mut pending.settings;
        settings.set_desktop(pending.modes.desktop);
        settings.set_display_selection(pending.display);
        settings.set_renderer(renderer_choice(controls.renderer));
        settings.words_mut()[inf_game::frontend_video::FILTERING_CELL] = pending.filtering;
        settings.words_mut()[inf_game::camera_clearance::CAMERA_STYLE_CELL] =
            combo_selection(controls.camera).min(CAMERA_STYLES.len() - 1) as u32;
        settings.set_modern(inf_game::modern_settings::ModernSettings {
            // A GPU that cannot trace keeps the saved choice for one that can.
            ray_tracing: if pending.support.ray_tracing {
                combo_selection(controls.ray_tracing) != 0
            } else {
                settings.modern().ray_tracing
            },
            upscaler: pending.upscaler,
            quality: UPSCALE_QUALITIES
                [combo_selection(controls.upscaling).min(UPSCALE_QUALITIES.len() - 1)]
            .0,
            anti_aliasing: ANTI_ALIASINGS
                [combo_selection(controls.anti_aliasing).min(ANTI_ALIASINGS.len() - 1)]
            .0,
            lighting: LIGHTINGS[combo_selection(controls.lighting).min(LIGHTINGS.len() - 1)].0,
            ultra_ground: false,
            ambience: slider_position(controls.ambience)
                .min(u32::from(inf_game::modern_settings::MOST_AMBIENCE))
                as u8,
            headphones: combo_selection(controls.headphones) != 0,
            puddle_wheels: settings.modern().puddle_wheels,
        });
        settings.set_scaling(SCALINGS[combo_selection(controls.scaling).min(SCALINGS.len() - 1)].0);
        settings.set_controller_layout(
            CONTROLLER_LAYOUTS
                [combo_selection(controls.controller).min(CONTROLLER_LAYOUTS.len() - 1)]
            .0,
        );
        settings.set_controller_hints(
            CONTROLLER_HINTS
                [combo_selection(controls.controller_hints).min(CONTROLLER_HINTS.len() - 1)]
            .0,
        );
        settings.set_controls_hint(checked(controls.controls_hint));
        settings.set_discord_presence(checked(controls.discord));
        let words = settings.words_mut();
        words[0] = slider_position(controls.effects).min(15);
        words[1] = slider_position(controls.music).min(15);
        settings.set_fixes(fixes_from(std::array::from_fn(|index| {
            fix_checked(controls.fixes, index)
        })));
        if let Err(error) = settings.persist() {
            notice(
                self.options_window,
                "Save Infestation options",
                &format!("The game's settings could not be saved:\n\n{error}"),
                MB_ICONERROR,
            );
            return;
        }
        self.request.preferences.skip_launcher = checked(controls.skip);
        // A build that cannot send keeps the saved choice for one that can.
        if inf_game::crash_reports::available() {
            self.request.preferences.send_crash_reports = checked(controls.crash_reports);
        }
        if let Err(error) = self
            .request
            .preferences
            .save(&self.request.preferences_path)
        {
            notice(
                self.options_window,
                "Save Infestation options",
                &format!(
                    "The game's settings were saved, but the launcher's preference could not be:\n\n{error}"
                ),
                MB_ICONERROR,
            );
            return;
        }
        self.close_options();
        self.set_progress("Options saved.");
    }
}

/// The Vulkan rows show under Vulkan only. While shown, Upscaling picks
/// the size an upscaler brings up, traced or not; Anti-aliasing has nothing
/// while an upscaler brings its own; Lighting and Ultra ground are the
/// traced world's. Otherwise the Vulkan group hides, the Headphones and
/// Ambience rows hide, everything below lifts by the group's height and the
/// window shrinks by it; hidden choices stay saved.
unsafe fn layout_modern_rows(controls: &OptionControls, window: Handle, scale: f64) {
    let vulkan = renderer_choice(controls.renderer) == RendererChoice::Vulkan;
    let upscaling = combo_selection(controls.upscaler) != 0;
    for control in [
        controls.ray_tracing,
        controls.upscaler,
        controls.lighting,
        controls.ambience,
        controls.headphones,
    ] {
        EnableWindow(control, i32::from(vulkan));
    }
    // Upscaling picks the size an upscaler brings up: none without one.
    EnableWindow(controls.upscaling, i32::from(vulkan && upscaling));
    EnableWindow(controls.anti_aliasing, i32::from(vulkan && !upscaling));
    let show = if vulkan { SW_SHOW } else { SW_HIDE };
    for control in [
        controls.vulkan_group,
        controls.vulkan_note,
        controls.headphones_label,
        controls.headphones,
        controls.ambience_label,
        controls.ambience,
    ]
    .into_iter()
    .chain(controls.vulkan_labels)
    .chain([
        controls.ray_tracing,
        controls.upscaler,
        controls.upscaling,
        controls.anti_aliasing,
        controls.lighting,
    ]) {
        ShowWindow(control, show);
    }
    let lift = if vulkan { 0 } else { VULKAN_GROUP_LIFT };
    // Everything below the Vulkan group, at its built coordinates.
    for (control, x, y) in [
        (controls.sound_group, 12, 372),
        (controls.effects_label, 24, 398),
        (controls.effects, 130, 392),
        (controls.music_label, 222, 398),
        (controls.music, 314, 392),
        (controls.controller_label, 24, 432),
        (controls.controller, 136, 428),
        (controls.controller_hints_label, 24, 466),
        (controls.controller_hints, 136, 462),
        (controls.controls_hint, 390, 461),
        (controls.camera_label, 24, 496),
        (controls.camera, 136, 492),
        (controls.skip, 16, SKIP_TOP),
        (controls.skip_note, 34, SKIP_NOTE_TOP),
        (controls.crash_reports, 16, CRASH_REPORTS_TOP),
        (controls.discord, DISCORD_X, CRASH_REPORTS_TOP),
        (controls.progress, 16, PROGRESS_TOP),
        (controls.verify, 12, BUTTON_TOP),
        (controls.extract, 180, BUTTON_TOP),
        (controls.save, RIGHT_X + RIGHT_WIDTH - 232, BUTTON_TOP),
        (controls.cancel, RIGHT_X + RIGHT_WIDTH - 112, BUTTON_TOP),
    ] {
        SetWindowPosW(
            control,
            0,
            pixel(scale, x),
            pixel(scale, y - lift),
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    // The right column: the Fixes box takes what the Cheats box leaves.
    let column = COLUMN_BOTTOM - lift - COLUMN_TOP;
    let fixes_height = column - GROUP_GAP - CHEATS_BOX_HEIGHT;
    let cheats_top = COLUMN_TOP + fixes_height + GROUP_GAP;
    for (control, x, y, width, height) in [
        (controls.fixes_group, RIGHT_X, COLUMN_TOP, RIGHT_WIDTH, fixes_height),
        (
            controls.fixes[0],
            RIGHT_X + 10,
            COLUMN_TOP + FIX_LIST_OFFSET,
            RIGHT_WIDTH - 20,
            fixes_height - FIX_LIST_OFFSET - FIX_LIST_MARGIN,
        ),
        (controls.cheats_group, RIGHT_X, cheats_top, RIGHT_WIDTH, CHEATS_BOX_HEIGHT),
        (
            controls.fixes[1],
            RIGHT_X + 10,
            cheats_top + FIX_LIST_OFFSET,
            RIGHT_WIDTH - 20,
            CHEATS_BOX_HEIGHT - FIX_LIST_OFFSET - FIX_LIST_MARGIN,
        ),
    ] {
        SetWindowPosW(
            control,
            0,
            pixel(scale, x),
            pixel(scale, y),
            pixel(scale, width),
            pixel(scale, height),
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    let row = Rect {
        left: pixel(scale, 16),
        top: pixel(scale, CRASH_REPORTS_TOP - lift),
        right: pixel(scale, 16 + CRASH_REPORTS_WIDTH),
        bottom: pixel(scale, CRASH_REPORTS_TOP + 23 - lift),
    };
    place_tip(controls.crash_tip, window, row);
    let mut bounds = Rect {
        left: 0,
        top: 0,
        right: pixel(scale, OPTIONS_SIZE[0]),
        bottom: pixel(scale, OPTIONS_SIZE[1] - lift),
    };
    AdjustWindowRectEx(&mut bounds, WINDOW_STYLE, 0, EX_CONTROL_PARENT);
    SetWindowPosW(
        window,
        0,
        0,
        0,
        bounds.right - bounds.left,
        bounds.bottom - bounds.top,
        SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
    );
}

unsafe fn insert_fix_item(list: Handle, item: i32, text: &str) {
    let mut text = wide(text);
    let row = ListItem {
        mask: LVIF_TEXT,
        item,
        sub_item: 0,
        state: 0,
        state_mask: 0,
        text: text.as_mut_ptr(),
        text_max: 0,
        image: 0,
        param: 0,
    };
    SendMessageW(list, LVM_INSERTITEMW, 0, &row as *const ListItem as isize);
}

unsafe fn set_state_image(list: Handle, item: usize, image: u32) {
    let state = ListItem {
        mask: 0,
        item: 0,
        sub_item: 0,
        state: image << 12,
        state_mask: LVIS_STATEIMAGEMASK,
        text: null_mut(),
        text_max: 0,
        image: 0,
        param: 0,
    };
    SendMessageW(list, LVM_SETITEMSTATE, item, &state as *const ListItem as isize);
}

/// The list and item of fix row `index`.
fn fix_slot(lists: [Handle; 2], index: usize) -> (Handle, usize) {
    if index < BUG_FIX_ROWS {
        (lists[0], index)
    } else {
        (lists[1], index - BUG_FIX_ROWS)
    }
}

unsafe fn fix_checked(lists: [Handle; 2], index: usize) -> bool {
    let (list, item) = fix_slot(lists, index);
    let state = SendMessageW(list, LVM_GETITEMSTATE, item, LVIS_STATEIMAGEMASK as isize);
    (state as u32 >> 12) == 2
}

unsafe fn set_fix_checked(lists: [Handle; 2], index: usize, on: bool) {
    let (list, item) = fix_slot(lists, index);
    set_state_image(list, item, if on { 2 } else { 1 });
}

/// The fix lists' notifications: Pelagia's rework stays off without its
/// gate, and that row draws dark then. Returns the window procedure's result.
unsafe fn fix_list_notify(state: &WindowState, lparam: isize) -> isize {
    let header = &*(lparam as *const NotifyHeader);
    let lists = state.option_controls.fixes;
    if lists[1] == 0 || !lists.contains(&header.from) {
        return 0;
    }
    match header.code {
        LVN_ITEMCHANGED => {
            WindowState::refresh_pelagia_row(lists);
            0
        }
        NM_CUSTOMDRAW => {
            let draw = &mut *(lparam as *mut ListDraw);
            match draw.stage {
                CDDS_PREPAINT => CDRF_NOTIFYITEMDRAW,
                CDDS_ITEMPREPAINT
                    if header.from == lists[1]
                        && draw.item == FIX_PELAGIA_REWORK - BUG_FIX_ROWS
                        && !fix_checked(lists, FIX_PROTOTYPE_WORLD) =>
                {
                    draw.text = GetSysColor(COLOR_GRAYTEXT);
                    CDRF_NEWFONT
                }
                _ => 0,
            }
        }
        _ => 0,
    }
}

/// The tool [`WindowState::tooltip`] added to `window`, over `rect`.
fn tool_info(window: Handle, rect: Rect, text: *mut u16) -> ToolInfo {
    ToolInfo {
        // Without `lpReserved`, which comctl32 before 6 refuses.
        size: (size_of::<ToolInfo>() - size_of::<usize>()) as u32,
        flags: TTF_SUBCLASS,
        window,
        id: ID_CRASH_REPORTS,
        rect,
        instance: 0,
        text,
        lparam: 0,
        reserved: null_mut(),
    }
}

/// Move tooltip `tip`'s place in `window` to `rect`; nothing without a tip.
unsafe fn place_tip(tip: Handle, window: Handle, rect: Rect) {
    if tip != 0 {
        let tool = tool_info(window, rect, null_mut());
        SendMessageW(tip, TTM_NEWTOOLRECTW, 0, &tool as *const ToolInfo as isize);
    }
}

fn pixel(scale: f64, logical: i32) -> i32 {
    (f64::from(logical) * scale).round() as i32
}

/// Fill the Upscaler list for a world `traced` or not, showing `choice` as
/// [`shown_upscaler`] does.
unsafe fn fill_upscalers(
    control: Handle,
    traced: bool,
    choice: inf_game::modern_settings::Upscaler,
    support: inf_game::modern_settings::ModernSupport,
) {
    let listed = listed_upscalers(traced, support);
    SendMessageW(control, CB_RESETCONTENT, 0, 0);
    for (_, label) in &listed {
        SendMessageW(control, CB_ADDSTRING, 0, wide(*label).as_ptr() as isize);
    }
    let shown = shown_upscaler(traced, choice, support);
    let index = listed
        .iter()
        .position(|&(listed, _)| listed == shown)
        .unwrap_or(0);
    SendMessageW(control, CB_SETCURSEL, index, 0);
}

unsafe fn renderer_choice(control: Handle) -> RendererChoice {
    RENDERERS[combo_selection(control).min(RENDERERS.len() - 1)].0
}

/// The Filtering list `renderer` draws (Point and Bilinear, and with
/// Vulkan Trilinear and Anisotropic 2x to 16x), showing `filtering` as the
/// renderer draws it: a Vulkan choice under another renderer shows as
/// Bilinear and stays the pending choice.
unsafe fn fill_filtering(control: Handle, renderer: RendererChoice, filtering: u32) {
    use inf_game::frontend_video::{filtering_text, FILTERING_RETAIL_MOST, FILTERING_VULKAN_MOST};
    let most = if renderer == RendererChoice::Vulkan {
        FILTERING_VULKAN_MOST
    } else {
        FILTERING_RETAIL_MOST
    };
    SendMessageW(control, CB_RESETCONTENT, 0, 0);
    for level in 0..=most {
        // The English text, Latin-1 bytes as the game's.
        let label: String = filtering_text(level, 0)
            .into_iter()
            .map(char::from)
            .collect();
        SendMessageW(control, CB_ADDSTRING, 0, wide(label).as_ptr() as isize);
    }
    SendMessageW(control, CB_SETCURSEL, filtering.min(most) as usize, 0);
}

/// The Resolution row for `display`'s mode, with its entry selected: the
/// size itself when listed, else the entry the game would start with.
/// Borderless shows the desktop it covers and cannot change.
unsafe fn fill_resolutions(control: Handle, modes: &MonitorModes, display: DisplaySelection) {
    SendMessageW(control, CB_RESETCONTENT, 0, 0);
    let sizes = modes.menu_sizes(display.mode);
    // Largest first, so 4K sits on top; the game still steps the ascending
    // row underneath.
    for [width, height] in sizes.iter().rev() {
        SendMessageW(
            control,
            CB_ADDSTRING,
            0,
            wide(format!("{width} x {height}")).as_ptr() as isize,
        );
    }
    let current = display.resolution(modes.desktop);
    let selected = sizes
        .iter()
        .rev()
        .position(|&size| size == current)
        .or_else(|| {
            let resolved = modes.resolve(display.mode, current)?;
            sizes.iter().rev().position(|&size| size == resolved)
        });
    if let Some(index) = selected {
        SendMessageW(control, CB_SETCURSEL, index, 0);
    }
    EnableWindow(
        control,
        i32::from(display.mode != DisplayMode::Borderless && !sizes.is_empty()),
    );
}

/// What the primary monitor offers; the game opens there unless its Video
/// menu chose another. Its 15- to 32-bit modes and the desktop, in physical
/// pixels whatever the thread's DPI awareness.
unsafe fn primary_monitor_modes() -> MonitorModes {
    let mut monitor: MonitorInfo = zeroed();
    monitor.size = size_of::<MonitorInfo>() as u32;
    let primary = MonitorFromPoint(Point::default(), MONITOR_DEFAULTTOPRIMARY);
    if GetMonitorInfoW(primary, &mut monitor) == 0 {
        return MonitorModes::default();
    }
    let device = monitor.device.as_ptr();
    let mode = |index: u32| {
        let mut settings: DevMode = zeroed();
        settings.size = size_of::<DevMode>() as u16;
        (EnumDisplaySettingsW(device, index, &mut settings) != 0).then_some(settings)
    };
    let desktop =
        mode(ENUM_CURRENT_SETTINGS).map(|settings| [settings.pels_width, settings.pels_height]);
    let reported = (0..)
        .map_while(mode)
        .filter(|settings| matches!(settings.bits_per_pel, 15 | 16 | 24 | 32))
        .map(|settings| [settings.pels_width, settings.pels_height]);
    MonitorModes::new(desktop, reported)
}

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_string()).collect()
}

/// An empty directory has many issues; keep the message box on screen. The
/// main window's scrolling list keeps them all.
fn popup_description(report: &InstallationReport) -> String {
    let description = report.description();
    let lines: Vec<&str> = description.lines().collect();
    if lines.len() <= 12 {
        description.replace('\n', "\r\n")
    } else {
        format!(
            "{}\r\n\r\n{} more lines are in the main window's list.",
            lines[..12].join("\r\n"),
            lines.len() - 12
        )
    }
}

unsafe fn combo_selection(control: Handle) -> usize {
    SendMessageW(control, CB_GETCURSEL, 0, 0).max(0) as usize
}

unsafe fn slider_position(control: Handle) -> u32 {
    SendMessageW(control, TBM_GETPOS, 0, 0).max(0) as u32
}

unsafe fn checked(control: Handle) -> bool {
    SendMessageW(control, BM_GETCHECK, 0, 0) == 1
}

/// The disc image for Extract music: its `.ccd` or `.cue`, or the `.img` or
/// `.bin` beside one.
unsafe fn choose_image(owner: Handle) -> Result<Option<PathBuf>, String> {
    let mut buffer = vec![0u16; 32768];
    let filter: Vec<u16> =
        "Disc images (*.ccd;*.cue;*.img;*.bin;*.iso)\0*.ccd;*.cue;*.img;*.bin;*.iso\0All files (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
    let title = wide("Select the Infestation disc image (CloneCD .ccd, BIN/CUE .cue or .iso)");
    let mut request: OpenFileName = zeroed();
    request.size = size_of::<OpenFileName>() as u32;
    request.owner = owner;
    request.filter = filter.as_ptr();
    request.filter_index = 1;
    request.file = buffer.as_mut_ptr();
    request.max_file = buffer.len() as u32;
    request.title = title.as_ptr();
    // Explorer style; the file and path must exist; no read-only box; keep
    // the working directory.
    request.flags = 0x0008_180c;
    let selected = GetOpenFileNameW(&mut request);
    redraw_after_dialog(owner);
    if selected != 0 {
        let length = buffer
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(buffer.len());
        return Ok(Some(PathBuf::from(OsString::from_wide(&buffer[..length]))));
    }
    match CommDlgExtendedError() {
        0 => Ok(None),
        error => Err(format!(
            "The file chooser failed (Windows error {error:#x})."
        )),
    }
}

unsafe extern "system" fn browse_callback(
    window: Handle,
    message: u32,
    _lparam: isize,
    initial: isize,
) -> i32 {
    // BFFM_INITIALIZED: select the initial folder (BFFM_SETSELECTIONW).
    if message == 1 && initial != 0 {
        SendMessageW(window, 0x0467, 1, initial);
    }
    0
}

unsafe fn choose_folder(owner: Handle, prompt: &str, initial: Option<&Path>) -> Option<PathBuf> {
    let title = wide(prompt);
    let initial = initial.map(wide);
    let mut display_name = vec![0u16; 32768];
    let mut info = BrowseInfo {
        owner,
        root: null(),
        display_name: display_name.as_mut_ptr(),
        title: title.as_ptr(),
        // File-system folders, an edit box and the resizable dialog.
        flags: 0x0051,
        callback: Some(browse_callback),
        parameter: initial.as_ref().map_or(0, |value| value.as_ptr() as isize),
        image: 0,
    };
    let id = SHBrowseForFolderW(&mut info);
    redraw_after_dialog(owner);
    if id.is_null() {
        return None;
    }
    let mut path = vec![0u16; 32768];
    let success = SHGetPathFromIDListEx(id, path.as_mut_ptr(), path.len() as u32, 0);
    CoTaskMemFree(id);
    if success == 0 {
        return None;
    }
    let length = path
        .iter()
        .position(|&value| value == 0)
        .unwrap_or(path.len());
    Some(PathBuf::from(OsString::from_wide(&path[..length])))
}

#[cfg(test)]
mod layout_tests {
    use super::*;

    /// The fix boxes fill the right column beside the left one, with or
    /// without the Vulkan group, and the rows below follow the columns.
    #[test]
    fn the_fix_boxes_fill_the_right_column() {
        for lift in [0, VULKAN_GROUP_LIFT] {
            let fixes = COLUMN_BOTTOM - lift - COLUMN_TOP - GROUP_GAP - CHEATS_BOX_HEIGHT;
            // The Fixes list shows at least ten rows' height of 17 px.
            assert!(fixes - FIX_LIST_OFFSET - FIX_LIST_MARGIN >= 10 * 17);
        }
        // The Cheats list shows all its rows.
        assert!(
            CHEATS_BOX_HEIGHT - FIX_LIST_OFFSET - FIX_LIST_MARGIN
                >= (FIXES - BUG_FIX_ROWS) as i32 * 17
        );
        assert_eq!(SKIP_TOP, COLUMN_BOTTOM + 8);
        // The window holds the buttons with the designed margin.
        assert_eq!(OPTIONS_SIZE[1], BUTTON_TOP + 32 + 8);
        let lists = [1, 2];
        assert_eq!(fix_slot(lists, BUG_FIX_ROWS - 1), (1, BUG_FIX_ROWS - 1));
        assert_eq!(fix_slot(lists, BUG_FIX_ROWS), (2, 0));
        assert_eq!(fix_slot(lists, FIXES - 1), (2, FIXES - 1 - BUG_FIX_ROWS));
    }
}
