use std::{
    collections::{HashMap, HashSet},
    ffi::c_void,
    mem::{align_of, size_of},
    path::Path,
    ptr,
    sync::{LazyLock, Mutex, OnceLock, PoisonError},
};

use base64::{engine::general_purpose::STANDARD, Engine};
use windows_sys::core::{IUnknown_Vtbl, GUID, HRESULT, PWSTR};
use windows_sys::Win32::{
    Devices::Display::{
        DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig,
        DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
        DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO,
        DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SOURCE_DEVICE_NAME,
        QDC_ONLY_ACTIVE_PATHS,
    },
    Foundation::{CloseHandle, GetLastError, ERROR_ACCESS_DENIED, HANDLE, HGLOBAL, HWND, RECT},
    Graphics::{
        Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST},
        GdiPlus::{
            GdipCreateBitmapFromHICON, GdipDisposeImage, GdipSaveImageToStream, GdiplusShutdown,
            GdiplusStartup, GdiplusStartupInput, GpBitmap, GpImage, Ok as GDIP_OK,
        },
    },
    Media::Audio::{eRender, AudioSessionStateActive, AudioSessionStateInactive},
    Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
    System::{
        Com::StructuredStorage::{CreateStreamOnHGlobal, GetHGlobalFromStream},
        Com::{STATFLAG_NONAME, STATSTG},
        Memory::{GlobalLock, GlobalSize, GlobalUnlock},
        Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION},
    },
    UI::{
        Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_SMALLICON},
        WindowsAndMessaging::{
            DestroyIcon, GetClassNameW, GetClientRect, GetShellWindow, GetWindowLongPtrW,
            GetWindowRect, GetWindowTextW, IsWindow, IsWindowVisible, GWL_EXSTYLE, HICON,
            WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
        },
    },
};

use super::{
    com::{
        active_audio_endpoint_devices, com_vtbl, create_mm_device_enumerator,
        for_each_process_audio_session, release_com, string_from_cotaskmem_pwstr, succeeded,
        ComApartment,
    },
    valid_capture_dimensions,
    windows::{monitor_info_ex, wide_array_to_string},
    DetectedGame, GameDetection,
};
use crate::agent::game_matching::clean_user_facing_process_name;
use crate::types::{RecordingSettings, VideoDimensions};

const PNG_ENCODER_CLSID: GUID = GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e);

#[derive(Clone)]
pub(super) struct AudioSessionProcess {
    pub(super) display_name: Option<String>,
}

pub(super) struct WindowInfo {
    pub(super) title: Option<String>,
    pub(super) class_name: Option<String>,
    pub(super) window: String,
}

pub(super) struct AudioWindowContext {
    pub(super) process_ids: HashSet<u32>,
    pub(super) windows: HashMap<u32, WindowInfo>,
}

pub(super) struct GameWindowContext<'a> {
    pub(super) foreground_hwnd: Option<HWND>,
    pub(super) foreground_process_id: Option<u32>,
    pub(super) settings: &'a RecordingSettings,
    pub(super) candidates: Vec<GameDetection>,
    pub(super) snapshot_executables: Option<HashMap<u32, String>>,
}

#[repr(C)]
#[allow(non_snake_case)]
struct IAudioSessionControlVtbl {
    base: IUnknown_Vtbl,
    GetState: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
    GetDisplayName: unsafe extern "system" fn(*mut c_void, *mut PWSTR) -> HRESULT,
    SetDisplayName: usize,
    GetIconPath: usize,
    SetIconPath: usize,
    GetGroupingParam: usize,
    SetGroupingParam: usize,
    RegisterAudioSessionNotification: usize,
    UnregisterAudioSessionNotification: usize,
}

#[repr(C)]
#[allow(non_snake_case)]
struct IStreamVtbl {
    base: IUnknown_Vtbl,
    Read: usize,
    Write: usize,
    Seek: usize,
    SetSize: usize,
    CopyTo: usize,
    Commit: usize,
    Revert: usize,
    LockRegion: usize,
    UnlockRegion: usize,
    Stat: unsafe extern "system" fn(*mut c_void, *mut STATSTG, i32) -> HRESULT,
    Clone: usize,
}

