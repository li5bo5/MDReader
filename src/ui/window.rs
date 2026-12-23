//! MDReader 主窗口：Shazao 风格融合式自绘标题栏、左侧大纲/历史目录栏、二态同步滚动与交互闭环。
//!
//! 核心特性：
//! - 融合式极简自绘标题栏（`WM_NCCALCSIZE` + `WM_NCHITTEST` + `DwmExtendFrameIntoClientArea`），
//!   左上角依次排布：`[Logo]` · `[侧边栏折叠/展开矢量图标]` · 两个汉字胶囊按钮（阅读态：`打开 / 修改`，编辑态：`打开 / 保存`）；
//! - 左侧可收起/展开目录栏（顶部切换「大纲目录」与「文件历史」，历史自动保留 7 天）；
//! - 阅读模式 ↔ 修改模式切换时基于源码逻辑行号与块内插值精准双向同步滚动进度；
//! - `Esc` 快捷键确认逻辑：编辑态弹窗确认退回阅读模式，阅读态弹窗确认关闭软件。

use std::ffi::c_void;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{
    COLORREF, ERROR_SUCCESS, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_IGNORE, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED,
    D2D1_FIGURE_END_OPEN, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_CAP_STYLE_ROUND, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_LINE_JOIN_ROUND,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE,
    D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES, D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE,
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1RenderTarget, ID2D1StrokeStyle,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory,
    IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dwm::{
    DWMWA_USE_IMMERSIVE_DARK_MODE, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection,
    CreateFontW, CreateSolidBrush, DIB_RGB_COLORS, DeleteDC, DeleteObject, EndPaint, FONT_CHARSET,
    FONT_CLIP_PRECISION, FONT_OUTPUT_PRECISION, FONT_QUALITY, FillRect, GetMonitorInfoW, HBITMAP,
    HBRUSH, HDC, HFONT, HGDIOBJ, InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromWindow, PAINTSTRUCT, RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE,
    RedrawWindow, SRCCOPY, ScreenToClient, SelectObject, SetBkColor, SetBkMode, SetTextColor,
    TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::UI::Controls::Dialogs::{
    OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST,
    OPENFILENAMEW,
};
use windows::Win32::UI::Controls::{EM_SETSEL, MARGINS, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetFocus, GetKeyState, ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT,
    TrackMouseEvent, VK_C, VK_CONTROL, VK_DOWN, VK_E, VK_END, VK_ESCAPE, VK_F, VK_F2, VK_F5,
    VK_HOME, VK_NEXT, VK_O, VK_PRIOR, VK_R, VK_RETURN, VK_S, VK_SHIFT, VK_TAB, VK_UP,
};
use windows::Win32::UI::Shell::HDROP;
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, CreateIconFromResourceEx, CreateWindowExW, DI_NORMAL,
    DefWindowProcW, DestroyIcon, DestroyWindow, DispatchMessageW, DrawIconEx, EN_CHANGE,
    ES_AUTOHSCROLL, GWLP_USERDATA, GetClientRect, GetMessageW, GetSystemMetrics, GetWindowLongPtrW,
    GetWindowRect, GetWindowTextLengthW, GetWindowTextW, HICON, HMENU, HTBOTTOM, HTBOTTOMLEFT,
    HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, ICON_BIG,
    ICON_SMALL, IDC_ARROW, IDC_HAND, IDNO, IDOK, IDYES, IsIconic, IsZoomed, KillTimer,
    LR_DEFAULTCOLOR, LoadCursorW, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION,
    MB_ICONWARNING, MB_OK, MB_OKCANCEL, MB_YESNO, MB_YESNOCANCEL, MSG, MessageBoxW, MoveWindow,
    NCCALCSIZE_PARAMS, PostMessageW, PostQuitMessage, RegisterClassW, SM_CXSCREEN, SM_CYSCREEN,
    SW_HIDE, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SW_SHOW, SWP_FRAMECHANGED, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SendMessageW, SetCursor, SetTimer, SetWindowLongPtrW, SetWindowPos,
    SetWindowTextW, ShowWindow, TranslateMessage, WM_ACTIVATE, WM_CLOSE, WM_COMMAND, WM_CREATE,
    WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DPICHANGED, WM_DROPFILES, WM_ERASEBKGND,
    WM_EXITSIZEMOVE,
    WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCCALCSIZE,
    WM_NCDESTROY, WM_NCHITTEST, WM_NCMOUSEMOVE, WM_NCLBUTTONDOWN, WM_PAINT, WM_PARENTNOTIFY, WM_PRINTCLIENT, WM_SETCURSOR, WM_SETFONT,
    WM_RBUTTONDOWN, WM_SETICON, WM_SETTINGCHANGE, WM_SIZE, WM_TIMER, WNDCLASSW, WS_BORDER, WS_CHILD,
    WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_EX_ACCEPTFILES, WS_OVERLAPPEDWINDOW, WS_TABSTOP,
};
use windows::core::{HRESULT, Interface, PCWSTR, PWSTR, w};
use windows_numerics::Vector2;

use crate::core::config::{
    AppConfig, ConfigLoadResult, ConfigWatcher, load_config_with_source, resolve_config_path,
    save_window_geometry_if_valid,
};
use crate::core::history::{FileHistory, current_epoch_secs, resolve_history_path};
use crate::core::markdown::{parse_markdown, toggle_task_marker_at};
use crate::core::storage::{
    DocumentEncodingMeta, LoadedDocument, load_document, save_document_atomic,
};
use crate::ui::editor_view::EditorView;
use crate::ui::reader_view::{ReaderView, open_safe_link};
use crate::ui::sidebar::{SIDEBAR_WIDTH_DIP, SidebarView};
use crate::ui::theme::{RgbColor, ThemePalette};
use crate::ui::{
    APP_DISPLAY_NAME, APP_REPO_URL, APP_VERSION, AppMode, IDC_FIND_INPUT, IDC_FIND_STATUS,
    IDC_READER, WM_APP_READER_SCROLLED, WM_APP_READER_TASK_TOGGLE, WM_APP_SIDEBAR_HISTORY_CLEAR,
    WM_APP_SIDEBAR_HISTORY_DELETE, WM_APP_SIDEBAR_HISTORY_OPEN, WM_APP_SIDEBAR_OUTLINE_JUMP,
};

/// 主窗口类名称。
const MAIN_CLASS_NAME: PCWSTR = w!("MDReaderMainWindow");

/// 融合式顶部自绘标题栏高度（逻辑 DIP）。
const TITLEBAR_HEIGHT_DIP: i32 = 40;

/// 页内查找栏高度（逻辑 DIP，仅 `Ctrl+F` 打开时展示）。
const FINDBAR_HEIGHT_DIP: i32 = 34;

/// 嵌入二进制的多尺寸扁平现代风应用图标（16/20/24/32/48/64/256 PNG-in-ICO）。
const APP_ICON_ICO: &[u8] = include_bytes!("../../assets/mdreader.ico");

/// 轻量级配置/文档热重载探测定时器 ID（仅在 `watchFileChanges = true` 时启用）。
const TIMER_WATCH_CHANGES: usize = 1;
const TIMER_SAVE_READING_POSITION: usize = 2;

/// 标题栏可交互自绘按钮枚举。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TitleBtn {
    /// 左侧大纲/历史侧边栏折叠与展开图标按钮。
    SidebarToggle,
    /// 打开文件按钮（「打开」）。
    Open,
    /// 模式主按钮（阅读态「修改」/ 编辑态「保存」）。
    ModePrimary,
    /// 右上角关于与仓库图标按钮（`ⓘ`，位于最小化按钮左侧）。
    About,
    /// 右上角窗口最小化按钮。
    WinMin,
    /// 右上角窗口最大化/还原按钮。
    WinMax,
    /// 右上角窗口系统关闭按钮（`×`）。
    WinClose,
}

/// 从标准多帧 ICO 二进制中按目标像素尺寸挑选最匹配的 PNG 帧（优先 `w >= target_px` 中最小帧，否则取最大帧）。
fn select_ico_png_frame(ico: &[u8], target_px: i32) -> Option<&[u8]> {
    if ico.len() < 6 {
        return None;
    }
    let reserved = u16::from_le_bytes([ico[0], ico[1]]);
    let img_type = u16::from_le_bytes([ico[2], ico[3]]);
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    if reserved != 0 || img_type != 1 || count == 0 {
        return None;
    }
    let dir_end = 6usize.checked_add(count.checked_mul(16)?)?;
    if dir_end > ico.len() {
        return None;
    }

    let mut best_ge: Option<(i32, &[u8])> = None;
    let mut best_max: Option<(i32, &[u8])> = None;

    for i in 0..count {
        let entry = &ico[6 + i * 16..6 + (i + 1) * 16];
        let w = if entry[0] == 0 {
            256
        } else {
            i32::from(entry[0])
        };
        let size = u32::from_le_bytes([entry[8], entry[9], entry[10], entry[11]]) as usize;
        let offset = u32::from_le_bytes([entry[12], entry[13], entry[14], entry[15]]) as usize;
        let Some(end) = offset.checked_add(size) else {
            continue;
        };
        if end > ico.len() || size < 8 {
            continue;
        }
        let slice = &ico[offset..end];
        if !slice.starts_with(b"\x89PNG\r\n\x1a\n") {
            continue;
        }
        if w >= target_px && best_ge.is_none_or(|(bw, _)| w < bw) {
            best_ge = Some((w, slice));
        }
        if best_max.is_none_or(|(bw, _)| w > bw) {
            best_max = Some((w, slice));
        }
    }

    best_ge.or(best_max).map(|(_, s)| s)
}

/// 从嵌入的 ICO PNG 帧创建透明抗锯齿 Win32 窗口图标句柄。
fn create_app_icon(size_px: i32) -> HICON {
    let clamped = size_px.max(16);
    let Some(png_slice) = select_ico_png_frame(APP_ICON_ICO, clamped) else {
        return HICON::default();
    };
    unsafe {
        CreateIconFromResourceEx(
            png_slice,
            true,
            0x0003_0000,
            clamped,
            clamped,
            LR_DEFAULTCOLOR,
        )
        .unwrap_or_default()
    }
}

/// 动态加载 `uxtheme.dll!SetWindowTheme` 用于 Windows 10/11 暗色原生控件外观美化（零硬依赖）。
fn set_control_dark_theme(hwnd: HWND, dark: bool) {
    type SetWindowThemeFn = unsafe extern "system" fn(HWND, PCWSTR, PCWSTR) -> HRESULT;
    unsafe {
        if let Ok(hmod) = LoadLibraryW(w!("uxtheme.dll"))
            && let Some(proc) = GetProcAddress(hmod, windows::core::s!("SetWindowTheme"))
        {
            let func: SetWindowThemeFn = std::mem::transmute(proc);
            let theme = if dark {
                w!("DarkMode_Explorer")
            } else {
                w!("Explorer")
            };
            let _ = func(hwnd, theme, PCWSTR::null());
        }
    }
}

/// 同步 Windows 11 沉浸式深浅色与 DWM 窗口边框投影。
fn apply_dwm_frame_and_dark_mode(hwnd: HWND, dark: bool) {
    let val: i32 = if dark { 1 } else { 0 };
    let margins = MARGINS {
        cxLeftWidth: 0,
        cxRightWidth: 0,
        cyTopHeight: 1,
        cyBottomHeight: 0,
    };
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&val as *const i32).cast::<c_void>(),
            std::mem::size_of::<i32>() as u32,
        );
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
    }
}

fn rect_contains(rc: &RECT, x: i32, y: i32) -> bool {
    x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom
}

/// 标题栏软件双缓冲 32bpp DIBSection（供 Direct2D `ID2D1DCRenderTarget` 零锯齿绘制与离屏 `WM_PRINTCLIENT` 复用）。
struct ChromeBackBuffer {
    mem_dc: HDC,
    bitmap: HBITMAP,
    old_obj: HGDIOBJ,
    width: i32,
    height: i32,
}

impl ChromeBackBuffer {
    fn new(width: i32, height: i32) -> Option<Self> {
        let w = width.max(1);
        let h = height.max(1);
        let mem_dc = unsafe { CreateCompatibleDC(None) };
        if mem_dc.is_invalid() || mem_dc.0.is_null() {
            return None;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let Ok(bitmap) =
            (unsafe { CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) })
        else {
            let _ = unsafe { DeleteDC(mem_dc) };
            return None;
        };
        let old_obj = unsafe { SelectObject(mem_dc, HGDIOBJ(bitmap.0)) };
        Some(Self {
            mem_dc,
            bitmap,
            old_obj,
            width: w,
            height: h,
        })
    }
}

impl Drop for ChromeBackBuffer {
    fn drop(&mut self) {
        unsafe {
            if !self.mem_dc.is_invalid() && !self.mem_dc.0.is_null() {
                let _ = SelectObject(self.mem_dc, self.old_obj);
                if !self.bitmap.is_invalid() && !self.bitmap.0.is_null() {
                    let _ = DeleteObject(HGDIOBJ(self.bitmap.0));
                }
                let _ = DeleteDC(self.mem_dc);
            }
        }
    }
}

/// 主窗口运行时完整状态。
struct MainWindowState {
    hwnd: HWND,
    instance: HINSTANCE,
    cli_config_override: Option<PathBuf>,
    config_target_path: PathBuf,
    config_load_result: ConfigLoadResult,
    config_watcher: ConfigWatcher,
    config: AppConfig,
    palette: ThemePalette,

    history_path: PathBuf,
    file_history: FileHistory,

    mode: AppMode,
    current_doc: Option<LoadedDocument>,
    doc_stamp: Option<crate::core::config::FileStamp>,
    dirty: bool,
    suppress_change_event: bool,
    find_bar_visible: bool,

    // 自绘标题栏交互状态
    hovered_btn: Option<TitleBtn>,
    pressed_btn: Option<TitleBtn>,
    tracking_mouse_leave: bool,
    sidebar_temporary_open: bool,
    sidebar_double_click_pending: bool,

