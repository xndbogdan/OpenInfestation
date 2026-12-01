//! Minimal Win32 declarations for the launcher, after the V2000 port's.
//! Handle ownership stays in `native`: each window, font and brush has one
//! explicit lifetime there.

#![allow(non_snake_case, dead_code)]

use std::ffi::c_void;

/// A Win32 handle (window, brush, font or device context).
pub type Handle = isize;
/// The signature of a Win32 window procedure.
pub type WindowProc = unsafe extern "system" fn(Handle, u32, usize, isize) -> isize;

/// Win32 `POINT`: a position in pixels.
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

/// Win32 `RECT`: a rectangle in pixels.
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// `MONITORINFOEXW`.
#[repr(C)]
pub struct MonitorInfo {
    pub size: u32,
    pub monitor: Rect,
    pub work: Rect,
    pub flags: u32,
    pub device: [u16; 32],
}

/// `DEVMODEW`, display fields.
#[repr(C)]
pub struct DevMode {
    pub device_name: [u16; 32],
    pub spec_version: u16,
    pub driver_version: u16,
    pub size: u16,
    pub driver_extra: u16,
    pub fields: u32,
    pub position: Point,
    pub display_orientation: u32,
    pub display_fixed_output: u32,
    pub color: i16,
    pub duplex: i16,
    pub y_resolution: i16,
    pub tt_option: i16,
    pub collate: i16,
    pub form_name: [u16; 32],
    pub log_pixels: u16,
    pub bits_per_pel: u32,
    pub pels_width: u32,
    pub pels_height: u32,
    pub display_flags: u32,
    pub display_frequency: u32,
    pub icm_method: u32,
    pub icm_intent: u32,
    pub media_type: u32,
    pub dither_type: u32,
    pub reserved_1: u32,
    pub reserved_2: u32,
    pub panning_width: u32,
    pub panning_height: u32,
}

const _: () = assert!(std::mem::size_of::<DevMode>() == 220);
const _: () = assert!(std::mem::size_of::<MonitorInfo>() == 104);

/// Win32 `WNDCLASSEXW`: describes a window class to register.
#[repr(C)]
pub struct WindowClass {
    pub size: u32,
    pub style: u32,
    pub procedure: Option<WindowProc>,
    pub class_extra: i32,
    pub window_extra: i32,
    pub instance: Handle,
    pub icon: Handle,
    pub cursor: Handle,
    pub background: Handle,
    pub menu_name: *const u16,
    pub class_name: *const u16,
    pub small_icon: Handle,
}

/// Win32 `MSG`: one message from the window message queue.
#[repr(C)]
#[derive(Default)]
pub struct Message {
    pub window: Handle,
    pub message: u32,
    pub wparam: usize,
    pub lparam: isize,
    pub time: u32,
    pub point: Point,
    pub private: u32,
}

/// Win32 `CREATESTRUCTW`: the parameters a window is created with.
#[repr(C)]
pub struct CreateStruct {
    pub parameter: *mut c_void,
    pub instance: Handle,
    pub menu: Handle,
    pub parent: Handle,
    pub height: i32,
    pub width: i32,
    pub y: i32,
    pub x: i32,
    pub style: i32,
    pub name: *const u16,
    pub class: *const u16,
    pub extended_style: u32,
}

/// Win32 `PAINTSTRUCT`: the drawing information for one paint.
#[repr(C)]
pub struct PaintStruct {
    pub dc: Handle,
    pub erase: i32,
    pub paint: Rect,
    pub restore: i32,
    pub increment: i32,
    pub reserved: [u8; 32],
}

/// `BITMAPINFOHEADER`.
#[repr(C)]
#[derive(Default)]
pub struct BitmapInfoHeader {
    pub size: u32,
    pub width: i32,
    pub height: i32,
    pub planes: u16,
    pub bit_count: u16,
    pub compression: u32,
    pub image_size: u32,
    pub x_pixels_per_meter: i32,
    pub y_pixels_per_meter: i32,
    pub colors_used: u32,
    pub colors_important: u32,
}