pub(super) fn active_audio_sessions() -> HashMap<u32, AudioSessionProcess> {
    let Some(_com) = ComApartment::initialize() else {
        return HashMap::new();
    };
    // SAFETY: COM stays initialized until `_com` drops, after every
    // interface the enumeration creates.
    unsafe { enumerate_active_audio_sessions() }.unwrap_or_default()
}

unsafe fn enumerate_active_audio_sessions() -> Option<HashMap<u32, AudioSessionProcess>> {
    let enumerator = create_mm_device_enumerator()?;
    let mut sessions = HashMap::new();
    for device in active_audio_endpoint_devices(&enumerator, eRender)? {
        for_each_process_audio_session(&device, |control, process_id| {
            if !audio_session_is_capturable(control.as_ptr()) {
                return;
            }
            let display_name = session_display_name(control.as_ptr());
            sessions
                .entry(process_id)
                .and_modify(|session: &mut AudioSessionProcess| {
                    if session.display_name.is_none() {
                        session.display_name = display_name.clone();
                    }
                })
                .or_insert(AudioSessionProcess { display_name });
        });
    }

    Some(sessions)
}

/// Active sessions are rendering right now; inactive ones hold an open
/// render stream that is momentarily silent — e.g. a voice call where
/// nobody is talking. Both belong in the capturable application list;
/// only expired sessions are gone for good.
unsafe fn audio_session_is_capturable(control: *mut c_void) -> bool {
    let mut state = 0i32;
    let control_vtbl = com_vtbl::<IAudioSessionControlVtbl>(control);
    succeeded(((*control_vtbl).GetState)(control, &mut state))
        && (state == AudioSessionStateActive || state == AudioSessionStateInactive)
}

unsafe fn session_display_name(control: *mut c_void) -> Option<String> {
    let control_vtbl = com_vtbl::<IAudioSessionControlVtbl>(control);
    let mut raw: PWSTR = ptr::null_mut();
    if !succeeded(((*control_vtbl).GetDisplayName)(control, &mut raw)) {
        return None;
    }
    string_from_cotaskmem_pwstr(raw)
}

/// Icon data URLs by lowercased executable path, misses included. Game
/// detection asks for the matched game's icon on every tick, and the process
/// and audio-application lists ask for every entry on each refresh.
static APPLICATION_ICONS: LazyLock<Mutex<HashMap<String, Option<String>>>> =
    LazyLock::new(Mutex::default);
/// Short-lived processes (installers, updaters) add paths that never come
/// back; start over rather than grow without bound.
const APPLICATION_ICON_CACHE_LIMIT: usize = 512;

pub(super) fn application_icon_data_url(path: &str) -> Option<String> {
    let key = path.to_ascii_lowercase();
    let mut icons = APPLICATION_ICONS
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if let Some(icon) = icons.get(&key) {
        return icon.clone();
    }
    let icon = load_application_icon_data_url(path);
    if icons.len() >= APPLICATION_ICON_CACHE_LIMIT {
        icons.clear();
    }
    icons.insert(key, icon.clone());
    icon
}

fn load_application_icon_data_url(path: &str) -> Option<String> {
    // SAFETY: The path is NUL-terminated and outlives the call, and the icon
    // SHGetFileInfoW returns is destroyed after it has been encoded.
    unsafe {
        let mut info = SHFILEINFOW::default();
        let path = wide_null(path);
        let result = SHGetFileInfoW(
            path.as_ptr(),
            0,
            &mut info,
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_SMALLICON,
        );
        if result == 0 || info.hIcon.is_null() {
            return None;
        }

        let icon_url = icon_png_data_url(info.hIcon);
        DestroyIcon(info.hIcon);
        icon_url
    }
}

unsafe fn icon_png_data_url(hicon: HICON) -> Option<String> {
    let mut token = 0usize;
    let input = GdiplusStartupInput {
        GdiplusVersion: 1,
        DebugEventCallback: 0,
        SuppressBackgroundThread: 0,
        SuppressExternalCodecs: 0,
    };
    if GdiplusStartup(&mut token, &input, ptr::null_mut()) != GDIP_OK {
        return None;
    }

    let result = icon_png_data_url_inner(hicon);
    GdiplusShutdown(token);
    result
}