    // 标题栏 Direct2D / DirectWrite 软件抗锯齿绘图资源（复用已加载 DLL，零额外工作集膨胀）
    d2d_factory: Option<ID2D1Factory>,
    dwrite_factory: Option<IDWriteFactory>,
    round_stroke: Option<ID2D1StrokeStyle>,
    chrome_dc_rt: Option<ID2D1DCRenderTarget>,
    chrome_back_buffer: Option<ChromeBackBuffer>,

    // 查找栏控件与字体/图标资源
    txt_find: HWND,
    lbl_find_status: HWND,
    ui_font: HFONT,
    cached_font_dpi: u32,
    icon_big: HICON,
    icon_small: HICON,
    icon_logo: HICON,
    cached_logo_px: i32,

    // GDI 主题背景画刷
    brush_toolbar: HBRUSH,
    brush_border: HBRUSH,
    brush_bg: HBRUSH,
    brush_input_bg: HBRUSH,

    // 侧边栏与双主视图
    sidebar: Option<SidebarView>,
    reader: Option<ReaderView>,
    editor: Option<EditorView>,
}

impl MainWindowState {
    fn dpi_u32(&self) -> u32 {
        let d = unsafe { GetDpiForWindow(self.hwnd) };
        if d > 0 { d } else { 96 }
    }

    fn dpi_scale(&self) -> f32 {
        self.dpi_u32() as f32 / 96.0
    }

    fn dip(&self, v: i32) -> i32 {
        (v as f32 * self.dpi_scale()).round() as i32
    }

    fn titlebar_height_px(&self) -> i32 {
        self.dip(TITLEBAR_HEIGHT_DIP)
    }

    fn findbar_height_px(&self) -> i32 {
        if self.find_bar_visible {
            self.dip(FINDBAR_HEIGHT_DIP)
        } else {
            0
        }
    }

    fn sidebar_width_px(&self) -> i32 {
        if self.sidebar.as_ref().is_some_and(SidebarView::is_visible) {
            self.dip(SIDEBAR_WIDTH_DIP)
        } else {
            0
        }
    }

    fn ensure_dpi_resources(&mut self) {
        let dpi = self.dpi_u32();
        if self.cached_font_dpi != dpi || self.ui_font.is_invalid() || self.ui_font.0.is_null() {
            unsafe {
                if !self.ui_font.is_invalid() && !self.ui_font.0.is_null() {
                    let _ = DeleteObject(HGDIOBJ(self.ui_font.0));
                    self.ui_font = HFONT::default();
                }
                let font_h = -self.dip(13);
                self.ui_font = CreateFontW(
                    font_h,
                    0,
                    0,
                    0,
                    400,
                    0,
                    0,
                    0,
                    FONT_CHARSET(1),
                    FONT_OUTPUT_PRECISION(0),
                    FONT_CLIP_PRECISION(0),
                    FONT_QUALITY(5),
                    0,
                    w!("Microsoft YaHei UI"),
                );
                for ctl in [self.txt_find, self.lbl_find_status] {
                    if !ctl.is_invalid() && !ctl.0.is_null() {
                        SendMessageW(
                            ctl,
                            WM_SETFONT,
                            Some(WPARAM(self.ui_font.0 as usize)),
                            Some(LPARAM(1)),
                        );
                    }
                }
            }
            self.cached_font_dpi = dpi;
        }

        let logo_px = self.dip(20).max(16);
        if self.cached_logo_px != logo_px
            || self.icon_logo.is_invalid()
            || self.icon_logo.0.is_null()
        {
            if !self.icon_logo.is_invalid() && !self.icon_logo.0.is_null() {
                let _ = unsafe { DestroyIcon(self.icon_logo) };
            }
            self.icon_logo = create_app_icon(logo_px);
            self.cached_logo_px = logo_px;
        }
    }

    fn ensure_chrome_d2d(&mut self) -> Option<(ID2D1Factory, IDWriteFactory, ID2D1DCRenderTarget)> {
        if self.d2d_factory.is_none() {
            self.d2d_factory =
                unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }.ok();
        }
        if self.dwrite_factory.is_none() {
            self.dwrite_factory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.ok();
        }
        let factory = self.d2d_factory.clone()?;
        let dwrite = self.dwrite_factory.clone()?;