/// `BITMAPINFO` with its one-entry colour table.
#[repr(C)]
pub struct BitmapInfo {
    pub header: BitmapInfoHeader,
    pub colors: [u32; 1],
}

/// `OPENFILENAMEW`, for Extract music's disc image.
#[repr(C)]
pub struct OpenFileName {
    pub size: u32,
    pub owner: Handle,
    pub instance: Handle,
    pub filter: *const u16,
    pub custom_filter: *mut u16,
    pub max_custom_filter: u32,
    pub filter_index: u32,
    pub file: *mut u16,
    pub max_file: u32,
    pub file_title: *mut u16,
    pub max_file_title: u32,
    pub initial_directory: *const u16,
    pub title: *const u16,
    pub flags: u32,
    pub file_offset: u16,
    pub file_extension: u16,
    pub default_extension: *const u16,
    pub custom_data: isize,
    pub hook: *const c_void,
    pub template_name: *const u16,
    pub reserved: *mut c_void,
    pub reserved_count: u32,
    pub extended_flags: u32,
}

/// The signature of the folder browser's callback.
pub type BrowseCallback = unsafe extern "system" fn(Handle, u32, isize, isize) -> i32;

/// Win32 `BROWSEINFOW`: options for the folder browser dialog.
#[repr(C)]
pub struct BrowseInfo {
    pub owner: Handle,
    pub root: *const c_void,
    pub display_name: *mut u16,
    pub title: *const u16,
    pub flags: u32,
    pub callback: Option<BrowseCallback>,
    pub parameter: isize,
    pub image: i32,
}