unsafe fn icon_png_data_url_inner(hicon: HICON) -> Option<String> {
    let mut bitmap: *mut GpBitmap = ptr::null_mut();
    if GdipCreateBitmapFromHICON(hicon, &mut bitmap) != GDIP_OK || bitmap.is_null() {
        return None;
    }

    let result = gdiplus_image_png_data_url(bitmap.cast::<GpImage>());
    GdipDisposeImage(bitmap.cast::<GpImage>());
    result
}

unsafe fn gdiplus_image_png_data_url(image: *mut GpImage) -> Option<String> {
    let mut stream: *mut c_void = ptr::null_mut();
    if !succeeded(CreateStreamOnHGlobal(ptr::null_mut(), 1, &mut stream)) || stream.is_null() {
        return None;
    }

    let result = save_image_stream_to_png_data_url(image, stream);
    release_com(stream);
    result
}

unsafe fn save_image_stream_to_png_data_url(
    image: *mut GpImage,
    stream: *mut c_void,
) -> Option<String> {
    if GdipSaveImageToStream(image, stream, &PNG_ENCODER_CLSID, ptr::null()) != GDIP_OK {
        return None;
    }

    let mut hglobal: HGLOBAL = ptr::null_mut();
    if !succeeded(GetHGlobalFromStream(stream, &mut hglobal)) || hglobal.is_null() {
        return None;
    }

    let size = stream_size(stream)
        .filter(|size| *size > 0)
        .unwrap_or_else(|| GlobalSize(hglobal));
    if size == 0 {
        return None;
    }

    let locked = GlobalLock(hglobal);
    if locked.is_null() {
        return None;
    }
    let encoded = STANDARD.encode(std::slice::from_raw_parts(locked.cast::<u8>(), size));
    GlobalUnlock(hglobal);

    Some(format!("data:image/png;base64,{encoded}"))
}

unsafe fn stream_size(stream: *mut c_void) -> Option<usize> {
    let stream_vtbl = com_vtbl::<IStreamVtbl>(stream);
    let mut stat = STATSTG::default();
    if !succeeded(((*stream_vtbl).Stat)(stream, &mut stat, STATFLAG_NONAME)) {
        return None;
    }
    usize::try_from(stat.cbSize).ok()
}

pub(super) fn process_executable(path: Option<&str>) -> Option<String> {
    path.and_then(|path| Path::new(path).file_name())
        .map(|name| name.to_string_lossy().into_owned())
}