        if self.round_stroke.is_none() {
            let props = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 10.0,
                ..Default::default()
            };
            self.round_stroke = unsafe { factory.CreateStrokeStyle(&props, None) }.ok();
        }

        if self.chrome_dc_rt.is_none() {
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_IGNORE,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: Default::default(),
            };
            self.chrome_dc_rt = unsafe { factory.CreateDCRenderTarget(&props) }.ok();
        }
        let dc_rt = self.chrome_dc_rt.clone()?;
        Some((factory, dwrite, dc_rt))
    }

    fn create_chrome_text_format(
        dwrite: &IDWriteFactory,
        size_px: f32,
        bold: bool,
        centered: bool,
        ellipsis: bool,
    ) -> Option<IDWriteTextFormat> {
        let fmt = unsafe {
            dwrite
                .CreateTextFormat(
                    w!("Microsoft YaHei UI"),
                    None,
                    if bold {
                        DWRITE_FONT_WEIGHT_SEMI_BOLD
                    } else {
                        DWRITE_FONT_WEIGHT_NORMAL
                    },
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size_px,
                    w!("zh-CN"),
                )
                .ok()?
        };
        unsafe {
            let _ = fmt.SetTextAlignment(if centered {
                DWRITE_TEXT_ALIGNMENT_CENTER
            } else {
                DWRITE_TEXT_ALIGNMENT_LEADING
            });
            let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            if ellipsis {
                let trim = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    delimiter: 0,
                    delimiterCount: 0,
                };
                if let Ok(sign) = dwrite.CreateEllipsisTrimmingSign(&fmt) {
                    let _ = fmt.SetTrimming(&trim, &sign);
                }
            }
        }
        Some(fmt)
    }

    fn rebuild_gdi_brushes(&mut self) {
        unsafe {
            for b in [
                self.brush_toolbar,
                self.brush_border,
                self.brush_bg,
                self.brush_input_bg,
            ] {
                if !b.is_invalid() && !b.0.is_null() {
                    let _ = DeleteObject(HGDIOBJ(b.0));
                }
            }
            self.brush_toolbar = CreateSolidBrush(self.palette.toolbar_bg.to_colorref());
            self.brush_border = CreateSolidBrush(self.palette.toolbar_border.to_colorref());
            self.brush_bg = CreateSolidBrush(self.palette.background.to_colorref());
            let input_bg = if self.palette.is_dark {
                RgbColor::new(0x18, 0x18, 0x1B)
            } else {
                RgbColor::new(0xFF, 0xFF, 0xFF)
            };
            self.brush_input_bg = CreateSolidBrush(input_bg.to_colorref());
        }
    }

    /// 计算融合标题栏上各个自绘按钮在客户区中的矩形坐标。
    fn titlebar_button_rect(&self, btn: TitleBtn, client_w: i32) -> RECT {
        let tb_h = self.titlebar_height_px();
        let btn_y = self.dip(6);
        let btn_h = tb_h - btn_y * 2;
        let sys_w = self.dip(46);
        let left_guard = self.dip(228);

        match btn {
            TitleBtn::SidebarToggle => {
                let x = self.dip(38);
                RECT {
                    left: x,
                    top: btn_y,
                    right: x + self.dip(30),
                    bottom: btn_y + btn_h,
                }
            }
            TitleBtn::Open => {
                let x = self.dip(81);
                RECT {
                    left: x,
                    top: btn_y,
                    right: x + self.dip(66),
                    bottom: btn_y + btn_h,
                }
            }
            TitleBtn::ModePrimary => {
                let x = self.dip(153);
                RECT {
                    left: x,
                    top: btn_y,
                    right: x + self.dip(66),
                    bottom: btn_y + btn_h,
                }
            }
            TitleBtn::About => {
                let min_left = (client_w - sys_w * 3).max(left_guard);
                let about_w = self.dip(30);
                let right = min_left - self.dip(6);
                let left = (right - about_w).max(left_guard);
                RECT {
                    left,
                    top: btn_y,
                    right,
                    bottom: btn_y + btn_h,
                }
            }
            TitleBtn::WinMin => RECT {
                left: (client_w - sys_w * 3).max(left_guard),
                top: 0,
                right: (client_w - sys_w * 2).max(left_guard),
                bottom: tb_h,
            },
            TitleBtn::WinMax => RECT {
                left: (client_w - sys_w * 2).max(left_guard),
                top: 0,
                right: (client_w - sys_w).max(left_guard),
                bottom: tb_h,
            },
            TitleBtn::WinClose => RECT {
                left: (client_w - sys_w).max(left_guard),
                top: 0,
                right: client_w,
                bottom: tb_h,
            },
        }
    }

    fn hit_test_titlebar_btn(&self, x: i32, y: i32, client_w: i32) -> Option<TitleBtn> {
        if y < 0 || y >= self.titlebar_height_px() {
            return None;
        }
        let buttons = [
            TitleBtn::SidebarToggle,
            TitleBtn::Open,
            TitleBtn::ModePrimary,
            TitleBtn::About,
            TitleBtn::WinMin,
            TitleBtn::WinMax,
            TitleBtn::WinClose,
        ];
        for b in buttons {
            let rc = self.titlebar_button_rect(b, client_w);
            if rc.right > rc.left && rect_contains(&rc, x, y) {
                return Some(b);
            }
        }
        None
    }

    fn invalidate_titlebar(&self) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
            rc.bottom = self.titlebar_height_px() + self.findbar_height_px();
            let _ = InvalidateRect(Some(self.hwnd), Some(&rc), false);
        }
    }

    fn init_children(&mut self) -> windows::core::Result<()> {
        self.ensure_dpi_resources();

        // 页内查找栏控件（初始隐藏，仅 Ctrl+F 显示）
        let edit_style = WS_CHILD
            | WS_BORDER
            | WS_TABSTOP
            | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32);
        self.txt_find = unsafe {
            CreateWindowExW(
                Default::default(),
                w!("EDIT"),
                w!(""),
                edit_style,
                8,
                44,
                240,
                24,
                Some(self.hwnd),
                Some(HMENU(IDC_FIND_INPUT as usize as *mut c_void)),
                Some(self.instance),
                None,
            )?
        };

        self.lbl_find_status = unsafe {
            CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!(""),
                WS_CHILD,
                258,
                48,
                160,
                20,
                Some(self.hwnd),
                Some(HMENU(IDC_FIND_STATUS as usize as *mut c_void)),
                Some(self.instance),
                None,
            )?
        };

        for ctl in [self.txt_find, self.lbl_find_status] {
            unsafe {
                SendMessageW(
                    ctl,
                    WM_SETFONT,
                    Some(WPARAM(self.ui_font.0 as usize)),
                    Some(LPARAM(1)),
                );
            }
        }

        // 创建左侧大纲/历史目录栏（默认收起隐藏，展开后默认停留在「大纲」Tab）
        let mut sidebar = SidebarView::create(self.hwnd, self.instance, self.palette)?;
        sidebar.set_history(self.file_history.entries.clone(), None);
        self.sidebar = Some(sidebar);

        // 创建 Direct2D 阅读画布；Msftedit 编辑区按需懒创建以压低冷启动内存
        let reader = ReaderView::create(
            self.hwnd,
            self.instance,
            IDC_READER,
            &self.config,
            self.palette,
        )?;
        self.reader = Some(reader);
        self.editor = None;

        self.apply_theme_to_chrome();
        self.sync_watch_timer();
        self.layout_children();
        self.update_window_title();
        Ok(())
    }

    fn apply_theme_to_chrome(&mut self) {
        self.rebuild_gdi_brushes();
        apply_dwm_frame_and_dark_mode(self.hwnd, self.palette.is_dark);
        set_control_dark_theme(self.txt_find, self.palette.is_dark);
        if let Some(ed) = &self.editor {
            set_control_dark_theme(ed.hwnd(), self.palette.is_dark);
        }
        if let Some(sb) = &mut self.sidebar {
            sb.apply_palette(self.palette);
        }
        unsafe {
            let _ = RedrawWindow(
                Some(self.hwnd),
                None,
                None,
                RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_FRAME,
            );
        }
    }

    fn sync_watch_timer(&self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_WATCH_CHANGES);
            if self.config.watch_file_changes {
                let _ = SetTimer(Some(self.hwnd), TIMER_WATCH_CHANGES, 1000, None);
            }
        }
    }

    /// 布局融合标题栏下方的左侧目录栏、可选查找栏以及右侧阅读/编辑主区域。
    fn layout_children(&mut self) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        let cw = (rc.right - rc.left).max(1);
        let ch = (rc.bottom - rc.top).max(1);

        let tb_h = self.titlebar_height_px();
        let body_h = (ch - tb_h).max(1);

        let sb_w = if cw > self.dip(420) {
            self.sidebar_width_px()
        } else {
            self.sidebar_width_px().min(cw / 2)
        };

        if let Some(sb) = &self.sidebar
            && sb.is_visible()
        {
            sb.set_bounds(0, tb_h, sb_w, body_h);
        }

        let main_x = sb_w;
        let main_w = (cw - main_x).max(1);

        let fb_h = self.findbar_height_px();
        if self.find_bar_visible {
            let pad_x = self.dip(12);
            let gap = self.dip(8);
            let input_h = self.dip(24);
            let input_y = tb_h + (fb_h - input_h) / 2;
            let input_w = self.dip(250).min((main_w - pad_x * 2 - 90).max(100));
            unsafe {
                let _ = MoveWindow(
                    self.txt_find,
                    main_x + pad_x,
                    input_y,
                    input_w,
                    input_h,
                    true,
                );
                let _ = MoveWindow(
                    self.lbl_find_status,
                    main_x + pad_x + input_w + gap,
                    input_y + self.dip(3),
                    self.dip(140),
                    input_h - self.dip(4),
                    true,
                );
            }
        }

        let content_top = tb_h + fb_h;
        let content_h = (ch - content_top).max(1);

        if let Some(reader) = &self.reader {
            unsafe {
                let _ = MoveWindow(reader.hwnd(), main_x, content_top, main_w, content_h, true);
            }
        }
        if let Some(editor) = &mut self.editor {
            editor.set_bounds(main_x, content_top, main_w, content_h);
        }
    }

    /// 将靠屏幕左右边缘吸附的半屏窗口收窄到阅读版心所需宽度。
    fn fit_snapped_window_to_page_width(&self) {
        let mut window = RECT::default();
        let mut client = RECT::default();
        if unsafe { GetWindowRect(self.hwnd, &mut window) }.is_err()
            || unsafe { GetClientRect(self.hwnd, &mut client) }.is_err()
        {
            return;
        }

        let monitor = unsafe { MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST) };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !unsafe { GetMonitorInfoW(monitor, &mut info).as_bool() } {
            return;
        }

        let work = info.rcWork;
        let work_w = work.right - work.left;
        let work_h = work.bottom - work.top;
        let window_w = window.right - window.left;
        let window_h = window.bottom - window.top;
        let near_top = (window.top - work.top).abs() <= 8;
        let near_bottom = (window.bottom - work.bottom).abs() <= 8;
        let snapped_left = (window.left - work.left).abs() <= 8;
        let snapped_right = (window.right - work.right).abs() <= 8;
        let half_width = window_w * 3 >= work_w && window_w * 3 <= work_w * 2;
        let tall_snap = window_h * 10 >= work_h * 9 && near_top && near_bottom;
        if !half_width || !tall_snap || (!snapped_left && !snapped_right) {
            return;
        }

        let sidebar_w = self.sidebar_width_px();
        let page_w = self.dip(self.config.max_width as i32 + (self.config.page_padding as i32 * 2));
        let desired_client_w = page_w + sidebar_w;
        let non_client_w = window_w - (client.right - client.left);
        let desired_w = (desired_client_w + non_client_w).clamp(1, work_w);
        if (window_w - desired_w).abs() <= 8 {
            return;
        }

        let x = if snapped_right {
            work.right - desired_w
        } else {
            work.left
        };
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                None,
                x,
                window.top,
                desired_w,
                window_h,
                SWP_NOZORDER | windows::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE,
            );
        }
    }

    fn set_sidebar_open(&mut self, open: bool, temporary: bool) {
        self.sidebar_temporary_open = open && temporary;
        if let Some(sidebar) = &mut self.sidebar {
            sidebar.set_visible(open);
        }
        self.layout_children();
        self.invalidate_titlebar();
    }

    fn dismiss_temporary_sidebar(&mut self) {
        if self.sidebar_temporary_open {
            self.set_sidebar_open(false, false);
        }
    }

    fn current_display_filename(&self) -> String {
        let filename = self
            .current_doc
            .as_ref()
            .and_then(|d| d.path.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "未命名".to_string());
        if self.mode == AppMode::Editing && self.dirty {
            format!("{filename} *")
        } else {
            filename
        }
    }

    /// 格式化并设置系统任务栏窗口标题：`"<filename>[*] - <模式> - MDReader"`。
    fn update_window_title(&self) {
        let filename = self
            .current_doc
            .as_ref()
            .and_then(|d| d.path.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "未命名".to_string());
        let dirty_mark = if self.mode == AppMode::Editing && self.dirty {
            "*"
        } else {
            ""
        };
        let title = format!(
            "{filename}{dirty_mark} - {} - {APP_DISPLAY_NAME}",
            self.mode.title_label()
        );
        let wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let _ = SetWindowTextW(self.hwnd, PCWSTR(wide.as_ptr()));
        }
        self.invalidate_titlebar();
    }

    /// 记录文件历史（自动保留 7 天并原子写盘），同时刷新侧边栏历史列表。
    fn record_file_history(&mut self, path: &Path) {
        let now = current_epoch_secs();
        self.file_history.record_open(path, now);
        let _ = self.file_history.save(&self.history_path);
        if let Some(sb) = &mut self.sidebar {
            sb.set_history(self.file_history.entries.clone(), Some(path));
        }
    }

    /// 阅读模式下点击任务复选框：就地翻转 Markdown 源码并通过存储层原子写盘，保留 BOM 与换行符。
    fn toggle_reader_task_checkbox(&mut self, block_idx: usize, marker_offset: usize) {
        if self.mode != AppMode::Reading {
            return;
        }
        let Some(doc) = &self.current_doc else {
            return;
        };
        let target_path = doc.path.clone();
        let meta = doc.meta;

        if !target_path.is_file() {
            let msg = format!(
                "目标原文件已不存在或已被外部删除，无法更新勾选状态：\n\n路径：{}",
                target_path.display()
            );
            show_message_box(self.hwnd, "保存勾选状态失败", &msg, MB_OK | MB_ICONERROR);
            return;
        }

        let Some((new_text, new_checked)) = toggle_task_marker_at(&doc.text, marker_offset) else {
            return;
        };

        match save_document_atomic(&target_path, &new_text, &meta) {
            Ok(()) => {
                self.doc_stamp = ConfigWatcher::probe_stamp(&target_path);
                if let Some(cur) = &mut self.current_doc {
                    cur.text = new_text;
                }
                if let Some(reader) = &mut self.reader {
                    reader.set_task_checked(block_idx, new_checked);
                }
            }
            Err(err) => {
                let msg = format!(
                    "无法保存任务勾选状态，原文件保持不变：\n\n路径：{}\n错误：{err}",
                    target_path.display()
                );
                show_message_box(self.hwnd, "保存勾选状态失败", &msg, MB_OK | MB_ICONERROR);
            }
        }
    }

    /// 同步阅读画布当前所在章节标题到左侧大纲高亮。
    fn sync_sidebar_active_heading(&mut self) {
        let active = self
            .reader
            .as_mut()
            .and_then(ReaderView::active_heading_block);
        if let Some(sb) = &mut self.sidebar {
            sb.set_active_heading(active);
        }
    }

    fn persist_current_reading_position(&mut self) {
        let Some(path) = self.current_doc.as_ref().map(|doc| doc.path.clone()) else {
            return;
        };
        let Some(reader) = &mut self.reader else {
            return;
        };
        if reader.has_error_banner() {
            return;
        }
        let line = reader.current_source_line();
        if self.file_history.scroll_line(&path) != Some(line)
            && self.file_history.set_scroll_line(&path, line)
        {
            let _ = self.file_history.save(&self.history_path);
        }
    }

    /// 载入指定磁盘路径的 Markdown 文件并切入阅读模式；路径异常时优雅展示错误横幅不崩溃。
    fn open_file(&mut self, path: &Path) {
        self.persist_current_reading_position();
        match load_document(path) {
            Ok(doc) => {
                let opened_path = doc.path.clone();
                let restore_line = self.file_history.scroll_line(&opened_path).unwrap_or(0);
                let doc_dir = opened_path.parent().map(Path::to_path_buf);
                let parsed = parse_markdown(&doc.text);
                let outline = parsed.outline();
                self.doc_stamp = ConfigWatcher::probe_stamp(&opened_path);
                self.current_doc = Some(doc);
                self.dirty = false;
                if let Some(reader) = &mut self.reader {
                    reader.set_document(parsed, doc_dir, false, true);
                    reader.scroll_to_source_line(restore_line);
                }
                let active_heading = self
                    .reader
                    .as_mut()
                    .and_then(ReaderView::active_heading_block);
                if let Some(sb) = &mut self.sidebar {
                    sb.set_outline(outline, active_heading);
                }
                self.record_file_history(&opened_path);
                self.switch_to_reading_immediate(None);
            }
            Err(err) => {
                self.current_doc = Some(LoadedDocument {
                    path: path.to_path_buf(),
                    text: String::new(),
                    meta: DocumentEncodingMeta::default(),
                });
                self.doc_stamp = None;
                self.dirty = false;
                if let Some(reader) = &mut self.reader {
                    reader.set_error_banner(format!(
                        "无法打开目标文件：{}\n原因：{err}",
                        path.display()
                    ));
                }
                if let Some(sb) = &mut self.sidebar {
                    sb.set_outline(Vec::new(), None);
                    sb.set_history(self.file_history.entries.clone(), None);
                }
                self.switch_to_reading_immediate(None);
            }
        }
    }

    /// 立即切换回阅读模式；若传入 `sync_source_line` 则同步滚动到对应源码逻辑行。
    fn switch_to_reading_immediate(&mut self, sync_source_line: Option<usize>) {
        self.mode = AppMode::Reading;
        self.dirty = false;

        if let Some(editor) = &self.editor {
            editor.set_visible(false);
        }
        self.layout_children();

        if let Some(reader) = &mut self.reader {
            if let Some(line) = sync_source_line {
                reader.scroll_to_source_line(line);
            }
            unsafe {
                let _ = ShowWindow(reader.hwnd(), SW_SHOW);
                let _ = SetFocus(Some(reader.hwnd()));
            }
            reader.invalidate();
        }

        self.sync_sidebar_active_heading();
        self.persist_current_reading_position();
        self.update_window_title();
    }

    /// 切换进入修改模式，并将当前阅读进度精准同步到编辑区对应源码行。
    fn enter_editing_mode(&mut self) {
        if self.mode == AppMode::Editing {
            return;
        }
        if self
            .reader
            .as_ref()
            .is_some_and(ReaderView::has_error_banner)
        {
            return;
        }

        let sync_line = self
            .reader
            .as_mut()
            .map(ReaderView::current_source_line)
            .unwrap_or(0);
        let initial_text = self
            .current_doc
            .as_ref()
            .map(|d| d.text.clone())
            .unwrap_or_default();

        self.close_find_bar();
        self.mode = AppMode::Editing;
        self.dirty = false;

        if let Some(reader) = &self.reader {
            unsafe {
                let _ = ShowWindow(reader.hwnd(), SW_HIDE);
            }
        }

        // 按需懒加载创建 Msftedit.dll 编辑区，保持阅读冷启动零额外 DLL 内存开销
        if self.editor.is_none()
            && let Ok(ed) = EditorView::create(self.hwnd, self.instance, &self.config, self.palette)
        {
            set_control_dark_theme(ed.hwnd(), self.palette.is_dark);
            self.editor = Some(ed);
        }

        self.layout_children();

        self.suppress_change_event = true;
        if let Some(editor) = &self.editor {
            editor.load_text(&initial_text);
            editor.set_visible(true);
            editor.scroll_to_source_line(sync_line);
        }
        self.suppress_change_event = false;
        self.dirty = false;

        self.update_window_title();
    }

    /// 原子保存当前修改内容并自动切回阅读模式，同时将编辑区滚动进度同步回阅读区。
    fn save_and_switch_to_reading(&mut self) -> bool {
        if self.mode != AppMode::Editing {
            return true;
        }

        let (new_text, sync_line) = match &self.editor {
            Some(ed) => (ed.get_text_lf(), ed.first_visible_source_line()),
            None => return false,
        };

        let (target_path, meta, is_existing_doc) = if let Some(doc) = &self.current_doc {
            (doc.path.clone(), doc.meta, true)
        } else {
            let Some(chosen) = show_save_file_dialog(self.hwnd) else {
                return false;
            };
            (chosen, DocumentEncodingMeta::default(), false)
        };

        if is_existing_doc && !target_path.is_file() {
            let msg = format!(
                "目标原文件已不存在或已被外部删除，您的修改已保留在编辑区中：\n\n路径：{}",
                target_path.display()
            );
            show_message_box(self.hwnd, "保存错误", &msg, MB_OK | MB_ICONERROR);
            if let Some(ed) = &self.editor {
                let _ = unsafe { SetFocus(Some(ed.hwnd())) };
            }
            return false;
        }

        match save_document_atomic(&target_path, &new_text, &meta) {
            Ok(()) => {
                let doc_dir = target_path.parent().map(Path::to_path_buf);
                let parsed = parse_markdown(&new_text);
                let outline = parsed.outline();
                self.doc_stamp = ConfigWatcher::probe_stamp(&target_path);
                self.current_doc = Some(LoadedDocument {
                    path: target_path.clone(),
                    text: new_text,
                    meta,
                });
                self.dirty = false;
                if let Some(reader) = &mut self.reader {
                    reader.set_document(parsed, doc_dir, false, false);
                }
                if let Some(sb) = &mut self.sidebar {
                    sb.set_outline(outline, None);
                }
                self.record_file_history(&target_path);
                self.switch_to_reading_immediate(Some(sync_line));
                true
            }
            Err(err) => {
                let msg = format!(
                    "保存文件失败，您的修改已保留在编辑区中：\n\n路径：{}\n错误：{err}",
                    target_path.display()
                );
                show_message_box(self.hwnd, "保存错误", &msg, MB_OK | MB_ICONERROR);
                if let Some(ed) = &self.editor {
                    let _ = unsafe { SetFocus(Some(ed.hwnd())) };
                }
                false
            }
        }
    }

    /// 脏状态确认守卫：返回 `true` 表示允许继续离开，`false` 表示取消离开。
    fn confirm_discard_or_save_if_dirty(&mut self) -> bool {
        if self.mode != AppMode::Editing || !self.dirty {
            return true;
        }
        let ans = show_message_box(
            self.hwnd,
            "未保存确认",
            "当前修改尚未保存，是否保存更改？",
            MB_YESNOCANCEL | MB_ICONWARNING,
        );
        if ans == IDYES {
            self.save_and_switch_to_reading()
        } else if ans == IDNO {
            self.dirty = false;
            true
        } else {
            false
        }
    }

    /// 编辑模式下按 `Esc` 或 `Ctrl+E`/`F2` 退出编辑返回阅读模式（均需弹窗确认并同步滚动位置）。
    fn handle_exit_edit_with_confirm(&mut self, require_confirm_when_clean: bool) {
        if self.mode != AppMode::Editing {
            return;
        }
        let sync_line = self
            .editor
            .as_ref()
            .map(EditorView::first_visible_source_line);

        if !self.dirty {
            if require_confirm_when_clean {
                let ans = show_message_box(
                    self.hwnd,
                    "返回阅读模式",
                    "确定退出修改模式并返回阅读模式吗？",
                    MB_OKCANCEL | MB_ICONQUESTION,
                );
                if ans != IDOK {
                    if let Some(ed) = &self.editor {
                        let _ = unsafe { SetFocus(Some(ed.hwnd())) };
                    }
                    return;
                }
            }
            self.switch_to_reading_immediate(sync_line);
            return;
        }

        let ans = show_message_box(
            self.hwnd,
            "未保存确认",
            "当前修改尚未保存，是否保存更改并返回阅读模式？",
            MB_YESNOCANCEL | MB_ICONWARNING,
        );
        if ans == IDYES {
            let _ = self.save_and_switch_to_reading();
        } else if ans == IDNO {
            self.switch_to_reading_immediate(sync_line);
        } else if let Some(ed) = &self.editor {
            let _ = unsafe { SetFocus(Some(ed.hwnd())) };
        }
    }

    /// 阅读模式下按 `Esc` 弹窗确认关闭软件。
    fn handle_escape_close_app_confirm(&self) {
        let ans = show_message_box(
            self.hwnd,
            "退出软件确认",
            "确定关闭 MDReader 吗？",
            MB_OKCANCEL | MB_ICONQUESTION,
        );
        if ans == IDOK {
            let _ = unsafe { PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        }
    }

    fn handle_open_file_dialog(&mut self) {
        if !self.confirm_discard_or_save_if_dirty() {
            return;
        }
        if let Some(path) = show_open_file_dialog(self.hwnd) {
            self.open_file(&path);
        }
    }

    fn activate_titlebar_button(&mut self, btn: TitleBtn) {
        match btn {
            TitleBtn::SidebarToggle => {
                if self.sidebar_double_click_pending {
                    self.sidebar_double_click_pending = false;
                    self.set_sidebar_open(true, false);
                } else {
                    let is_open = self.sidebar.as_ref().is_some_and(SidebarView::is_visible);
                    self.set_sidebar_open(!is_open, !is_open);
                }
            }
            TitleBtn::Open => {
                self.handle_open_file_dialog();
            }
            TitleBtn::ModePrimary => {
                if self.mode == AppMode::Reading {
                    self.enter_editing_mode();
                } else {
                    let _ = self.save_and_switch_to_reading();
                }
            }
            TitleBtn::WinClose => {
                let _ = unsafe { PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
            }
            TitleBtn::About => {
                let msg = format!(
                    "MDReader v{APP_VERSION}\n\n纯粹、极低内存的 Windows 原生 Markdown 阅读器。\n\nGitHub 仓库：\n{APP_REPO_URL}\n\n是否使用默认浏览器打开项目主页？"
                );
                let ans = show_message_box(
                    self.hwnd,
                    "关于 MDReader",
                    &msg,
                    MB_YESNO | MB_ICONINFORMATION,
                );
                if ans == IDYES {
                    open_safe_link(APP_REPO_URL);
                }
            }
            TitleBtn::WinMin => unsafe {
                let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
            },
            TitleBtn::WinMax => unsafe {
                if IsZoomed(self.hwnd).as_bool() {
                    let _ = ShowWindow(self.hwnd, SW_RESTORE);
                } else {
                    let _ = ShowWindow(self.hwnd, SW_MAXIMIZE);
                }
            },
        }
    }

    fn open_find_bar(&mut self) {
        if self.mode != AppMode::Reading {
            return;
        }
        if !self.find_bar_visible {
            self.find_bar_visible = true;
            unsafe {
                let _ = ShowWindow(self.txt_find, SW_SHOW);
                let _ = ShowWindow(self.lbl_find_status, SW_SHOW);
            }
            self.layout_children();
        }
        unsafe {
            let _ = SetFocus(Some(self.txt_find));
            SendMessageW(self.txt_find, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
        }
        self.invalidate_titlebar();
        self.on_find_text_changed();
    }

    fn close_find_bar(&mut self) {
        if !self.find_bar_visible {
            return;
        }
        self.find_bar_visible = false;
        unsafe {
            let _ = ShowWindow(self.txt_find, SW_HIDE);
            let _ = ShowWindow(self.lbl_find_status, SW_HIDE);
            let _ = SetWindowTextW(self.lbl_find_status, w!(""));
        }
        if let Some(reader) = &mut self.reader {
            reader.clear_find();
            if self.mode == AppMode::Reading {
                let _ = unsafe { SetFocus(Some(reader.hwnd())) };
            }
        }
        self.layout_children();
        self.invalidate_titlebar();
    }

    fn on_find_text_changed(&mut self) {
        let len = unsafe { GetWindowTextLengthW(self.txt_find) };
        let query = if len > 0 {
            let mut buf = vec![0u16; len as usize + 2];
            let n = unsafe { GetWindowTextW(self.txt_find, &mut buf) };
            String::from_utf16_lossy(&buf[..n.max(0) as usize])
        } else {
            String::new()
        };

        let status = if let Some(reader) = &mut self.reader {
            reader.set_find_query(&query)
        } else {
            String::new()
        };
        let wide: Vec<u16> = status.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let _ = SetWindowTextW(self.lbl_find_status, PCWSTR(wide.as_ptr()));
        }
    }

    fn step_find(&mut self, forward: bool) {
        if !self.find_bar_visible {
            return;
        }
        let status = if let Some(reader) = &mut self.reader {
            reader.step_find_match(forward)
        } else {
            String::new()
        };
        let wide: Vec<u16> = status.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let _ = SetWindowTextW(self.lbl_find_status, PCWSTR(wide.as_ptr()));
        }
    }

    fn reload_config(&mut self, force: bool) {
        let next_res = if force {
            let is_cli = self.cli_config_override.is_some();
            let _ = self.config_watcher.force_reload();
            load_config_with_source(Some(&self.config_target_path), is_cli)
        } else if let Some(res) = self.config_watcher.reload_if_changed() {
            res
        } else {
            return;
        };

        self.config = next_res.config.clone();
        self.config_load_result = next_res;
        self.palette = ThemePalette::from_config(&self.config);

        if let Some(reader) = &mut self.reader {
            reader.apply_config(&self.config, self.palette);
        }
        if let Some(editor) = &mut self.editor {
            editor.apply_config(&self.config, self.palette);
        }
        self.apply_theme_to_chrome();
        self.sync_watch_timer();
    }

    fn poll_external_changes(&mut self) {
        self.reload_config(false);
        if self.config.watch_file_changes
            && self.mode == AppMode::Reading
            && let Some(doc) = &self.current_doc
        {
            let cur_stamp = ConfigWatcher::probe_stamp(&doc.path);
            if cur_stamp.is_some() && cur_stamp != self.doc_stamp {
                let p = doc.path.clone();
                if let Ok(reloaded) = load_document(&p) {
                    let doc_dir = reloaded.path.parent().map(Path::to_path_buf);
                    let parsed = parse_markdown(&reloaded.text);
                    let outline = parsed.outline();
                    self.doc_stamp = cur_stamp;
                    self.current_doc = Some(reloaded);
                    if let Some(reader) = &mut self.reader {
                        reader.set_document(parsed, doc_dir, false, false);
                    }
                    let active_heading = self
                        .reader
                        .as_mut()
                        .and_then(ReaderView::active_heading_block);
                    if let Some(sb) = &mut self.sidebar {
                        sb.set_outline(outline, active_heading);
                    }
                }
            }
        }
    }

    fn on_system_theme_changed(&mut self) {
        if self.config.theme == crate::core::config::ThemeMode::System {
            let new_pal = ThemePalette::from_config(&self.config);
            if new_pal != self.palette {
                self.palette = new_pal;
                if let Some(reader) = &mut self.reader {
                    reader.apply_config(&self.config, self.palette);
                }
                if let Some(editor) = &mut self.editor {
                    editor.apply_config(&self.config, self.palette);
                }
                self.apply_theme_to_chrome();
            }
        }
    }

    fn persist_window_geometry_if_safe(&self) {
        if unsafe { IsIconic(self.hwnd).as_bool() || IsZoomed(self.hwnd).as_bool() } {
            return;
        }
        let mut wr = RECT::default();
        if unsafe { GetWindowRect(self.hwnd, &mut wr) }.is_err() {
            return;
        }
        let w = (wr.right - wr.left).max(0) as u32;
        let h = (wr.bottom - wr.top).max(0) as u32;
        let _ =
            save_window_geometry_if_valid(&self.config_load_result, &self.config_target_path, w, h);
    }

    /// 使用 Direct2D 软件双缓冲零锯齿绘制融合式标题栏（Logo + 侧边栏胶囊 + 「打开 / 修改(保存)」微矢量图标胶囊按钮 + 文档标题 + 关于与系统控制按钮）。
    fn paint_chrome(&mut self, target_dc: HDC) {
        self.ensure_dpi_resources();
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        let cw = (rc.right - rc.left).max(1);
        let ch = (rc.bottom - rc.top).max(1);
        let tb_h = self.titlebar_height_px();
        let fb_h = self.findbar_height_px();
        let chrome_bot = (tb_h + fb_h).min(ch).max(1);

        let need_realloc = match &self.chrome_back_buffer {
            Some(bb) => bb.width != cw || bb.height != chrome_bot,
            None => true,
        };
        if need_realloc {
            self.chrome_back_buffer = ChromeBackBuffer::new(cw, chrome_bot);
        }

        if let Some(mem_dc) = self.chrome_back_buffer.as_ref().map(|b| b.mem_dc)
            && let Some((factory, dwrite, dc_rt)) = self.ensure_chrome_d2d()
        {
            let bind_rc = RECT {
                left: 0,
                top: 0,
                right: cw,
                bottom: chrome_bot,
            };
            if unsafe { dc_rt.BindDC(mem_dc, &bind_rc) }.is_ok() {
                let rt: ID2D1RenderTarget = dc_rt.cast().unwrap();
                let draw_ok =
                    self.render_chrome_d2d(&factory, &dwrite, &rt, cw, tb_h, fb_h, chrome_bot);
                if draw_ok.is_err() {
                    self.chrome_dc_rt = None;
                }
            }

            // 左上角 Logo 透明抗锯齿图标（直接绘制在 mem_dc 上，与 Direct2D 画面一起一次 BitBlt 上屏）
            let logo_px = self.dip(20).max(16);
            let logo_x = self.dip(12);
            let logo_y = (tb_h - logo_px) / 2;
            if !self.icon_logo.is_invalid() && !self.icon_logo.0.is_null() {
                unsafe {
                    let _ = DrawIconEx(
                        mem_dc,
                        logo_x,
                        logo_y,
                        self.icon_logo,
                        logo_px,
                        logo_px,
                        0,
                        None,
                        DI_NORMAL,
                    );
                }
            }

            unsafe {
                let _ = BitBlt(target_dc, 0, 0, cw, chrome_bot, Some(mem_dc), 0, 0, SRCCOPY);
            }
        } else {
            let full_tb = RECT {
                left: 0,
                top: 0,
                right: cw,
                bottom: chrome_bot,
            };
            unsafe {
                FillRect(target_dc, &full_tb, self.brush_toolbar);
            }
        }

        if ch > chrome_bot {
            let body_rect = RECT {
                left: 0,
                top: chrome_bot,
                right: cw,
                bottom: ch,
            };
            unsafe {
                FillRect(target_dc, &body_rect, self.brush_bg);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_chrome_d2d(
        &self,
        factory: &ID2D1Factory,
        dwrite: &IDWriteFactory,
        rt: &ID2D1RenderTarget,
        cw: i32,
        tb_h: i32,
        fb_h: i32,
        chrome_bot: i32,
    ) -> windows::core::Result<()> {
        let s = self.dpi_scale();
        let stroke = self.round_stroke.as_ref();
        let cw_f = cw as f32;
        let tb_h_f = tb_h as f32;
        let chrome_bot_f = chrome_bot as f32;

        unsafe {
            rt.BeginDraw();
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE);
            rt.Clear(Some(&self.palette.toolbar_bg.to_d2d(1.0)));

            let border_br =
                rt.CreateSolidColorBrush(&self.palette.toolbar_border.to_d2d(1.0), None)?;
            let text_br = rt.CreateSolidColorBrush(&self.palette.text.to_d2d(1.0), None)?;
            let heading_br =
                rt.CreateSolidColorBrush(&self.palette.heading_text.to_d2d(1.0), None)?;
            let muted_br = rt.CreateSolidColorBrush(&self.palette.muted_text.to_d2d(1.0), None)?;

            // 1. 标题栏与查找栏底部分隔细线
            rt.FillRectangle(
                &D2D_RECT_F {
                    left: 0.0,
                    top: (tb_h_f - 1.0).max(0.0),
                    right: cw_f,
                    bottom: tb_h_f,
                },
                &border_br,
            );
            if fb_h > 0 {
                rt.FillRectangle(
                    &D2D_RECT_F {
                        left: 0.0,
                        top: (chrome_bot_f - 1.0).max(0.0),
                        right: cw_f,
                        bottom: chrome_bot_f,
                    },
                    &border_br,
                );
            }

            // 通用胶囊配色（随明暗主题与自定义 palette 自动协调）
            let rest_fill = if self.palette.is_dark {
                self.palette
                    .toolbar_bg
                    .blend(RgbColor::new(255, 255, 255), 0.055)
            } else {
                self.palette
                    .toolbar_bg
                    .blend(RgbColor::new(255, 255, 255), 0.62)
            };
            let hover_fill = if self.palette.is_dark {
                self.palette
                    .toolbar_bg
                    .blend(RgbColor::new(255, 255, 255), 0.125)
            } else {
                self.palette
                    .toolbar_bg
                    .blend(RgbColor::new(255, 255, 255), 0.92)
            };
            let press_fill = if self.palette.is_dark {
                self.palette
                    .toolbar_bg
                    .blend(RgbColor::new(255, 255, 255), 0.175)
            } else {
                self.palette.toolbar_bg.blend(RgbColor::new(0, 0, 0), 0.045)
            };
            let ghost_hover = if self.palette.is_dark {
                self.palette
                    .toolbar_bg
                    .blend(RgbColor::new(255, 255, 255), 0.10)
            } else {
                self.palette.toolbar_bg.blend(RgbColor::new(0, 0, 0), 0.055)
            };
            let ghost_press = if self.palette.is_dark {
                self.palette
                    .toolbar_bg
                    .blend(RgbColor::new(255, 255, 255), 0.16)
            } else {
                self.palette.toolbar_bg.blend(RgbColor::new(0, 0, 0), 0.10)
            };
            let hover_border = self.palette.toolbar_border.blend(self.palette.text, 0.22);
            let press_border = self.palette.toolbar_border.blend(self.palette.text, 0.30);
            let radius = 7.0 * s;

            // 2. 侧边栏折叠/展开图标胶囊按钮
            let sb_rc = self.titlebar_button_rect(TitleBtn::SidebarToggle, cw);
            let sb_open = self.sidebar.as_ref().is_some_and(SidebarView::is_visible);
            let sb_hov = self.hovered_btn == Some(TitleBtn::SidebarToggle);
            let sb_prs = self.pressed_btn == Some(TitleBtn::SidebarToggle);
            if sb_open || sb_hov || sb_prs {
                let (bg_c, bd_c) = if sb_prs {
                    (ghost_press, press_border)
                } else if sb_open {
                    let t = if sb_hov {
                        if self.palette.is_dark { 0.24 } else { 0.16 }
                    } else if self.palette.is_dark {
                        0.17
                    } else {
                        0.11
                    };
                    (
                        self.palette.toolbar_bg.blend(self.palette.link, t),
                        self.palette.toolbar_border.blend(self.palette.link, 0.45),
                    )
                } else {
                    (ghost_hover, self.palette.toolbar_border)
                };
                let bg_br = rt.CreateSolidColorBrush(&bg_c.to_d2d(1.0), None)?;
                let bd_br = rt.CreateSolidColorBrush(&bd_c.to_d2d(1.0), None)?;
                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: sb_rc.left as f32 + 0.5,
                        top: sb_rc.top as f32 + 0.5,
                        right: sb_rc.right as f32 - 0.5,
                        bottom: sb_rc.bottom as f32 - 0.5,
                    },
                    radiusX: radius,
                    radiusY: radius,
                };
                rt.FillRoundedRectangle(&rr, &bg_br);
                rt.DrawRoundedRectangle(&rr, &bd_br, 1.0, None);
            }
            let sb_icon_col = if sb_open {
                self.palette.link
            } else if sb_hov || sb_prs {
                self.palette.heading_text
            } else {
                self.palette.muted_text.blend(self.palette.text, 0.5)
            };
            self.draw_sidebar_toggle_icon_d2d(rt, &sb_rc, sb_open, sb_icon_col, stroke)?;

            // 分隔竖线（位于目录开关与 3 枚胶囊操作按钮之间）
            let vsep_x = (self.dip(74) as f32) + 0.5;
            rt.DrawLine(
                Vector2 {
                    X: vsep_x,
                    Y: 12.0 * s,
                },
                Vector2 {
                    X: vsep_x,
                    Y: tb_h_f - 12.0 * s,
                },
                &border_br,
                1.0,
                None,
            );

            // 3. 圆角胶囊 + 细线微矢量图标操作按钮（阅读态：打开/修改；编辑态：打开/保存）
            let fmt_btn = Self::create_chrome_text_format(dwrite, 12.5 * s, false, false, false);
            let fmt_btn_bold =
                Self::create_chrome_text_format(dwrite, 12.5 * s, true, false, false);
            let is_editing = self.mode == AppMode::Editing;
            let primary_label = if is_editing { "保存" } else { "修改" };
            let capsule_buttons = [
                (TitleBtn::Open, "打开"),
                (TitleBtn::ModePrimary, primary_label),
            ];

            for (btn_kind, label) in capsule_buttons {
                let brc = self.titlebar_button_rect(btn_kind, cw);
                let is_hov = self.hovered_btn == Some(btn_kind);
                let is_prs = self.pressed_btn == Some(btn_kind);
                let is_primary_save = btn_kind == TitleBtn::ModePrimary && is_editing;

                let (fill_c, bd_c, fg_c) = if is_primary_save {
                    let fill_t = if is_prs {
                        if self.palette.is_dark { 0.38 } else { 0.25 }
                    } else if is_hov {
                        if self.palette.is_dark { 0.30 } else { 0.19 }
                    } else if self.dirty {
                        if self.palette.is_dark { 0.25 } else { 0.15 }
                    } else if self.palette.is_dark {
                        0.17
                    } else {
                        0.10
                    };
                    let bd_t = if is_hov || is_prs {
                        0.85
                    } else if self.dirty {
                        0.68
                    } else {
                        0.42
                    };
                    (
                        self.palette.toolbar_bg.blend(self.palette.link, fill_t),
                        self.palette.toolbar_border.blend(self.palette.link, bd_t),
                        self.palette.link,
                    )
                } else if is_prs {
                    (press_fill, press_border, self.palette.heading_text)
                } else if is_hov {
                    let bd = if btn_kind == TitleBtn::ModePrimary {
                        self.palette.toolbar_border.blend(self.palette.link, 0.35)
                    } else {
                        hover_border
                    };
                    (hover_fill, bd, self.palette.heading_text)
                } else {
                    (rest_fill, self.palette.toolbar_border, self.palette.text)
                };

                let fill_br = rt.CreateSolidColorBrush(&fill_c.to_d2d(1.0), None)?;
                let bd_br = rt.CreateSolidColorBrush(&bd_c.to_d2d(1.0), None)?;
                let fg_br = rt.CreateSolidColorBrush(&fg_c.to_d2d(1.0), None)?;

                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: brc.left as f32 + 0.5,
                        top: brc.top as f32 + 0.5,
                        right: brc.right as f32 - 0.5,
                        bottom: brc.bottom as f32 - 0.5,
                    },
                    radiusX: radius,
                    radiusY: radius,
                };
                rt.FillRoundedRectangle(&rr, &fill_br);
                rt.DrawRoundedRectangle(&rr, &bd_br, 1.0, None);

                let icon_cx = brc.left as f32 + 18.0 * s;
                let icon_cy = (brc.top + brc.bottom) as f32 * 0.5;
                let icon_col = if is_primary_save || is_hov || is_prs {
                    fg_c
                } else {
                    self.palette.muted_text.blend(self.palette.text, 0.45)
                };
                let icon_br = rt.CreateSolidColorBrush(&icon_col.to_d2d(1.0), None)?;
                match btn_kind {
                    TitleBtn::Open => {
                        self.draw_open_icon_d2d(factory, rt, icon_cx, icon_cy, &icon_br, stroke)?;
                    }
                    TitleBtn::ModePrimary => {
                        if is_editing {
                            self.draw_save_icon_d2d(
                                factory, rt, icon_cx, icon_cy, &icon_br, stroke,
                            )?;
                        } else {
                            self.draw_edit_icon_d2d(
                                factory, rt, icon_cx, icon_cy, &icon_br, stroke,
                            )?;
                        }
                    }
                    _ => {}
                }

                let active_fmt = if is_primary_save {
                    fmt_btn_bold.as_ref().or(fmt_btn.as_ref())
                } else {
                    fmt_btn.as_ref()
                };
                if let Some(fmt) = active_fmt {
                    let wide: Vec<u16> = label.encode_utf16().collect();
                    let tx = brc.left as f32 + 28.0 * s;
                    let tw = (brc.right as f32 - tx - 4.0 * s).max(16.0);
                    let th = (brc.bottom - brc.top) as f32;
                    if let Ok(layout) = dwrite.CreateTextLayout(&wide, fmt, tw, th) {
                        rt.DrawTextLayout(
                            Vector2 {
                                X: tx,
                                Y: brc.top as f32 - 0.5 * s,
                            },
                            &layout,
                            &fg_br,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        );
                    }
                }
            }

            // 4. 中间区域柔和展示当前文档文件名（窗口过窄时自动收缩避让）
            let about_rc = self.titlebar_button_rect(TitleBtn::About, cw);
            let title_left = self.dip(230);
            let right_guard = if about_rc.right > about_rc.left {
                about_rc.left - self.dip(8)
            } else {
                cw - self.dip(46) * 3 - self.dip(12)
            };
            let title_right = right_guard.max(title_left);
            if title_right - title_left >= self.dip(72) && self.current_doc.is_some() {
                let doc_title = self.current_display_filename();
                if let Some(fmt_title) =
                    Self::create_chrome_text_format(dwrite, 12.5 * s, false, true, true)
                {
                    let wide: Vec<u16> = doc_title.encode_utf16().collect();
                    if let Ok(layout) = dwrite.CreateTextLayout(
                        &wide,
                        &fmt_title,
                        (title_right - title_left) as f32,
                        tb_h_f,
                    ) {
                        rt.DrawTextLayout(
                            Vector2 {
                                X: title_left as f32,
                                Y: 0.0,
                            },
                            &layout,
                            &muted_br,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        );
                    }
                }
            }

            // 5. 最小化左侧「关于 ⓘ」抗锯齿圆角胶囊图标按钮
            if about_rc.right - about_rc.left >= self.dip(22) {
                let is_hov = self.hovered_btn == Some(TitleBtn::About);
                let is_prs = self.pressed_btn == Some(TitleBtn::About);
                if is_hov || is_prs {
                    let bg_br = rt.CreateSolidColorBrush(
                        &(if is_prs { ghost_press } else { ghost_hover }).to_d2d(1.0),
                        None,
                    )?;
                    let rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: about_rc.left as f32 + 0.5,
                            top: about_rc.top as f32 + 0.5,
                            right: about_rc.right as f32 - 0.5,
                            bottom: about_rc.bottom as f32 - 0.5,
                        },
                        radiusX: radius,
                        radiusY: radius,
                    };
                    rt.FillRoundedRectangle(&rr, &bg_br);
                    rt.DrawRoundedRectangle(&rr, &border_br, 1.0, None);
                }
                let about_br = if is_hov || is_prs {
                    &heading_br
                } else {
                    &muted_br
                };
                self.draw_about_icon_d2d(rt, &about_rc, about_br, stroke);
            }

            // 6. 右上角三个 Windows 11 风格抗锯齿系统窗口控制按钮（最小化 / 最大化或还原 / 关闭）
            let close_red_br =
                rt.CreateSolidColorBrush(&RgbColor::new(0xE8, 0x11, 0x23).to_d2d(1.0), None)?;
            let close_press_br =
                rt.CreateSolidColorBrush(&RgbColor::new(0xC5, 0x0F, 0x1F).to_d2d(1.0), None)?;
            let white_br =
                rt.CreateSolidColorBrush(&RgbColor::new(255, 255, 255).to_d2d(1.0), None)?;
            let sys_hov_br = rt.CreateSolidColorBrush(&ghost_hover.to_d2d(1.0), None)?;
            let sys_prs_br = rt.CreateSolidColorBrush(&ghost_press.to_d2d(1.0), None)?;
            let is_maximized = IsZoomed(self.hwnd).as_bool();

            for sys_btn in [TitleBtn::WinMin, TitleBtn::WinMax, TitleBtn::WinClose] {
                let src = self.titlebar_button_rect(sys_btn, cw);
                if src.right <= src.left {
                    continue;
                }
                let is_hov = self.hovered_btn == Some(sys_btn);
                let is_prs = self.pressed_btn == Some(sys_btn);
                let is_close = sys_btn == TitleBtn::WinClose;

                if is_hov || is_prs {
                    let bg_br = if is_close {
                        if is_prs {
                            &close_press_br
                        } else {
                            &close_red_br
                        }
                    } else if is_prs {
                        &sys_prs_br
                    } else {
                        &sys_hov_br
                    };
                    rt.FillRectangle(
                        &D2D_RECT_F {
                            left: src.left as f32,
                            top: src.top as f32,
                            right: src.right as f32,
                            bottom: (src.bottom - 1).max(src.top) as f32,
                        },
                        bg_br,
                    );
                }

                let icon_br = if is_close && (is_hov || is_prs) {
                    &white_br
                } else if is_hov || is_prs {
                    &heading_br
                } else {
                    &text_br
                };
                let cx = (src.left + src.right) as f32 * 0.5;
                let cy = (src.top + src.bottom) as f32 * 0.5;
                let half = 4.8 * s;
                let sw = (1.15 * s).max(1.0);

                match sys_btn {
                    TitleBtn::WinMin => {
                        rt.DrawLine(
                            Vector2 {
                                X: cx - half,
                                Y: cy,
                            },
                            Vector2 {
                                X: cx + half,
                                Y: cy,
                            },
                            icon_br,
                            sw,
                            stroke,
                        );
                    }
                    TitleBtn::WinMax => {
                        let r = 1.2 * s;
                        if is_maximized {
                            let off = 2.0 * s;
                            let front = D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: cx - half,
                                    top: cy - half + off,
                                    right: cx + half - off,
                                    bottom: cy + half,
                                },
                                radiusX: r,
                                radiusY: r,
                            };
                            rt.DrawRoundedRectangle(&front, icon_br, sw, stroke);
                            rt.DrawLine(
                                Vector2 {
                                    X: cx - half + off,
                                    Y: cy - half,
                                },
                                Vector2 {
                                    X: cx + half,
                                    Y: cy - half,
                                },
                                icon_br,
                                sw,
                                stroke,
                            );
                            rt.DrawLine(
                                Vector2 {
                                    X: cx + half,
                                    Y: cy - half,
                                },
                                Vector2 {
                                    X: cx + half,
                                    Y: cy + half - off,
                                },
                                icon_br,
                                sw,
                                stroke,
                            );
                        } else {
                            let box_rr = D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: cx - half,
                                    top: cy - half,
                                    right: cx + half,
                                    bottom: cy + half,
                                },
                                radiusX: r,
                                radiusY: r,
                            };
                            rt.DrawRoundedRectangle(&box_rr, icon_br, sw, stroke);
                        }
                    }
                    TitleBtn::WinClose => {
                        let xh = 4.6 * s;
                        rt.DrawLine(
                            Vector2 {
                                X: cx - xh,
                                Y: cy - xh,
                            },
                            Vector2 {
                                X: cx + xh,
                                Y: cy + xh,
                            },
                            icon_br,
                            sw,
                            stroke,
                        );
                        rt.DrawLine(
                            Vector2 {
                                X: cx + xh,
                                Y: cy - xh,
                            },
                            Vector2 {
                                X: cx - xh,
                                Y: cy + xh,
                            },
                            icon_br,
                            sw,
                            stroke,
                        );
                    }
                    _ => {}
                }
            }

            rt.EndDraw(None, None)
        }
    }

    /// Direct2D 抗锯齿绘制「侧边栏折叠/展开」微矢量图标（圆角外框 + 左侧分栏线 + 展开淡底 + `<`/`>` 尖括号）。
    unsafe fn draw_sidebar_toggle_icon_d2d(
        &self,
        rt: &ID2D1RenderTarget,
        btn_rc: &RECT,
        is_open: bool,
        color: RgbColor,
        stroke: Option<&ID2D1StrokeStyle>,
    ) -> windows::core::Result<()> {
        let s = self.dpi_scale();
        let sw = (1.35 * s).max(1.1);
        let cx = (btn_rc.left + btn_rc.right) as f32 * 0.5;
        let cy = (btn_rc.top + btn_rc.bottom) as f32 * 0.5;
        let hw = 7.6 * s;
        let hh = 6.2 * s;
        let left = cx - hw;
        let top = cy - hh;
        let right = cx + hw;
        let bottom = cy + hh;
        let split_x = left + 5.2 * s;

        unsafe {
            let br = rt.CreateSolidColorBrush(&color.to_d2d(1.0), None)?;
            if is_open {
                let pane_fill = rt.CreateSolidColorBrush(&color.to_d2d(0.20), None)?;
                let pane_rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: left + 0.6 * s,
                        top: top + 0.6 * s,
                        right: split_x,
                        bottom: bottom - 0.6 * s,
                    },
                    radiusX: 1.6 * s,
                    radiusY: 1.6 * s,
                };
                rt.FillRoundedRectangle(&pane_rr, &pane_fill);
            }

            let outer = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left,
                    top,
                    right,
                    bottom,
                },
                radiusX: 2.6 * s,
                radiusY: 2.6 * s,
            };
            rt.DrawRoundedRectangle(&outer, &br, sw, stroke);
            rt.DrawLine(
                Vector2 {
                    X: split_x,
                    Y: top + 0.4 * s,
                },
                Vector2 {
                    X: split_x,
                    Y: bottom - 0.4 * s,
                },
                &br,
                sw,
                stroke,
            );

            let arrow_cx = (split_x + right) * 0.5;
            let aw = 1.9 * s;
            let ah = 2.4 * s;
            if is_open {
                rt.DrawLine(
                    Vector2 {
                        X: arrow_cx + aw * 0.55,
                        Y: cy - ah,
                    },
                    Vector2 {
                        X: arrow_cx - aw * 0.85,
                        Y: cy,
                    },
                    &br,
                    sw,
                    stroke,
                );
                rt.DrawLine(
                    Vector2 {
                        X: arrow_cx - aw * 0.85,
                        Y: cy,
                    },
                    Vector2 {
                        X: arrow_cx + aw * 0.55,
                        Y: cy + ah,
                    },
                    &br,
                    sw,
                    stroke,
                );
            } else {
                rt.DrawLine(
                    Vector2 {
                        X: arrow_cx - aw * 0.55,
                        Y: cy - ah,
                    },
                    Vector2 {
                        X: arrow_cx + aw * 0.85,
                        Y: cy,
                    },
                    &br,
                    sw,
                    stroke,
                );
                rt.DrawLine(
                    Vector2 {
                        X: arrow_cx + aw * 0.85,
                        Y: cy,
                    },
                    Vector2 {
                        X: arrow_cx - aw * 0.55,
                        Y: cy + ah,
                    },
                    &br,
                    sw,
                    stroke,
                );
            }
        }
        Ok(())
    }

    /// Direct2D 抗锯齿绘制「打开」极简文件夹微矢量图标。
    unsafe fn draw_open_icon_d2d(
        &self,
        factory: &ID2D1Factory,
        rt: &ID2D1RenderTarget,
        cx: f32,
        cy: f32,
        br: &windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
        stroke: Option<&ID2D1StrokeStyle>,
    ) -> windows::core::Result<()> {
        let s = self.dpi_scale();
        let sw = (1.3 * s).max(1.05);
        let l = cx - 5.6 * s;
        let r = cx + 5.6 * s;
        let t = cy - 4.4 * s;
        let b = cy + 4.4 * s;
        let tab_b = t + 2.0 * s;

        unsafe {
            let geom = factory.CreatePathGeometry()?;
            let sink = geom.Open()?;
            sink.BeginFigure(Vector2 { X: l, Y: t }, D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddLine(Vector2 {
                X: cx - 1.3 * s,
                Y: t,
            });
            sink.AddLine(Vector2 {
                X: cx + 0.3 * s,
                Y: tab_b,
            });
            sink.AddLine(Vector2 { X: r, Y: tab_b });
            sink.AddLine(Vector2 { X: r, Y: b });
            sink.AddLine(Vector2 { X: l, Y: b });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            rt.DrawGeometry(&geom, br, sw, stroke);
        }
        Ok(())
    }

    /// Direct2D 抗锯齿绘制「修改」极简铅笔微矢量图标。
    unsafe fn draw_edit_icon_d2d(
        &self,
        factory: &ID2D1Factory,
        rt: &ID2D1RenderTarget,
        cx: f32,
        cy: f32,
        br: &windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
        stroke: Option<&ID2D1StrokeStyle>,
    ) -> windows::core::Result<()> {
        let s = self.dpi_scale();
        let sw = (1.3 * s).max(1.05);
        unsafe {
            let geom = factory.CreatePathGeometry()?;
            let sink = geom.Open()?;
            // 极简斜向笔身（左下笔尖 → 右上笔尾）
            sink.BeginFigure(
                Vector2 {
                    X: cx - 4.8 * s,
                    Y: cy + 4.6 * s,
                },
                D2D1_FIGURE_BEGIN_HOLLOW,
            );
            sink.AddLine(Vector2 {
                X: cx - 3.9 * s,
                Y: cy + 1.5 * s,
            });
            sink.AddLine(Vector2 {
                X: cx + 2.2 * s,
                Y: cy - 4.6 * s,
            });
            sink.AddLine(Vector2 {
                X: cx + 4.6 * s,
                Y: cy - 2.2 * s,
            });
            sink.AddLine(Vector2 {
                X: cx - 1.5 * s,
                Y: cy + 3.9 * s,
            });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            rt.DrawGeometry(&geom, br, sw, stroke);

            // 笔尖右侧微底线增强辨识度
            rt.DrawLine(
                Vector2 {
                    X: cx + 0.8 * s,
                    Y: cy + 4.8 * s,
                },
                Vector2 {
                    X: cx + 5.0 * s,
                    Y: cy + 4.8 * s,
                },
                br,
                sw,
                stroke,
            );
        }
        Ok(())
    }

    /// Direct2D 抗锯齿绘制「保存」极简磁盘微矢量图标。
    unsafe fn draw_save_icon_d2d(
        &self,
        factory: &ID2D1Factory,
        rt: &ID2D1RenderTarget,
        cx: f32,
        cy: f32,
        br: &windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
        stroke: Option<&ID2D1StrokeStyle>,
    ) -> windows::core::Result<()> {
        let s = self.dpi_scale();
        let sw = (1.3 * s).max(1.05);
        let l = cx - 4.8 * s;
        let r = cx + 4.8 * s;
        let t = cy - 4.8 * s;
        let b = cy + 4.8 * s;
        let cut = 2.4 * s;
        unsafe {
            let geom = factory.CreatePathGeometry()?;
            let sink = geom.Open()?;
            sink.BeginFigure(Vector2 { X: l, Y: t }, D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddLine(Vector2 { X: r - cut, Y: t });
            sink.AddLine(Vector2 { X: r, Y: t + cut });
            sink.AddLine(Vector2 { X: r, Y: b });
            sink.AddLine(Vector2 { X: l, Y: b });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            rt.DrawGeometry(&geom, br, sw, stroke);

            // 顶部卡槽
            let top_slot = factory.CreatePathGeometry()?;
            let s2 = top_slot.Open()?;
            s2.BeginFigure(
                Vector2 {
                    X: cx - 2.3 * s,
                    Y: t,
                },
                D2D1_FIGURE_BEGIN_HOLLOW,
            );
            s2.AddLine(Vector2 {
                X: cx - 2.3 * s,
                Y: t + 3.0 * s,
            });
            s2.AddLine(Vector2 {
                X: cx + 1.8 * s,
                Y: t + 3.0 * s,
            });
            s2.AddLine(Vector2 {
                X: cx + 1.8 * s,
                Y: t,
            });
            s2.EndFigure(D2D1_FIGURE_END_OPEN);
            s2.Close()?;
            rt.DrawGeometry(&top_slot, br, sw, stroke);

            // 底部标签条
            let bot_slot = factory.CreatePathGeometry()?;
            let s3 = bot_slot.Open()?;
            s3.BeginFigure(
                Vector2 {
                    X: cx - 2.6 * s,
                    Y: b,
                },
                D2D1_FIGURE_BEGIN_HOLLOW,
            );
            s3.AddLine(Vector2 {
                X: cx - 2.6 * s,
                Y: cy + 1.1 * s,
            });
            s3.AddLine(Vector2 {
                X: cx + 2.6 * s,
                Y: cy + 1.1 * s,
            });
            s3.AddLine(Vector2 {
                X: cx + 2.6 * s,
                Y: b,
            });
            s3.EndFigure(D2D1_FIGURE_END_OPEN);
            s3.Close()?;
            rt.DrawGeometry(&bot_slot, br, sw, stroke);
        }
        Ok(())
    }

    /// Direct2D 抗锯齿绘制最小化左侧的「关于 ⓘ」圆圈信息矢量图标。
    unsafe fn draw_about_icon_d2d(
        &self,
        rt: &ID2D1RenderTarget,
        btn_rc: &RECT,
        br: &windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
        stroke: Option<&ID2D1StrokeStyle>,
    ) {
        let s = self.dpi_scale();
        let sw = (1.3 * s).max(1.05);
        let cx = (btn_rc.left + btn_rc.right) as f32 * 0.5;
        let cy = (btn_rc.top + btn_rc.bottom) as f32 * 0.5;
        let r = 6.5 * s;
        unsafe {
            let circle = D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: r,
                radiusY: r,
            };
            rt.DrawEllipse(&circle, br, sw, stroke);

            let dot = D2D1_ELLIPSE {
                point: Vector2 {
                    X: cx,
                    Y: cy - 2.8 * s,
                },
                radiusX: 0.95 * s,
                radiusY: 0.95 * s,
            };
            rt.FillEllipse(&dot, br);

            rt.DrawLine(
                Vector2 {
                    X: cx,
                    Y: cy - 0.5 * s,
                },
                Vector2 {
                    X: cx,
                    Y: cy + 3.4 * s,
                },
                br,
                sw,
                stroke,
            );
        }
    }

    /// 统一拦截全局与模式快捷键。
    fn handle_pre_dispatch_keydown(&mut self, msg: &MSG) -> bool {
        let vk = (msg.wParam.0 & 0xFFFF) as u16;
        let ctrl = (unsafe { GetKeyState(i32::from(VK_CONTROL.0)) } as u16 & 0x8000) != 0;
        let shift = (unsafe { GetKeyState(i32::from(VK_SHIFT.0)) } as u16 & 0x8000) != 0;
        let focus = unsafe { GetFocus() };
        let in_find_input =
            self.find_bar_visible && (focus == self.txt_find || msg.hwnd == self.txt_find);
        let in_editor = self.mode == AppMode::Editing
            && self
                .editor
                .as_ref()
                .is_some_and(|e| focus == e.hwnd() || msg.hwnd == e.hwnd());

        // 1. Ctrl+Shift+R 或 F5：热重载 JSON 配置
        if (ctrl && shift && vk == VK_R.0) || (!ctrl && !shift && vk == VK_F5.0) {
            self.reload_config(true);
            return true;
        }

        // 2. Ctrl+E 或 F2：阅读 ↔ 修改模式一键切换（同步滚动位置）
        if (ctrl && !shift && vk == VK_E.0) || (!ctrl && !shift && vk == VK_F2.0) {
            if self.mode == AppMode::Reading {
                self.enter_editing_mode();
            } else {
                self.handle_exit_edit_with_confirm(false);
            }
            return true;
        }

        // 3. Ctrl+S：修改态原子保存并自动切回阅读模式
        if ctrl && !shift && vk == VK_S.0 {
            if self.mode == AppMode::Editing {
                let _ = self.save_and_switch_to_reading();
            }
            return true;
        }

        // 4. Ctrl+O：系统打开文件对话框
        if ctrl && !shift && vk == VK_O.0 {
            self.handle_open_file_dialog();
            return true;
        }

        // 5. Ctrl+F：阅读态唤起页内查找栏
        if ctrl && !shift && vk == VK_F.0 {
            if self.mode == AppMode::Reading {
                self.open_find_bar();
            }
            return true;
        }

        // 6. Ctrl+C：阅读态复制划词选区到剪贴板
        if ctrl && !shift && vk == VK_C.0 && self.mode == AppMode::Reading && !in_find_input {
            if let Some(reader) = &mut self.reader {
                let _ = reader.copy_selection_to_clipboard();
            }
            return true;
        }

        // 7. Esc：优先关闭查找栏；编辑态确认退回阅读模式；阅读态确认退出软件
        if !ctrl && !shift && vk == VK_ESCAPE.0 {
            if self.find_bar_visible {
                self.close_find_bar();
                return true;
            }
            if self.mode == AppMode::Editing {
                self.handle_exit_edit_with_confirm(true);
                return true;
            }
            self.handle_escape_close_app_confirm();
            return true;
        }

        // 8. 查找输入框 Enter / Shift+Enter 跳转匹配
        if in_find_input && !ctrl && vk == VK_RETURN.0 {
            self.step_find(!shift);
            return true;
        }

        // 9. 编辑区 Tab 插入配置的空格缩进（保留撤销栈）
        if in_editor && !ctrl && !shift && vk == VK_TAB.0 {
            if let Some(ed) = &self.editor {
                ed.insert_tab_spaces();
            }
            return true;
        }

        // 10. 阅读态键盘滚动翻页
        if self.mode == AppMode::Reading && !in_find_input && !ctrl {
            let mut scrolled = false;
            if let Some(reader) = &mut self.reader {
                if vk == VK_NEXT.0 {
                    reader.scroll_page(0.85);
                    scrolled = true;
                } else if vk == VK_PRIOR.0 {
                    reader.scroll_page(-0.85);
                    scrolled = true;
                } else if vk == VK_HOME.0 {
                    reader.scroll_to_top();
                    scrolled = true;
                } else if vk == VK_END.0 {
                    reader.scroll_to_bottom();
                    scrolled = true;
                } else if vk == VK_DOWN.0 {
                    reader.scroll_by(64.0);
                    scrolled = true;
                } else if vk == VK_UP.0 {
                    reader.scroll_by(-64.0);
                    scrolled = true;
                }
            }
            if scrolled {
                self.sync_sidebar_active_heading();
                return true;
            }
        }

        false
    }
}