#[link(name = "user32")]
unsafe extern "system" {
    /// Win32 `RegisterClassExW`.
    pub fn RegisterClassExW(class: *const WindowClass) -> u16;
    /// Win32 `CreateWindowExW`.
    pub fn CreateWindowExW(
        extended: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: Handle,
        menu: Handle,
        instance: Handle,
        parameter: *mut c_void,
    ) -> Handle;
    /// Win32 `DefWindowProcW`.
    pub fn DefWindowProcW(window: Handle, message: u32, wparam: usize, lparam: isize) -> isize;
    /// Win32 `DestroyWindow`.
    pub fn DestroyWindow(window: Handle) -> i32;
    /// Win32 `ShowWindow`.
    pub fn ShowWindow(window: Handle, command: i32) -> i32;
    /// Linked as `SetWindowPos`: this toolchain's user32 import library
    /// carries only the undecorated alias, and the call takes no strings,
    /// so the A/W split does not exist for it.
    #[link_name = "SetWindowPos"]
    pub fn SetWindowPosW(
        window: Handle,
        after: Handle,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        flags: u32,
    ) -> i32;
    /// Win32 `UpdateWindow`.
    pub fn UpdateWindow(window: Handle) -> i32;
    /// Win32 `GetMessageW`.
    pub fn GetMessageW(message: *mut Message, window: Handle, minimum: u32, maximum: u32) -> i32;
    /// Win32 `TranslateMessage`.
    pub fn TranslateMessage(message: *const Message) -> i32;
    /// Win32 `DispatchMessageW`.
    pub fn DispatchMessageW(message: *const Message) -> isize;
    /// Win32 `IsDialogMessageW`.
    pub fn IsDialogMessageW(window: Handle, message: *mut Message) -> i32;
    /// Win32 `PostQuitMessage`.
    pub fn PostQuitMessage(code: i32);
    /// Win32 `SetWindowLongPtrW`.
    pub fn SetWindowLongPtrW(window: Handle, index: i32, value: isize) -> isize;
    /// Win32 `GetWindowLongPtrW`.
    pub fn GetWindowLongPtrW(window: Handle, index: i32) -> isize;
    /// Win32 `SetWindowTextW`.
    pub fn SetWindowTextW(window: Handle, text: *const u16) -> i32;
    /// Win32 `EnableWindow`.
    pub fn EnableWindow(window: Handle, enabled: i32) -> i32;
    /// Win32 `IsWindow`.
    pub fn IsWindow(window: Handle) -> i32;
    /// Win32 `GetWindow`.
    pub fn GetWindow(window: Handle, command: u32) -> Handle;
    /// Win32 `InvalidateRect`.
    pub fn InvalidateRect(window: Handle, rect: *const Rect, erase: i32) -> i32;
    /// Win32 `SetFocus`.
    pub fn SetFocus(window: Handle) -> Handle;
    /// Win32 `GetSysColor`.
    pub fn GetSysColor(index: i32) -> u32;
    /// Win32 `SendMessageW`.
    pub fn SendMessageW(window: Handle, message: u32, wparam: usize, lparam: isize) -> isize;
    /// Win32 `SetTimer`.
    pub fn SetTimer(window: Handle, id: usize, milliseconds: u32, callback: *const c_void)
        -> usize;
    /// Win32 `KillTimer`.
    pub fn KillTimer(window: Handle, id: usize) -> i32;
    /// Win32 `MessageBoxW`.
    pub fn MessageBoxW(owner: Handle, text: *const u16, title: *const u16, flags: u32) -> i32;
    /// Win32 `LoadCursorW`.
    pub fn LoadCursorW(instance: Handle, name: *const u16) -> Handle;
    /// Win32 `LoadIconW`.
    pub fn LoadIconW(instance: Handle, name: *const u16) -> Handle;
    /// Win32 `AdjustWindowRectEx`.
    pub fn AdjustWindowRectEx(rect: *mut Rect, style: u32, menu: i32, extended: u32) -> i32;
    /// Win32 `GetSystemMetrics`.
    pub fn GetSystemMetrics(index: i32) -> i32;
    /// Win32 `GetDpiForSystem`.
    pub fn GetDpiForSystem() -> u32;
    /// Win32 `SetThreadDpiAwarenessContext`.
    pub fn SetThreadDpiAwarenessContext(context: isize) -> isize;
    /// Win32 `SetProcessDPIAware`.
    pub fn SetProcessDPIAware() -> i32;
    /// Win32 `MonitorFromPoint`.
    pub fn MonitorFromPoint(point: Point, flags: u32) -> Handle;
    /// Win32 `GetMonitorInfoW`.
    pub fn GetMonitorInfoW(monitor: Handle, info: *mut MonitorInfo) -> i32;
    /// Win32 `EnumDisplaySettingsW`.
    pub fn EnumDisplaySettingsW(device: *const u16, mode: u32, settings: *mut DevMode) -> i32;
    /// Win32 `BeginPaint`.
    pub fn BeginPaint(window: Handle, paint: *mut PaintStruct) -> Handle;
    /// Win32 `EndPaint`.
    pub fn EndPaint(window: Handle, paint: *const PaintStruct) -> i32;
    /// Win32 `FillRect`.
    pub fn FillRect(dc: Handle, rect: *const Rect, brush: Handle) -> i32;
    /// Win32 `DrawEdge`.
    pub fn DrawEdge(dc: Handle, rect: *mut Rect, edge: u32, flags: u32) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    /// Win32 `GetModuleHandleW`.
    pub fn GetModuleHandleW(name: *const u16) -> Handle;
    /// Win32 `GetProcAddress`.
    pub fn GetProcAddress(module: Handle, name: *const u8) -> *mut c_void;
    /// Win32 `GetLastError`.
    pub fn GetLastError() -> u32;
    /// Win32 `AttachConsole`.
    pub fn AttachConsole(process: u32) -> i32;
    /// Win32 `GetStdHandle`.
    pub fn GetStdHandle(identifier: u32) -> *mut c_void;
    /// Win32 `SetStdHandle`.
    pub fn SetStdHandle(identifier: u32, handle: *mut c_void) -> i32;
    /// Win32 `GetFileType`.
    pub fn GetFileType(handle: *mut c_void) -> u32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    /// Win32 `CreateFontW`.
    pub fn CreateFontW(
        height: i32,
        width: i32,
        angle: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strike: u32,
        charset: u32,
        output: u32,
        clipping: u32,
        quality: u32,
        family: u32,
        face: *const u16,
    ) -> Handle;
    /// Win32 `CreateSolidBrush`.
    pub fn CreateSolidBrush(color: u32) -> Handle;
    /// Win32 `DeleteObject`.
    pub fn DeleteObject(object: Handle) -> i32;
    /// Win32 `CreateCompatibleDC`.
    pub fn CreateCompatibleDC(dc: Handle) -> Handle;
    /// Win32 `CreateCompatibleBitmap`.
    pub fn CreateCompatibleBitmap(dc: Handle, width: i32, height: i32) -> Handle;
    /// Win32 `SelectObject`.
    pub fn SelectObject(dc: Handle, object: Handle) -> Handle;
    /// Win32 `DeleteDC`.
    pub fn DeleteDC(dc: Handle) -> i32;
    /// Win32 `BitBlt`.
    pub fn BitBlt(
        dc: Handle,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        source: Handle,
        source_x: i32,
        source_y: i32,
        operation: u32,
    ) -> i32;
    /// Win32 `StretchDIBits`.
    pub fn StretchDIBits(
        dc: Handle,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        source_x: i32,
        source_y: i32,
        source_width: i32,
        source_height: i32,
        pixels: *const c_void,
        info: *const BitmapInfo,
        usage: u32,
        operation: u32,
    ) -> i32;
    /// Win32 `SetStretchBltMode`.
    pub fn SetStretchBltMode(dc: Handle, mode: i32) -> i32;
    /// Win32 `SetBrushOrgEx`.
    pub fn SetBrushOrgEx(dc: Handle, x: i32, y: i32, previous: *mut Point) -> i32;
}