fn wide_null(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

pub(super) unsafe fn is_capturable_application_window(hwnd: HWND) -> bool {
    if hwnd.is_null()
        || IsWindow(hwnd) == 0
        || IsWindowVisible(hwnd) == 0
        || hwnd == GetShellWindow()
    {
        return false;
    }

    let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    ex_style & WS_EX_TOOLWINDOW == 0 || ex_style & WS_EX_APPWINDOW != 0
}

pub(super) fn looks_like_audio_application(
    title: &str,
    class_name: Option<&str>,
    executable: Option<&str>,
) -> bool {
    let has_identity = !title.trim().is_empty()
        || class_name.is_some_and(|class_name| !class_name.trim().is_empty())
        || executable.is_some_and(|executable| !executable.trim().is_empty());
    if !has_identity {
        return false;
    }

    let executable = executable.unwrap_or_default().to_ascii_lowercase();
    let class_name = class_name.unwrap_or_default().to_ascii_lowercase();
    if executable == "alloy.exe" || executable == "alloy-desktop.exe" {
        return false;
    }

    let blocked = [
        "alloy-agent.exe",
        "dwm.exe",
        "explorer.exe",
        "applicationframehost.exe",
        "shellexperiencehost.exe",
        "startmenuexperiencehost.exe",
        "searchhost.exe",
        "textinputhost.exe",
    ];

    !blocked
        .iter()
        .any(|blocked| executable == *blocked || class_name.contains(blocked))
}

pub(in crate::agent) fn application_display_name(path: &str) -> Option<String> {
    file_version_string(path, "ProductName")
        .or_else(|| file_version_string(path, "FileDescription"))
        .and_then(|name| clean_user_facing_process_name(&name))
}

fn file_version_string(path: &str, key: &str) -> Option<String> {
    unsafe {
        let path = wide_null(path);
        let mut handle = 0u32;
        let size = GetFileVersionInfoSizeW(path.as_ptr(), &mut handle);
        if size == 0 {
            return None;
        }

        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(path.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
            return None;
        }

        for translation in file_version_translations(&data) {
            let query = wide_null(&format!(
                "\\StringFileInfo\\{:04x}{:04x}\\{key}",
                translation.language, translation.code_page
            ));
            if let Some(value) = version_query_string(&data, &query) {
                return Some(value);
            }
        }

        for query in [
            format!("\\StringFileInfo\\040904b0\\{key}"),
            format!("\\StringFileInfo\\040904e4\\{key}"),
        ] {
            let query = wide_null(&query);
            if let Some(value) = version_query_string(&data, &query) {
                return Some(value);
            }
        }

        None
    }
}

#[derive(Clone, Copy)]
struct VersionTranslation {
    language: u16,
    code_page: u16,
}

unsafe fn file_version_translations(data: &[u8]) -> Vec<VersionTranslation> {
    let query = wide_null("\\VarFileInfo\\Translation");
    let mut buffer: *mut c_void = ptr::null_mut();
    let mut len = 0u32;
    if VerQueryValueW(data.as_ptr().cast(), query.as_ptr(), &mut buffer, &mut len) == 0
        || buffer.is_null()
        || len < 4
    {
        return Vec::new();
    }

    let count = (len / 4) as usize;
    let raw = std::slice::from_raw_parts(buffer.cast::<u16>(), count * 2);
    raw.as_chunks::<2>()
        .0
        .iter()
        .map(|chunk| VersionTranslation {
            language: chunk[0],
            code_page: chunk[1],
        })
        .collect()
}

unsafe fn version_query_string(data: &[u8], query: &[u16]) -> Option<String> {
    let mut buffer: *mut c_void = ptr::null_mut();
    let mut len = 0u32;
    if VerQueryValueW(data.as_ptr().cast(), query.as_ptr(), &mut buffer, &mut len) == 0
        || buffer.is_null()
        || len == 0
    {
        return None;
    }

    let raw = std::slice::from_raw_parts(buffer.cast::<u16>(), len as usize);
    let nul = raw.iter().position(|ch| *ch == 0).unwrap_or(raw.len());
    let value = String::from_utf16_lossy(&raw[..nul]).trim().to_string();
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}

pub(super) unsafe fn window_text(hwnd: HWND) -> Option<String> {
    let mut buffer = vec![0u16; 512];
    let len = GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32);
    if len <= 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&buffer[..len as usize]))
}

pub(super) unsafe fn window_class(hwnd: HWND) -> Option<String> {
    let mut buffer = vec![0u16; 256];
    let len = GetClassNameW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32);
    if len <= 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&buffer[..len as usize]))
}

pub(super) unsafe fn process_path(process_id: u32) -> Option<String> {
    let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process_id);
    if handle.is_null() {
        return None;
    }
    let path = query_process_image_name(handle);
    CloseHandle(handle);
    path
}

/// Returns `(path, command_line, access_denied)` for a process id using a
/// single `PROCESS_QUERY_LIMITED_INFORMATION` handle.
pub(super) unsafe fn process_identity(process_id: u32) -> (Option<String>, Option<String>, bool) {
    let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process_id);
    if handle.is_null() {
        return (None, None, GetLastError() == ERROR_ACCESS_DENIED);
    }
    let path = query_process_image_name(handle);
    let command_line = query_process_command_line(handle);
    CloseHandle(handle);
    (path, command_line, false)
}