/// 启动 MDReader 主窗口并运行标准 Win32 消息循环直至窗口关闭。
pub fn run_app_window(
    initial_file: Option<PathBuf>,
    cli_config: Option<PathBuf>,
) -> windows::core::Result<()> {
    let instance: HINSTANCE = unsafe { GetModuleHandleW(None)?.into() };
    register_main_window_class(instance)?;

    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));
    let config_target_path = resolve_config_path(cli_config.as_deref(), &exe_dir);
    let config_load_result =
        load_config_with_source(Some(&config_target_path), cli_config.is_some());
    let config_watcher = ConfigWatcher::new(Some(config_target_path.clone()));
    let config = config_load_result.config.clone();
    let palette = ThemePalette::from_config(&config);

    let history_path = resolve_history_path(&exe_dir);
    let file_history = FileHistory::load(&history_path, current_epoch_secs());

    let win_w = config.window_width as i32;
    let win_h = config.window_height as i32;
    let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let screen_h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let pos_x = ((screen_w - win_w) / 2).max(20);
    let pos_y = ((screen_h - win_h) / 2).max(20);

    let state = Box::new(MainWindowState {
        hwnd: HWND::default(),
        instance,
        cli_config_override: cli_config,
        config_target_path,
        config_load_result,
        config_watcher,
        config,
        palette,
        history_path,
        file_history,
        mode: AppMode::Reading,
        current_doc: None,
        doc_stamp: None,
        dirty: false,
        suppress_change_event: false,
        find_bar_visible: false,
        hovered_btn: None,
        pressed_btn: None,
        tracking_mouse_leave: false,
        sidebar_temporary_open: false,
        sidebar_double_click_pending: false,
        d2d_factory: None,
        dwrite_factory: None,
        round_stroke: None,
        chrome_dc_rt: None,
        chrome_back_buffer: None,
        txt_find: HWND::default(),
        lbl_find_status: HWND::default(),
        ui_font: HFONT::default(),
        cached_font_dpi: 0,
        icon_big: create_app_icon(32),
        icon_small: create_app_icon(16),
        icon_logo: HICON::default(),
        cached_logo_px: 0,
        brush_toolbar: HBRUSH::default(),
        brush_border: HBRUSH::default(),
        brush_bg: HBRUSH::default(),
        brush_input_bg: HBRUSH::default(),
        sidebar: None,
        reader: None,
        editor: None,
    });

    let state_ptr = Box::into_raw(state);
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_ACCEPTFILES,
            MAIN_CLASS_NAME,
            w!("未命名 - 阅读模式 - MDReader"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
            pos_x,
            pos_y,
            win_w,
            win_h,
            None,
            None,
            Some(instance),
            Some(state_ptr.cast::<c_void>()),
        )?
    };

    unsafe {
        let state_ref = &mut *state_ptr;
        state_ref.hwnd = hwnd;

        // 通知系统重新应用自定义 WM_NCCALCSIZE 非客户区裁剪
        apply_dwm_frame_and_dark_mode(hwnd, state_ref.palette.is_dark);
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
        );

        if !state_ref.icon_big.is_invalid() && !state_ref.icon_big.0.is_null() {
            SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(ICON_BIG as usize)),
                Some(LPARAM(state_ref.icon_big.0 as isize)),
            );
        }
        if !state_ref.icon_small.is_invalid() && !state_ref.icon_small.0.is_null() {
            SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(ICON_SMALL as usize)),
                Some(LPARAM(state_ref.icon_small.0 as isize)),
            );
        }
        if let Err(e) = state_ref.init_children() {
            let _ = DestroyWindow(hwnd);
            return Err(e);
        }
        if let Some(path) = initial_file {
            state_ref.open_file(&path);
        } else {
            state_ref.update_window_title();
        }
        let _ = ShowWindow(hwnd, SW_SHOW);
        if let Some(reader) = &state_ref.reader {
            let _ = SetFocus(Some(reader.hwnd()));
        }
    }

    let mut msg = MSG::default();
    loop {
        let ret = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if ret.0 <= 0 {
            break;
        }
        if msg.message == WM_KEYDOWN {
            let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut MainWindowState };
            if !ptr.is_null() {
                let handled = unsafe { (*ptr).handle_pre_dispatch_keydown(&msg) };
                if handled {
                    continue;
                }
            }
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    Ok(())
}