#[link(name = "shell32")]
unsafe extern "system" {
    /// Win32 `SHBrowseForFolderW`.
    pub fn SHBrowseForFolderW(info: *mut BrowseInfo) -> *mut c_void;
    /// Win32 `SHGetPathFromIDListEx`.
    pub fn SHGetPathFromIDListEx(id: *const c_void, path: *mut u16, length: u32, flags: u32)
        -> i32;
}

#[link(name = "comdlg32")]
unsafe extern "system" {
    /// Win32 `GetOpenFileNameW`.
    pub fn GetOpenFileNameW(file: *mut OpenFileName) -> i32;
    /// Win32 `CommDlgExtendedError`.
    pub fn CommDlgExtendedError() -> u32;
}

#[link(name = "ole32")]
unsafe extern "system" {
    /// Win32 `CoInitializeEx`.
    pub fn CoInitializeEx(reserved: *mut c_void, mode: u32) -> i32;
    /// Win32 `CoUninitialize`.
    pub fn CoUninitialize();
    /// Win32 `CoTaskMemFree`.
    pub fn CoTaskMemFree(memory: *mut c_void);
}

#[link(name = "uxtheme")]
unsafe extern "system" {
    /// Win32 `SetWindowTheme`.
    pub fn SetWindowTheme(window: Handle, app: *const u16, classes: *const u16) -> i32;
}

/// `TOOLINFOW`.
#[repr(C)]
pub struct ToolInfo {
    pub size: u32,
    pub flags: u32,
    pub window: Handle,
    pub id: usize,
    pub rect: Rect,
    pub instance: Handle,
    pub text: *mut u16,
    pub lparam: isize,
    pub reserved: *mut c_void,
}

/// `INITCOMMONCONTROLSEX`.
#[repr(C)]
pub struct InitCommonControls {
    pub size: u32,
    pub classes: u32,
}

#[link(name = "comctl32")]
unsafe extern "system" {
    /// Win32 `InitCommonControlsEx`.
    pub fn InitCommonControlsEx(init: *const InitCommonControls) -> i32;
}