unsafe fn query_process_image_name(handle: HANDLE) -> Option<String> {
    let mut buffer = vec![0u16; 32768];
    let mut len = buffer.len() as u32;
    if QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut len) == 0 || len == 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&buffer[..len as usize]))
}

#[repr(C)]
struct UnicodeString {
    length: u16,
    maximum_length: u16,
    buffer: *mut u16,
}

type NtQueryInformationProcessFn =
    unsafe extern "system" fn(HANDLE, u32, *mut c_void, u32, *mut u32) -> i32;

/// Available since Windows 8.1; reads the command line with only
/// `PROCESS_QUERY_LIMITED_INFORMATION` (no `PROCESS_VM_READ`).
const PROCESS_COMMAND_LINE_INFORMATION: u32 = 60;
const MAX_COMMAND_LINE_BYTES: usize = 128 * 1024;

static NT_QUERY_INFO_PROCESS: OnceLock<Option<(libloading::Library, NtQueryInformationProcessFn)>> =
    OnceLock::new();

fn nt_query_information_process() -> Option<NtQueryInformationProcessFn> {
    NT_QUERY_INFO_PROCESS
        .get_or_init(|| unsafe {
            let library = libloading::Library::new("ntdll.dll").ok()?;
            let symbol: libloading::Symbol<'_, NtQueryInformationProcessFn> =
                library.get(b"NtQueryInformationProcess\0").ok()?;
            let func = *symbol;
            Some((library, func))
        })
        .as_ref()
        .map(|(_, func)| *func)
}

unsafe fn query_process_command_line(handle: HANDLE) -> Option<String> {
    let query = nt_query_information_process()?;
    let mut size = 0u32;
    let _ = query(
        handle,
        PROCESS_COMMAND_LINE_INFORMATION,
        ptr::null_mut(),
        0,
        &mut size,
    );
    let byte_len = usize::try_from(size).ok()?;
    if byte_len < size_of::<UnicodeString>() || byte_len > MAX_COMMAND_LINE_BYTES {
        return None;
    }

    // u64 backing ensures alignment for both UnicodeString and UTF-16 data.
    let mut buffer = vec![0u64; byte_len.div_ceil(size_of::<u64>())];
    let buffer_bytes = buffer.len() * size_of::<u64>();
    let status = query(
        handle,
        PROCESS_COMMAND_LINE_INFORMATION,
        buffer.as_mut_ptr().cast(),
        u32::try_from(buffer_bytes).ok()?,
        &mut size,
    );
    if status < 0 {
        return None;
    }

    let unicode = &*(buffer.as_ptr().cast::<UnicodeString>());
    if unicode.buffer.is_null() || unicode.length == 0 {
        return None;
    }
    let buf_start = buffer.as_ptr() as usize;
    let buf_end = buf_start + buffer_bytes;
    let str_start = unicode.buffer as usize;
    let str_bytes = usize::from(unicode.length);
    if str_start < buf_start
        || str_start
            .checked_add(str_bytes)
            .is_none_or(|end| end > buf_end)
        || !(str_start - buf_start).is_multiple_of(align_of::<u16>())
    {
        return None;
    }
    let byte_offset = str_start - buf_start;
    let slice_ptr = buffer.as_ptr().cast::<u8>().add(byte_offset).cast::<u16>();
    let slice = std::slice::from_raw_parts(slice_ptr, str_bytes / 2);
    let text = String::from_utf16_lossy(slice);
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

pub(super) unsafe fn fullscreen_monitor_dimensions(hwnd: HWND) -> Option<VideoDimensions> {
    let mut rect = RECT::default();
    if GetWindowRect(hwnd, &mut rect) == 0 {
        return None;
    }
    let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    if monitor.is_null() {
        return None;
    }
    let mut monitor_info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        rcMonitor: RECT::default(),
        rcWork: RECT::default(),
        dwFlags: 0,
    };
    if GetMonitorInfoW(monitor, &mut monitor_info) == 0 {
        return None;
    }
    let fullscreen = rect.left <= monitor_info.rcMonitor.left + 4
        && rect.top <= monitor_info.rcMonitor.top + 4
        && rect.right >= monitor_info.rcMonitor.right - 4
        && rect.bottom >= monitor_info.rcMonitor.bottom - 4;
    if !fullscreen {
        return None;
    }

    rect_dimensions(&monitor_info.rcMonitor)
}