fn register_main_window_class(instance: HINSTANCE) -> windows::core::Result<()> {
    let wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
        lpfnWndProc: Some(main_wnd_proc),
        hInstance: instance,
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW)? },
        lpszClassName: MAIN_CLASS_NAME,
        ..Default::default()
    };
    let atom = unsafe { RegisterClassW(&wc) };
    if atom == 0 {
        let err = windows::core::Error::from_thread();
        if err.code() != HRESULT::from_win32(1410)
            && err.code() != HRESULT::from_win32(ERROR_SUCCESS.0)
        {
            return Err(err);
        }
    }
    Ok(())
}

fn show_message_box(
    parent: HWND,
    title: &str,
    message: &str,
    flags: windows::Win32::UI::WindowsAndMessaging::MESSAGEBOX_STYLE,
) -> windows::Win32::UI::WindowsAndMessaging::MESSAGEBOX_RESULT {
    let title_w: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let msg_w: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        MessageBoxW(
            Some(parent),
            PCWSTR(msg_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            flags,
        )
    }
}

fn show_open_file_dialog(parent: HWND) -> Option<PathBuf> {
    type GetOpenFileNameWFn = unsafe extern "system" fn(*mut OPENFILENAMEW) -> i32;
    let filter: Vec<u16> =
        "Markdown Files (*.md;*.markdown)\0*.md;*.markdown\0All Files (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
    let mut file_buf = vec![0u16; 4096];
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: parent,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        nFilterIndex: 1,
        lpstrFile: PWSTR(file_buf.as_mut_ptr()),
        nMaxFile: file_buf.len() as u32,
        Flags: OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY,
        ..Default::default()
    };
    let ok = unsafe {
        LoadLibraryW(w!("comdlg32.dll"))
            .ok()
            .and_then(|h| GetProcAddress(h, windows::core::s!("GetOpenFileNameW")))
            .is_some_and(|proc| {
                let func: GetOpenFileNameWFn = std::mem::transmute(proc);
                func(&mut ofn) != 0
            })
    };
    if ok {
        let end = file_buf
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(file_buf.len());
        Some(PathBuf::from(std::ffi::OsString::from_wide(
            &file_buf[..end],
        )))
    } else {
        None
    }
}

fn show_save_file_dialog(parent: HWND) -> Option<PathBuf> {
    type GetSaveFileNameWFn = unsafe extern "system" fn(*mut OPENFILENAMEW) -> i32;
    let filter: Vec<u16> = "Markdown Files (*.md)\0*.md\0All Files (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect();
    let def_ext: Vec<u16> = "md\0".encode_utf16().collect();
    let mut file_buf = vec![0u16; 4096];
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: parent,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        nFilterIndex: 1,
        lpstrFile: PWSTR(file_buf.as_mut_ptr()),
        nMaxFile: file_buf.len() as u32,
        lpstrDefExt: PCWSTR(def_ext.as_ptr()),
        Flags: OFN_EXPLORER | OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST,
        ..Default::default()
    };
    let ok = unsafe {
        LoadLibraryW(w!("comdlg32.dll"))
            .ok()
            .and_then(|h| GetProcAddress(h, windows::core::s!("GetSaveFileNameW")))
            .is_some_and(|proc| {
                let func: GetSaveFileNameWFn = std::mem::transmute(proc);
                func(&mut ofn) != 0
            })
    };
    if ok {
        let end = file_buf
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(file_buf.len());
        Some(PathBuf::from(std::ffi::OsString::from_wide(
            &file_buf[..end],
        )))
    } else {
        None
    }
}