const ADVANCED_COLOR_ENABLED_FLAG: u32 = 0b10;

pub(in crate::agent) fn refresh_capture_metadata(game: &mut DetectedGame) {
    unsafe {
        let hwnd = game.bounds_window_handle as HWND;
        if hwnd.is_null() || IsWindow(hwnd) == 0 {
            return;
        }

        let fullscreen_dimensions = fullscreen_monitor_dimensions(hwnd);
        game.fullscreen = fullscreen_dimensions.is_some();
        if let Some(dimensions) = fullscreen_dimensions
            .or_else(|| window_dimensions(hwnd))
            .filter(|dimensions| valid_capture_dimensions(*dimensions))
        {
            game.capture_dimensions = Some(dimensions);
        }
        game.hdr_enabled = window_hdr_enabled(hwnd);
    }
}

pub(super) unsafe fn window_dimensions(hwnd: HWND) -> Option<VideoDimensions> {
    let mut rect = RECT::default();
    if GetClientRect(hwnd, &mut rect) == 0 {
        return None;
    }
    rect_dimensions(&rect)
}

pub(super) unsafe fn window_hdr_enabled(hwnd: HWND) -> bool {
    let Some(device_name) = monitor_gdi_device_name(hwnd) else {
        return false;
    };
    display_path_hdr_enabled(&device_name).unwrap_or(false)
}

unsafe fn monitor_gdi_device_name(hwnd: HWND) -> Option<String> {
    let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    if monitor.is_null() {
        return None;
    }

    Some(wide_array_to_string(&monitor_info_ex(monitor)?.szDevice)).filter(|name| !name.is_empty())
}

unsafe fn display_path_hdr_enabled(monitor_device_name: &str) -> Option<bool> {
    let mut path_count = 0u32;
    let mut mode_count = 0u32;
    if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count) != 0 {
        return None;
    }

    let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
    let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
    if QueryDisplayConfig(
        QDC_ONLY_ACTIVE_PATHS,
        &mut path_count,
        paths.as_mut_ptr(),
        &mut mode_count,
        modes.as_mut_ptr(),
        ptr::null_mut(),
    ) != 0
    {
        return None;
    }
    paths.truncate(path_count as usize);

    for path in paths {
        let Some(source_name) = display_path_source_name(&path) else {
            continue;
        };
        if source_name.eq_ignore_ascii_case(monitor_device_name) {
            return display_path_advanced_color_enabled(&path);
        }
    }

    None
}

unsafe fn display_path_source_name(path: &DISPLAYCONFIG_PATH_INFO) -> Option<String> {
    let mut source_name = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
    source_name.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
    source_name.header.size = size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
    source_name.header.adapterId = path.sourceInfo.adapterId;
    source_name.header.id = path.sourceInfo.id;
    if DisplayConfigGetDeviceInfo(&mut source_name.header) != 0 {
        return None;
    }

    Some(wide_array_to_string(&source_name.viewGdiDeviceName)).filter(|value| !value.is_empty())
}

unsafe fn display_path_advanced_color_enabled(path: &DISPLAYCONFIG_PATH_INFO) -> Option<bool> {
    let mut color_info = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO::default();
    color_info.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO;
    color_info.header.size = size_of::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>() as u32;
    color_info.header.adapterId = path.targetInfo.adapterId;
    color_info.header.id = path.targetInfo.id;
    if DisplayConfigGetDeviceInfo(&mut color_info.header) != 0 {
        return None;
    }

    Some(color_info.Anonymous.value & ADVANCED_COLOR_ENABLED_FLAG != 0)
}

pub(super) fn rect_dimensions(rect: &RECT) -> Option<VideoDimensions> {
    let width = rect.right.checked_sub(rect.left)?;
    let height = rect.bottom.checked_sub(rect.top)?;
    Some(VideoDimensions {
        width: u32::try_from(width).ok()?,
        height: u32::try_from(height).ok()?,
    })
}