fn extract_first_dropped_file(hdrop: HDROP) -> Option<PathBuf> {
    type DragQueryFileWFn = unsafe extern "system" fn(HDROP, u32, *mut u16, u32) -> u32;
    type DragFinishFn = unsafe extern "system" fn(HDROP);
    unsafe {
        let hmod = LoadLibraryW(w!("shell32.dll")).ok()?;
        let q_proc = GetProcAddress(hmod, windows::core::s!("DragQueryFileW"))?;
        let f_proc = GetProcAddress(hmod, windows::core::s!("DragFinish"))?;
        let drag_query: DragQueryFileWFn = std::mem::transmute(q_proc);
        let drag_finish: DragFinishFn = std::mem::transmute(f_proc);

        let count = drag_query(hdrop, 0xFFFF_FFFF, std::ptr::null_mut(), 0);
        let mut dropped_path = None;
        if count > 0 {
            let len = drag_query(hdrop, 0, std::ptr::null_mut(), 0);
            if len > 0 {
                let mut buf = vec![0u16; len as usize + 2];
                let copied = drag_query(hdrop, 0, buf.as_mut_ptr(), buf.len() as u32);
                if copied > 0 {
                    dropped_path = Some(PathBuf::from(std::ffi::OsString::from_wide(
                        &buf[..copied as usize],
                    )));
                }
            }
        }
        drag_finish(hdrop);
        dropped_path
    }
}

fn lparam_xy(lparam: LPARAM) -> (i32, i32) {
    let x = (lparam.0 & 0xFFFF) as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    (x, y)
}

unsafe extern "system" fn main_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_CREATE {
        let cs = unsafe { &*(lparam.0 as *const CREATESTRUCTW) };
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        }
        return LRESULT(0);
    }

    // 自定义非客户区尺寸：保留左/右/下原生缩放边框与阴影，移除系统顶部标准标题栏
    if msg == WM_NCCALCSIZE && wparam.0 != 0 {
        let params = unsafe { &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS) };
        let orig_top = params.rgrc[0].top;
        let def_res = unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        if unsafe { IsZoomed(hwnd).as_bool() } {
            let mon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if unsafe { GetMonitorInfoW(mon, &mut mi).as_bool() } {
                params.rgrc[0].top = mi.rcWork.top;
            }
        } else {
            params.rgrc[0].top = orig_top;
        }
        return def_res;
    }

    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut MainWindowState };
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let state = unsafe { &mut *ptr };

    match msg {
        WM_NCHITTEST => {
            let def_hit = unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
            let dh = def_hit.0 as u32;
            if matches!(
                dh,
                HTLEFT | HTRIGHT | HTBOTTOM | HTBOTTOMLEFT | HTBOTTOMRIGHT
            ) {
                return def_hit;
            }

            let (sx, sy) = lparam_xy(lparam);
            let mut pt = POINT { x: sx, y: sy };
            let _ = unsafe { ScreenToClient(hwnd, &mut pt) };

            let mut rc = RECT::default();
            let _ = unsafe { GetClientRect(hwnd, &mut rc) };
            let cw = (rc.right - rc.left).max(1);

            // 非最大化时顶部 5 DIP 留作窗口上边缘拖拽缩放热区
            if !unsafe { IsZoomed(hwnd).as_bool() } && pt.y >= 0 && pt.y < state.dip(5) {
                if pt.x < state.dip(8) {
                    return LRESULT(HTTOPLEFT as isize);
                }
                if pt.x >= cw - state.dip(8) {
                    return LRESULT(HTTOPRIGHT as isize);
                }
                return LRESULT(HTTOP as isize);
            }

            if pt.y >= 0 && pt.y < state.titlebar_height_px() {
                if state.hit_test_titlebar_btn(pt.x, pt.y, cw).is_some() {
                    return LRESULT(HTCLIENT as isize);
                }
                return LRESULT(HTCAPTION as isize);
            }

            LRESULT(HTCLIENT as isize)
        }
        WM_NCMOUSEMOVE => {
            if state.hovered_btn.is_some() {
                state.hovered_btn = None;
                state.invalidate_titlebar();
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_SETCURSOR => {
            let hit = (lparam.0 & 0xFFFF) as u32;
            if hit == HTCLIENT {
                let cursor_id = if state.hovered_btn.is_some() {
                    IDC_HAND
                } else {
                    IDC_ARROW
                };
                if let Ok(cur) = unsafe { LoadCursorW(None, cursor_id) } {
                    unsafe {
                        SetCursor(Some(cur));
                    }
                    return LRESULT(1);
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_ERASEBKGND => {
            state.paint_chrome(HDC(wparam.0 as *mut c_void));
            LRESULT(1)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            state.paint_chrome(hdc);
            unsafe {
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        WM_PRINTCLIENT => {
            state.paint_chrome(HDC(wparam.0 as *mut c_void));
            LRESULT(0)
        }
        WM_SIZE => {
            state.layout_children();
            state.invalidate_titlebar();
            LRESULT(0)
        }
        WM_PARENTNOTIFY => {
            let child_event = (wparam.0 & 0xFFFF) as u32;
            let child_id = ((wparam.0 >> 16) & 0xFFFF) as u16;
            if matches!(child_event, WM_LBUTTONDOWN | WM_RBUTTONDOWN)
                && child_id != crate::ui::IDC_SIDEBAR
            {
                state.dismiss_temporary_sidebar();
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_RBUTTONDOWN => {
            state.dismiss_temporary_sidebar();
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_NCLBUTTONDOWN => {
            if wparam.0 as u32 == HTCAPTION {
                state.dismiss_temporary_sidebar();
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_EXITSIZEMOVE => {
            state.fit_snapped_window_to_page_width();
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let suggested = unsafe { &*(lparam.0 as *const RECT) };
            unsafe {
                let _ = MoveWindow(
                    hwnd,
                    suggested.left,
                    suggested.top,
                    suggested.right - suggested.left,
                    suggested.bottom - suggested.top,
                    true,
                );
            }
            state.ensure_dpi_resources();
            state.layout_children();
            state.invalidate_titlebar();
            LRESULT(0)
        }
        WM_CTLCOLORSTATIC => {
            let hdc = HDC(wparam.0 as *mut c_void);
            unsafe {
                SetTextColor(hdc, state.palette.text.to_colorref());
                SetBkColor(hdc, state.palette.toolbar_bg.to_colorref());
                SetBkMode(hdc, TRANSPARENT);
            }
            LRESULT(state.brush_toolbar.0 as isize)
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut c_void);
            let input_bg: COLORREF = if state.palette.is_dark {
                RgbColor::new(0x18, 0x18, 0x1B).to_colorref()
            } else {
                RgbColor::new(0xFF, 0xFF, 0xFF).to_colorref()
            };
            unsafe {
                SetTextColor(hdc, state.palette.text.to_colorref());
                SetBkColor(hdc, input_bg);
            }
            LRESULT(state.brush_input_bg.0 as isize)
        }
        WM_COMMAND => {
            let ctrl_id = (wparam.0 & 0xFFFF) as u16;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            match (ctrl_id, code) {
                (crate::ui::IDC_EDITOR, EN_CHANGE) => {
                    if !state.suppress_change_event
                        && state.mode == AppMode::Editing
                        && !state.dirty
                    {
                        state.dirty = true;
                        state.update_window_title();
                    }
                    LRESULT(0)
                }
                (IDC_FIND_INPUT, EN_CHANGE) => {
                    if state.find_bar_visible {
                        state.on_find_text_changed();
                    }
                    LRESULT(0)
                }
                _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
            }
        }
        WM_APP_SIDEBAR_OUTLINE_JUMP => {
            let block_idx = wparam.0;
            let start_line = lparam.0.max(0) as usize;
            if state.mode == AppMode::Reading {
                if let Some(reader) = &mut state.reader {
                    reader.scroll_to_block(block_idx);
                    let _ = unsafe { SetFocus(Some(reader.hwnd())) };
                }
                state.sync_sidebar_active_heading();
            } else if let Some(editor) = &state.editor {
                editor.scroll_to_source_line(start_line);
                let _ = unsafe { SetFocus(Some(editor.hwnd())) };
            }
            LRESULT(0)
        }
        WM_APP_SIDEBAR_HISTORY_OPEN => {
            let idx = wparam.0;
            if let Some(entry) = state.file_history.entries.get(idx).cloned() {
                let target = PathBuf::from(&entry.path);
                let already_same = state
                    .current_doc
                    .as_ref()
                    .is_some_and(|d| d.path == target && state.mode == AppMode::Reading);
                if !already_same && state.confirm_discard_or_save_if_dirty() {
                    state.open_file(&target);
                }
            }
            LRESULT(0)
        }
        WM_APP_SIDEBAR_HISTORY_DELETE => {
            let idx = wparam.0;
            if state.file_history.remove_at(idx) {
                let _ = state.file_history.save(&state.history_path);
                let cur_path = state.current_doc.as_ref().map(|d| d.path.as_path());
                if let Some(sb) = &mut state.sidebar {
                    sb.set_history(state.file_history.entries.clone(), cur_path);
                }
            }
            LRESULT(0)
        }
        WM_APP_SIDEBAR_HISTORY_CLEAR => {
            if !state.file_history.entries.is_empty() {
                let ans = show_message_box(
                    hwnd,
                    "清空历史记录",
                    "确定清空全部文件历史记录吗？\n（仅清除打开记录，不会删除本地原文件）",
                    MB_OKCANCEL | MB_ICONQUESTION,
                );
                if ans == IDOK && state.file_history.clear() {
                    let _ = state.file_history.save(&state.history_path);
                    let cur_path = state.current_doc.as_ref().map(|d| d.path.as_path());
                    if let Some(sb) = &mut state.sidebar {
                        sb.set_history(Vec::new(), cur_path);
                    }
                }
            }
            LRESULT(0)
        }
        WM_APP_READER_SCROLLED => {
            state.sync_sidebar_active_heading();
            if state.mode == AppMode::Reading && state.current_doc.is_some() {
                unsafe {
                    let _ = KillTimer(Some(hwnd), TIMER_SAVE_READING_POSITION);
                    let _ = SetTimer(Some(hwnd), TIMER_SAVE_READING_POSITION, 500, None);
                }
            }
            LRESULT(0)
        }
        WM_APP_READER_TASK_TOGGLE => {
            let block_idx = wparam.0;
            let marker_offset = lparam.0.max(0) as usize;
            state.toggle_reader_task_checkbox(block_idx, marker_offset);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            if state.mode == AppMode::Reading
                && let Some(reader) = &mut state.reader
            {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
                reader.handle_wheel_delta(delta);
                state.sync_sidebar_active_heading();
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_MOUSEMOVE => {
            if !state.tracking_mouse_leave {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                if unsafe { TrackMouseEvent(&mut tme) }.is_ok() {
                    state.tracking_mouse_leave = true;
                }
            }

            let (x, y) = lparam_xy(lparam);
            let mut rc = RECT::default();
            let _ = unsafe { GetClientRect(hwnd, &mut rc) };
            let cw = (rc.right - rc.left).max(1);

            let next_hov = state.hit_test_titlebar_btn(x, y, cw);
            if next_hov != state.hovered_btn {
                state.hovered_btn = next_hov;
                state.invalidate_titlebar();
            }

            let top_offset = state.titlebar_height_px() + state.findbar_height_px();
            let sb_w = state.sidebar_width_px();
            if state.pressed_btn.is_none()
                && state.mode == AppMode::Reading
                && y >= top_offset
                && let Some(reader) = &mut state.reader
            {
                let rx = (x - sb_w).max(0);
                let ry = (y - top_offset).max(0);
                reader.forward_mouse_move(rx, ry);
                return LRESULT(0);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            state.tracking_mouse_leave = false;
            if state.hovered_btn.is_some() {
                state.hovered_btn = None;
                state.invalidate_titlebar();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = lparam_xy(lparam);
            let mut rc = RECT::default();
            let _ = unsafe { GetClientRect(hwnd, &mut rc) };
            let cw = (rc.right - rc.left).max(1);

            let hit_btn = state.hit_test_titlebar_btn(x, y, cw);
            if hit_btn != Some(TitleBtn::SidebarToggle) {
                state.dismiss_temporary_sidebar();
            }
            if let Some(btn) = hit_btn {
                state.pressed_btn = Some(btn);
                let _ = unsafe { SetCapture(hwnd) };
                state.invalidate_titlebar();
                return LRESULT(0);
            }

            let top_offset = state.titlebar_height_px() + state.findbar_height_px();
            let sb_w = state.sidebar_width_px();
            if state.mode == AppMode::Reading
                && y >= top_offset
                && x >= sb_w
                && let Some(reader) = &mut state.reader
            {
                reader.forward_mouse_down(x - sb_w, y - top_offset);
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_LBUTTONDBLCLK => {
            let (x, y) = lparam_xy(lparam);
            let mut rc = RECT::default();
            let _ = unsafe { GetClientRect(hwnd, &mut rc) };
            let cw = (rc.right - rc.left).max(1);
            if state.hit_test_titlebar_btn(x, y, cw) == Some(TitleBtn::SidebarToggle) {
                state.sidebar_double_click_pending = true;
                state.pressed_btn = Some(TitleBtn::SidebarToggle);
                let _ = unsafe { SetCapture(hwnd) };
                state.invalidate_titlebar();
                return LRESULT(0);
            }
            state.dismiss_temporary_sidebar();
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_LBUTTONUP => {
            let (x, y) = lparam_xy(lparam);
            if let Some(pressed) = state.pressed_btn.take() {
                let _ = unsafe { ReleaseCapture() };
                let mut rc = RECT::default();
                let _ = unsafe { GetClientRect(hwnd, &mut rc) };
                let cw = (rc.right - rc.left).max(1);
                let released_on = state.hit_test_titlebar_btn(x, y, cw);
                state.hovered_btn = released_on;
                state.invalidate_titlebar();
                if released_on == Some(pressed) {
                    state.activate_titlebar_button(pressed);
                } else if pressed == TitleBtn::SidebarToggle {
                    state.sidebar_double_click_pending = false;
                }
                return LRESULT(0);
            }

            let top_offset = state.titlebar_height_px() + state.findbar_height_px();
            let sb_w = state.sidebar_width_px();
            if state.mode == AppMode::Reading
                && let Some(reader) = &mut state.reader
            {
                reader.forward_mouse_up((x - sb_w).max(0), (y - top_offset).max(0));
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_DROPFILES => {
            let hdrop = HDROP(wparam.0 as *mut c_void);
            if let Some(path) = extract_first_dropped_file(hdrop)
                && state.confirm_discard_or_save_if_dirty()
            {
                state.open_file(&path);
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            let active_state = (wparam.0 & 0xFFFF) as u16;
            if active_state != 0 {
                state.poll_external_changes();
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_TIMER => {
            if wparam.0 == TIMER_WATCH_CHANGES {
                state.poll_external_changes();
            } else if wparam.0 == TIMER_SAVE_READING_POSITION {
                unsafe {
                    let _ = KillTimer(Some(hwnd), TIMER_SAVE_READING_POSITION);
                }
                state.persist_current_reading_position();
            }
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            state.on_system_theme_changed();
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_CLOSE => {
            if !state.confirm_discard_or_save_if_dirty() {
                return LRESULT(0);
            }
            unsafe {
                let _ = KillTimer(Some(hwnd), TIMER_SAVE_READING_POSITION);
            }
            state.persist_current_reading_position();
            state.persist_window_geometry_if_safe();
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe {
                let _ = KillTimer(Some(hwnd), TIMER_WATCH_CHANGES);
                let _ = KillTimer(Some(hwnd), TIMER_SAVE_READING_POSITION);
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        WM_NCDESTROY => {
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let boxed = Box::from_raw(ptr);
                for b in [
                    boxed.brush_toolbar,
                    boxed.brush_border,
                    boxed.brush_bg,
                    boxed.brush_input_bg,
                ] {
                    if !b.is_invalid() && !b.0.is_null() {
                        let _ = DeleteObject(HGDIOBJ(b.0));
                    }
                }
                if !boxed.ui_font.is_invalid() && !boxed.ui_font.0.is_null() {
                    let _ = DeleteObject(HGDIOBJ(boxed.ui_font.0));
                }
                for ic in [boxed.icon_big, boxed.icon_small, boxed.icon_logo] {
                    if !ic.is_invalid() && !ic.0.is_null() {
                        let _ = DestroyIcon(ic);
                    }
                }
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests {
    use super::{APP_ICON_ICO, select_ico_png_frame};

    fn png_dimensions(png: &[u8]) -> Option<(u32, u32)> {
        if png.len() < 24 || !png.starts_with(b"\x89PNG\r\n\x1a\n") {
            return None;
        }
        let w = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
        let h = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
        Some((w, h))
    }

    #[test]
    fn test_select_ico_png_frame_picks_best_resolution() {
        assert_eq!(
            select_ico_png_frame(APP_ICON_ICO, 16).and_then(png_dimensions),
            Some((16, 16))
        );
        assert_eq!(
            select_ico_png_frame(APP_ICON_ICO, 20).and_then(png_dimensions),
            Some((20, 20))
        );
        assert_eq!(
            select_ico_png_frame(APP_ICON_ICO, 25).and_then(png_dimensions),
            Some((32, 32))
        );
        assert_eq!(
            select_ico_png_frame(APP_ICON_ICO, 32).and_then(png_dimensions),
            Some((32, 32))
        );
        assert_eq!(
            select_ico_png_frame(APP_ICON_ICO, 48).and_then(png_dimensions),
            Some((48, 48))
        );
        assert_eq!(
            select_ico_png_frame(APP_ICON_ICO, 256).and_then(png_dimensions),
            Some((256, 256))
        );
        assert_eq!(
            select_ico_png_frame(APP_ICON_ICO, 512).and_then(png_dimensions),
            Some((256, 256))
        );
    }

    #[test]
    fn test_select_ico_png_frame_handles_corrupt_or_truncated_inputs() {
        assert!(select_ico_png_frame(&[], 32).is_none());
        assert!(select_ico_png_frame(&[0, 0, 1, 0, 1, 0], 32).is_none());
        assert!(select_ico_png_frame(&APP_ICON_ICO[..12], 32).is_none());
    }
}
