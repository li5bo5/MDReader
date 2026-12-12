//! 左侧极简目录栏组件：默认收起、顶部双 Tab 切换（「大纲目录」+ 7 天「文件历史」），
//! Direct2D 软件双缓冲抗锯齿自绘，支持历史条目右侧小热区 Z 轴浮层删除与底部固定清空栏。

use std::ffi::c_void;
use std::path::Path;
use std::sync::OnceLock;

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_IGNORE, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_CAP_STYLE_ROUND,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_LINE_JOIN_ROUND,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE,
    D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES, D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE,
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1RenderTarget, ID2D1SolidColorBrush,
    ID2D1StrokeStyle,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory,
    IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection,
    CreateSolidBrush, DIB_RGB_COLORS, DeleteDC, DeleteObject, EndPaint, FillRect, HBITMAP, HDC,
    HGDIOBJ, InvalidateRect, PAINTSTRUCT, SRCCOPY, ScreenToClient, SelectObject,
};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, GWLP_USERDATA,
    GetClientRect, GetCursorPos, GetParent, GetWindowLongPtrW, HMENU, IDC_ARROW, IDC_HAND,
    LoadCursorW, MoveWindow, PostMessageW, RegisterClassW, SW_HIDE, SW_SHOW, SetCursor,
    SetWindowLongPtrW, ShowWindow, WM_CREATE, WM_ERASEBKGND, WM_LBUTTONDOWN, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_NCDESTROY, WM_PAINT, WM_PRINTCLIENT, WM_SETCURSOR, WM_SIZE, WNDCLASSW,
    WS_CHILD, WS_CLIPSIBLINGS,
};
use windows::core::{Interface, PCWSTR, w};
use windows_numerics::Vector2;

use crate::core::history::{HistoryEntry, current_epoch_secs};
use crate::core::markdown::OutlineItem;
use crate::ui::theme::{RgbColor, ThemePalette};
use crate::ui::{
    IDC_SIDEBAR, WM_APP_SIDEBAR_HISTORY_CLEAR, WM_APP_SIDEBAR_HISTORY_DELETE,
    WM_APP_SIDEBAR_HISTORY_OPEN, WM_APP_SIDEBAR_OUTLINE_JUMP,
};

/// 侧边栏窗口类名。
const SIDEBAR_CLASS_NAME: PCWSTR = w!("MDReaderSidebar");

/// 侧边栏默认逻辑宽度（DIP）。
pub const SIDEBAR_WIDTH_DIP: i32 = 236;

/// 顶部双 Tab 栏高度（DIP）。
const TAB_BAR_HEIGHT_DIP: i32 = 36;

/// 大纲单行高度（DIP）。
const OUTLINE_ROW_HEIGHT_DIP: i32 = 30;

/// 历史单行高度（DIP）。
const HISTORY_ROW_HEIGHT_DIP: i32 = 46;

/// 历史面板最底部固定「清空历史记录」栏高度（DIP）。
const HISTORY_FOOTER_HEIGHT_DIP: i32 = 40;

/// 侧边栏激活标签页。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SidebarTab {
    /// 大纲目录（展开后默认选中）。
    #[default]
    Outline,
    /// 最近 7 天文件历史。
    History,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HoverTarget {
    None,
    Tab(SidebarTab),
    Row(usize),
    /// 历史条目右侧小热区（鼠标移入后在文字 Z 轴上方浮现删除按钮）。
    HistoryDelete(usize),
    /// 「文件历史」底部固定清空按钮。
    ClearHistoryBtn,
}

/// 侧边栏按需懒分配的软件双缓冲 32bpp DIBSection（默认收起时不分配）。
struct SidebarBackBuffer {
    mem_dc: HDC,
    bitmap: HBITMAP,
    old_obj: HGDIOBJ,
    width: i32,
    height: i32,
}

impl SidebarBackBuffer {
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

impl Drop for SidebarBackBuffer {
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

struct SidebarState {
    hwnd: HWND,
    palette: ThemePalette,
    tab: SidebarTab,
    outline: Vec<OutlineItem>,
    active_block_index: Option<usize>,
    history: Vec<HistoryEntry>,
    current_file_path: Option<String>,

    scroll_y_px: i32,
    hover: HoverTarget,
    tracking_leave: bool,

    // 按需懒加载的 Direct2D / DirectWrite 软件绘图资源（收起时不占内存）
    d2d_factory: Option<ID2D1Factory>,
    dwrite_factory: Option<IDWriteFactory>,
    round_stroke: Option<ID2D1StrokeStyle>,
    dc_rt: Option<ID2D1DCRenderTarget>,
    back_buffer: Option<SidebarBackBuffer>,
}

/// 左侧目录栏封装句柄。
pub struct SidebarView {
    hwnd: HWND,
    state_ptr: *mut SidebarState,
    visible: bool,
}

static SIDEBAR_CLASS_REGISTERED: OnceLock<bool> = OnceLock::new();

fn register_sidebar_class(instance: HINSTANCE) {
    SIDEBAR_CLASS_REGISTERED.get_or_init(|| unsafe {
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(sidebar_wnd_proc),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: SIDEBAR_CLASS_NAME,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);
        true
    });
}

fn rect_contains(rc: &RECT, x: i32, y: i32) -> bool {
    x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom
}

impl SidebarView {
    /// 创建左侧目录栏子窗口（默认收起隐藏，展开后默认选中「大纲目录」Tab）。
    pub fn create(
        parent: HWND,
        instance: HINSTANCE,
        palette: ThemePalette,
    ) -> windows::core::Result<Self> {
        register_sidebar_class(instance);

        let state = Box::new(SidebarState {
            hwnd: HWND::default(),
            palette,
            tab: SidebarTab::Outline,
            outline: Vec::new(),
            active_block_index: None,
            history: Vec::new(),
            current_file_path: None,
            scroll_y_px: 0,
            hover: HoverTarget::None,
            tracking_leave: false,
            d2d_factory: None,
            dwrite_factory: None,
            round_stroke: None,
            dc_rt: None,
            back_buffer: None,
        });
        let state_ptr = Box::into_raw(state);

        let hwnd = unsafe {
            CreateWindowExW(
                Default::default(),
                SIDEBAR_CLASS_NAME,
                w!(""),
                WS_CHILD | WS_CLIPSIBLINGS,
                0,
                0,
                SIDEBAR_WIDTH_DIP,
                600,
                Some(parent),
                Some(HMENU(IDC_SIDEBAR as usize as *mut c_void)),
                Some(instance),
                Some(state_ptr.cast::<c_void>()),
            )?
        };

        unsafe {
            (*state_ptr).hwnd = hwnd;
        }

        Ok(Self {
            hwnd,
            state_ptr,
            visible: false,
        })
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
        unsafe {
            let _ = ShowWindow(self.hwnd, if visible { SW_SHOW } else { SW_HIDE });
        }
        if !visible {
            let s = self.state_mut();
            s.hover = HoverTarget::None;
            s.tracking_leave = false;
        }
    }

    pub fn toggle_visible(&mut self) -> bool {
        self.set_visible(!self.visible);
        self.visible
    }

    pub fn set_bounds(&self, x: i32, y: i32, w: i32, h: i32) {
        unsafe {
            let _ = MoveWindow(self.hwnd, x, y, w.max(1), h.max(1), true);
        }
    }

    fn state_mut(&mut self) -> &mut SidebarState {
        unsafe { &mut *self.state_ptr }
    }

    pub fn apply_palette(&mut self, palette: ThemePalette) {
        let s = self.state_mut();
        s.palette = palette;
        s.invalidate();
    }

    pub fn set_outline(&mut self, outline: Vec<OutlineItem>, active_block_index: Option<usize>) {
        let s = self.state_mut();
        s.outline = outline;
        s.active_block_index = active_block_index;
        if s.tab == SidebarTab::Outline {
            s.clamp_scroll();
        }
        s.invalidate();
    }

    pub fn set_active_heading(&mut self, active_block_index: Option<usize>) {
        let s = self.state_mut();
        if s.active_block_index != active_block_index {
            s.active_block_index = active_block_index;
            if s.tab == SidebarTab::Outline {
                s.invalidate();
            }
        }
    }

    pub fn set_history(&mut self, entries: Vec<HistoryEntry>, current_path: Option<&Path>) {
        let is_vis = self.visible;
        let s = self.state_mut();
        s.history = entries;
        s.current_file_path = current_path.map(|p| {
            let raw = p.to_string_lossy();
            raw.strip_prefix(r"\\?\")
                .map(str::to_string)
                .unwrap_or_else(|| raw.into_owned())
        });
        if s.tab == SidebarTab::History {
            s.clamp_scroll();
            if is_vis {
                s.refresh_hover_from_cursor();
            } else {
                s.hover = HoverTarget::None;
            }
        }
        s.invalidate();
    }
}

impl SidebarState {
    fn dpi(&self) -> u32 {
        let d = unsafe { GetDpiForWindow(self.hwnd) };
        if d > 0 { d } else { 96 }
    }

    fn dpi_scale(&self) -> f32 {
        self.dpi() as f32 / 96.0
    }

    fn scale(&self, dip: i32) -> i32 {
        ((dip as f32) * self.dpi_scale()).round() as i32
    }

    fn client_size(&self) -> (i32, i32) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        ((rc.right - rc.left).max(1), (rc.bottom - rc.top).max(1))
    }

    fn row_height_px(&self) -> i32 {
        match self.tab {
            SidebarTab::Outline => self.scale(OUTLINE_ROW_HEIGHT_DIP),
            SidebarTab::History => self.scale(HISTORY_ROW_HEIGHT_DIP),
        }
    }

    fn footer_height_px(&self) -> i32 {
        match self.tab {
            SidebarTab::Outline => 0,
            SidebarTab::History => self.scale(HISTORY_FOOTER_HEIGHT_DIP),
        }
    }

    fn list_bottom_px(&self, ch: i32) -> i32 {
        (ch - self.footer_height_px()).max(self.scale(TAB_BAR_HEIGHT_DIP))
    }

    fn item_count(&self) -> usize {
        match self.tab {
            SidebarTab::Outline => self.outline.len(),
            SidebarTab::History => self.history.len(),
        }
    }

    fn content_height_px(&self) -> i32 {
        (self.item_count() as i32) * self.row_height_px() + self.scale(12)
    }

    fn clamp_scroll(&mut self) {
        let (_, ch) = self.client_size();
        let tab_h = self.scale(TAB_BAR_HEIGHT_DIP);
        let list_h = (self.list_bottom_px(ch) - tab_h).max(1);
        let max_scroll = (self.content_height_px() - list_h).max(0);
        self.scroll_y_px = self.scroll_y_px.clamp(0, max_scroll);
    }

    /// 计算底部固定「清空历史记录」按钮矩形。
    fn clear_button_rect(&self, cw: i32, ch: i32) -> RECT {
        let list_bottom = self.list_bottom_px(ch);
        let pad_x = self.scale(10);
        let pad_y = self.scale(6);
        RECT {
            left: pad_x,
            top: list_bottom + pad_y,
            right: (cw - pad_x - 1).max(pad_x + 1),
            bottom: (ch - pad_y).max(list_bottom + pad_y + 1),
        }
    }

    /// 计算历史条目 `idx` 的右侧删除触发小热区与浮层删除按钮视觉矩形。
    fn history_delete_rects(&self, idx: usize, cw: i32) -> (RECT, RECT) {
        let tab_h = self.scale(TAB_BAR_HEIGHT_DIP);
        let pad_x = self.scale(8);
        let row_h = self.scale(HISTORY_ROW_HEIGHT_DIP);
        let y0 = tab_h + self.scale(6) + (idx as i32) * row_h - self.scroll_y_px;
        let y1 = y0 + row_h;

        let hit_zone = RECT {
            left: (cw - pad_x - self.scale(36)).max(pad_x),
            top: y0 + self.scale(4),
            right: cw - pad_x - 2,
            bottom: y1 - self.scale(4),
        };

        let btn_size = self.scale(22);
        let bx1 = cw - pad_x - self.scale(8);
        let bx0 = bx1 - btn_size;
        let by0 = y0 + (row_h - btn_size) / 2;
        let by1 = by0 + btn_size;
        let visual_btn = RECT {
            left: bx0,
            top: by0,
            right: bx1,
            bottom: by1,
        };
        (hit_zone, visual_btn)
    }

    fn hit_test(&self, x: i32, y: i32) -> HoverTarget {
        let (cw, ch) = self.client_size();
        if x < 0 || y < 0 || x >= cw || y >= ch {
            return HoverTarget::None;
        }
        let tab_h = self.scale(TAB_BAR_HEIGHT_DIP);
        if y < tab_h {
            return if x < cw / 2 {
                HoverTarget::Tab(SidebarTab::Outline)
            } else {
                HoverTarget::Tab(SidebarTab::History)
            };
        }

        let list_bottom = self.list_bottom_px(ch);
        if self.tab == SidebarTab::History && y >= list_bottom {
            if !self.history.is_empty() && rect_contains(&self.clear_button_rect(cw, ch), x, y) {
                return HoverTarget::ClearHistoryBtn;
            }
            return HoverTarget::None;
        }

        let count = self.item_count();
        if count == 0 {
            return HoverTarget::None;
        }
        let rel_y = y - tab_h - self.scale(6) + self.scroll_y_px;
        if rel_y < 0 {
            return HoverTarget::None;
        }
        let idx = (rel_y / self.row_height_px().max(1)) as usize;
        if idx >= count {
            return HoverTarget::None;
        }

        if self.tab == SidebarTab::History {
            let (hit_zone, _) = self.history_delete_rects(idx, cw);
            if rect_contains(&hit_zone, x, y) {
                return HoverTarget::HistoryDelete(idx);
            }
        }
        HoverTarget::Row(idx)
    }

    fn refresh_hover_from_cursor(&mut self) {
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_ok()
            && unsafe { ScreenToClient(self.hwnd, &mut pt) }.as_bool()
        {
            self.hover = self.hit_test(pt.x, pt.y);
        } else {
            self.hover = HoverTarget::None;
        }
    }

    fn invalidate(&self) {
        if !self.hwnd.is_invalid() && !self.hwnd.0.is_null() {
            let _ = unsafe { InvalidateRect(Some(self.hwnd), None, false) };
        }
    }

    fn sidebar_bg(&self) -> RgbColor {
        if self.palette.is_dark {
            self.palette.toolbar_bg
        } else {
            self.palette.background.blend(self.palette.toolbar_bg, 0.55)
        }
    }

    fn ensure_d2d(&mut self) -> Option<(IDWriteFactory, ID2D1DCRenderTarget)> {
        if self.d2d_factory.is_none() {
            self.d2d_factory =
                unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }.ok();
        }
        if self.dwrite_factory.is_none() {
            self.dwrite_factory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.ok();
        }
        let factory = self.d2d_factory.as_ref()?;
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

        if self.dc_rt.is_none() {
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
            self.dc_rt = unsafe { factory.CreateDCRenderTarget(&props) }.ok();
        }
        Some((dwrite, self.dc_rt.clone()?))
    }

    fn create_text_format(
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

    fn draw_text(
        dwrite: &IDWriteFactory,
        rt: &ID2D1RenderTarget,
        fmt: &IDWriteTextFormat,
        text: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        brush: &ID2D1SolidColorBrush,
    ) {
        if w <= 1.0 || h <= 1.0 {
            return;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        if let Ok(layout) = unsafe { dwrite.CreateTextLayout(&wide, fmt, w, h) } {
            unsafe {
                rt.DrawTextLayout(
                    Vector2 { X: x, Y: y },
                    &layout,
                    brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                );
            }
        }
    }

    fn draw_trash_icon(
        &self,
        rt: &ID2D1RenderTarget,
        cx: f32,
        cy: f32,
        brush: &ID2D1SolidColorBrush,
        stroke: Option<&ID2D1StrokeStyle>,
    ) {
        let s = self.dpi_scale();
        let sw = (1.25 * s).max(1.0);
        unsafe {
            // 顶部盖子横线与提手
            let lid_y = cy - 3.6 * s;
            rt.DrawLine(
                Vector2 {
                    X: cx - 4.8 * s,
                    Y: lid_y,
                },
                Vector2 {
                    X: cx + 4.8 * s,
                    Y: lid_y,
                },
                brush,
                sw,
                stroke,
            );
            let handle = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - 1.9 * s,
                    top: lid_y - 1.9 * s,
                    right: cx + 1.9 * s,
                    bottom: lid_y,
                },
                radiusX: 0.8 * s,
                radiusY: 0.8 * s,
            };
            rt.DrawRoundedRectangle(&handle, brush, sw, stroke);

            // 桶身
            let body = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - 3.6 * s,
                    top: lid_y,
                    right: cx + 3.6 * s,
                    bottom: cy + 5.2 * s,
                },
                radiusX: 1.4 * s,
                radiusY: 1.4 * s,
            };
            rt.DrawRoundedRectangle(&body, brush, sw, stroke);

            // 两条内部竖纹
            rt.DrawLine(
                Vector2 {
                    X: cx - 1.3 * s,
                    Y: lid_y + 2.3 * s,
                },
                Vector2 {
                    X: cx - 1.3 * s,
                    Y: cy + 3.1 * s,
                },
                brush,
                sw,
                stroke,
            );
            rt.DrawLine(
                Vector2 {
                    X: cx + 1.3 * s,
                    Y: lid_y + 2.3 * s,
                },
                Vector2 {
                    X: cx + 1.3 * s,
                    Y: cy + 3.1 * s,
                },
                brush,
                sw,
                stroke,
            );
        }
    }

    fn paint_to_dc(&mut self, target_dc: HDC) {
        self.clamp_scroll();
        let (cw, ch) = self.client_size();

        let need_realloc = match &self.back_buffer {
            Some(bb) => bb.width != cw || bb.height != ch,
            None => true,
        };
        if need_realloc {
            self.back_buffer = SidebarBackBuffer::new(cw, ch);
        }

        if let Some(mem_dc) = self.back_buffer.as_ref().map(|b| b.mem_dc)
            && let Some((dwrite, dc_rt)) = self.ensure_d2d()
        {
            let bind_rc = RECT {
                left: 0,
                top: 0,
                right: cw,
                bottom: ch,
            };
            if unsafe { dc_rt.BindDC(mem_dc, &bind_rc) }.is_ok() {
                let rt: ID2D1RenderTarget = dc_rt.cast().unwrap();
                if self.render_d2d(&dwrite, &rt, cw, ch).is_err() {
                    self.dc_rt = None;
                }
            }
            unsafe {
                let _ = BitBlt(target_dc, 0, 0, cw, ch, Some(mem_dc), 0, 0, SRCCOPY);
            }
        } else {
            let bg = self.sidebar_bg();
            unsafe {
                let br = CreateSolidBrush(bg.to_colorref());
                let full_rc = RECT {
                    left: 0,
                    top: 0,
                    right: cw,
                    bottom: ch,
                };
                FillRect(target_dc, &full_rc, br);
                let _ = DeleteObject(HGDIOBJ(br.0));
            }
        }
    }

    fn render_d2d(
        &self,
        dwrite: &IDWriteFactory,
        rt: &ID2D1RenderTarget,
        cw: i32,
        ch: i32,
    ) -> windows::core::Result<()> {
        let s = self.dpi_scale();
        let stroke = self.round_stroke.as_ref();
        let cw_f = cw as f32;
        let ch_f = ch as f32;
        let bg_color = self.sidebar_bg();
        let tab_h = self.scale(TAB_BAR_HEIGHT_DIP);
        let tab_h_f = tab_h as f32;
        let list_bottom = self.list_bottom_px(ch);
        let list_bottom_f = list_bottom as f32;

        unsafe {
            rt.BeginDraw();
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE);
            rt.Clear(Some(&bg_color.to_d2d(1.0)));

            let border_br =
                rt.CreateSolidColorBrush(&self.palette.toolbar_border.to_d2d(1.0), None)?;
            let text_br = rt.CreateSolidColorBrush(&self.palette.text.to_d2d(1.0), None)?;
            let heading_br =
                rt.CreateSolidColorBrush(&self.palette.heading_text.to_d2d(1.0), None)?;
            let muted_br = rt.CreateSolidColorBrush(&self.palette.muted_text.to_d2d(1.0), None)?;
            let accent_br = rt.CreateSolidColorBrush(&self.palette.link.to_d2d(1.0), None)?;
            let error_br = rt.CreateSolidColorBrush(&self.palette.error_text.to_d2d(1.0), None)?;

            // 1. 右侧 1px 细边框与顶部 Tab 分隔线
            rt.FillRectangle(
                &D2D_RECT_F {
                    left: cw_f - 1.0,
                    top: 0.0,
                    right: cw_f,
                    bottom: ch_f,
                },
                &border_br,
            );
            rt.FillRectangle(
                &D2D_RECT_F {
                    left: 0.0,
                    top: tab_h_f - 1.0,
                    right: cw_f - 1.0,
                    bottom: tab_h_f,
                },
                &border_br,
            );

            // 2. 顶部双 Tab 切换栏
            let fmt_tab_normal = Self::create_text_format(dwrite, 12.5 * s, false, true, false);
            let fmt_tab_bold = Self::create_text_format(dwrite, 12.5 * s, true, true, false);
            let half_w = ((cw - 1) / 2) as f32;
            let tabs = [
                (SidebarTab::Outline, "大纲目录", 0.0f32, half_w),
                (SidebarTab::History, "文件历史", half_w, cw_f - 1.0),
            ];
            for (t_kind, label, left, right) in tabs {
                let is_active = self.tab == t_kind;
                let is_hover = self.hover == HoverTarget::Tab(t_kind);
                let br = if is_active {
                    &heading_br
                } else if is_hover {
                    &text_br
                } else {
                    &muted_br
                };
                if let Some(fmt) = if is_active {
                    fmt_tab_bold.as_ref()
                } else {
                    fmt_tab_normal.as_ref()
                } {
                    Self::draw_text(
                        dwrite,
                        rt,
                        fmt,
                        label,
                        left,
                        0.0,
                        right - left,
                        tab_h_f - 2.0,
                        br,
                    );
                }
                if is_active {
                    let ind_w = 36.0 * s;
                    let ind_h = (2.0 * s).max(2.0);
                    let cx = (left + right) * 0.5;
                    let ind_rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: cx - ind_w * 0.5,
                            top: tab_h_f - ind_h - 1.0,
                            right: cx + ind_w * 0.5,
                            bottom: tab_h_f - 1.0,
                        },
                        radiusX: 1.0 * s,
                        radiusY: 1.0 * s,
                    };
                    rt.FillRoundedRectangle(&ind_rr, &accent_br);
                }
            }

            // 3. 精准裁剪滚动列表视口 [tab_h, list_bottom]
            let clip_rect = D2D_RECT_F {
                left: 0.0,
                top: tab_h_f,
                right: (cw_f - 1.0).max(1.0),
                bottom: list_bottom_f.max(tab_h_f),
            };
            rt.PushAxisAlignedClip(&clip_rect, D2D1_ANTIALIAS_MODE_ALIASED);

            let pad_x = self.scale(8);
            let pad_x_f = pad_x as f32;
            let top_start = tab_h + self.scale(6);
            let row_h = self.row_height_px();
            let hover_color = if self.palette.is_dark {
                bg_color.blend(RgbColor::new(255, 255, 255), 0.08)
            } else {
                bg_color.blend(RgbColor::new(0, 0, 0), 0.055)
            };
            let active_bg_color = bg_color.blend(
                self.palette.link,
                if self.palette.is_dark { 0.18 } else { 0.11 },
            );
            let hover_br = rt.CreateSolidColorBrush(&hover_color.to_d2d(1.0), None)?;
            let active_br = rt.CreateSolidColorBrush(&active_bg_color.to_d2d(1.0), None)?;

            if self.item_count() == 0 {
                let empty_msg = match self.tab {
                    SidebarTab::Outline => "暂无大纲标题",
                    SidebarTab::History => "近 7 天无打开记录",
                };
                if let Some(fmt_empty) =
                    Self::create_text_format(dwrite, 12.5 * s, false, true, false)
                {
                    Self::draw_text(
                        dwrite,
                        rt,
                        &fmt_empty,
                        empty_msg,
                        pad_x_f,
                        tab_h_f + 36.0 * s,
                        (cw_f - pad_x_f * 2.0).max(10.0),
                        40.0 * s,
                        &muted_br,
                    );
                }
            } else {
                let now_secs = current_epoch_secs();
                let radius = 6.0 * s;
                let fmt_row = Self::create_text_format(dwrite, 12.5 * s, false, false, true);
                let fmt_row_bold = Self::create_text_format(dwrite, 12.5 * s, true, false, true);
                let fmt_small = Self::create_text_format(dwrite, 11.0 * s, false, false, true);

                for idx in 0..self.item_count() {
                    let y0 = top_start + (idx as i32) * row_h - self.scroll_y_px;
                    let y1 = y0 + row_h;
                    if y1 <= tab_h || y0 >= list_bottom {
                        continue;
                    }
                    let y0_f = y0 as f32;
                    let y1_f = y1 as f32;

                    let is_delete_hov = self.hover == HoverTarget::HistoryDelete(idx);
                    let is_hovered = self.hover == HoverTarget::Row(idx) || is_delete_hov;
                    let is_active = match self.tab {
                        SidebarTab::Outline => {
                            self.active_block_index == Some(self.outline[idx].block_index)
                        }
                        SidebarTab::History => self
                            .current_file_path
                            .as_deref()
                            .is_some_and(|cur| cur.eq_ignore_ascii_case(&self.history[idx].path)),
                    };

                    if is_active || is_hovered {
                        let rr = D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: pad_x_f,
                                top: y0_f + 1.0,
                                right: cw_f - pad_x_f - 2.0,
                                bottom: y1_f - 1.0,
                            },
                            radiusX: radius,
                            radiusY: radius,
                        };
                        rt.FillRoundedRectangle(
                            &rr,
                            if is_active { &active_br } else { &hover_br },
                        );
                    }

                    if is_active {
                        let bar = D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: pad_x_f,
                                top: y0_f + 6.0 * s,
                                right: pad_x_f + (3.0 * s).max(2.0),
                                bottom: y1_f - 6.0 * s,
                            },
                            radiusX: 1.5 * s,
                            radiusY: 1.5 * s,
                        };
                        rt.FillRoundedRectangle(&bar, &accent_br);
                    }

                    match self.tab {
                        SidebarTab::Outline => {
                            let item = &self.outline[idx];
                            let indent =
                                (item.level.saturating_sub(1).min(5) as f32) * 11.0 * s + 16.0 * s;
                            let use_bold = item.level <= 2 || is_active;
                            let br = if is_active {
                                &accent_br
                            } else if item.level == 1 {
                                &heading_br
                            } else {
                                &text_br
                            };
                            if let Some(fmt) = if use_bold {
                                fmt_row_bold.as_ref()
                            } else {
                                fmt_row.as_ref()
                            } {
                                Self::draw_text(
                                    dwrite,
                                    rt,
                                    fmt,
                                    &item.title,
                                    indent,
                                    y0_f,
                                    (cw_f - pad_x_f - 6.0 * s - indent).max(16.0),
                                    y1_f - y0_f,
                                    br,
                                );
                            }
                        }
                        SidebarTab::History => {
                            let entry = &self.history[idx];
                            let left_x = pad_x_f + 10.0 * s;
                            let right_x = cw_f - pad_x_f - 6.0 * s;
                            let text_w = (right_x - left_x).max(16.0);

                            // 平时文件名与副标题始终占满整行宽度
                            if let Some(fmt) = if is_active {
                                fmt_row_bold.as_ref()
                            } else {
                                fmt_row.as_ref()
                            } {
                                Self::draw_text(
                                    dwrite,
                                    rt,
                                    fmt,
                                    entry.file_name(),
                                    left_x,
                                    y0_f + 4.0 * s,
                                    text_w,
                                    20.0 * s,
                                    if is_active { &accent_br } else { &text_br },
                                );
                            }
                            if let Some(fmt) = fmt_small.as_ref() {
                                let subtitle = format_history_subtitle(entry, now_secs);
                                Self::draw_text(
                                    dwrite,
                                    rt,
                                    fmt,
                                    &subtitle,
                                    left_x,
                                    y0_f + 24.0 * s,
                                    text_w,
                                    (y1_f - y0_f - 27.0 * s).max(12.0),
                                    &muted_br,
                                );
                            }

                            // 鼠标移入条目右侧小热区时，在文字正上方（Z 轴覆盖层）浮现带底色遮罩的删除按钮
                            if is_delete_hov {
                                let (_, btn_rc) = self.history_delete_rects(idx, cw);
                                let row_surface = if is_active {
                                    active_bg_color
                                } else {
                                    hover_color
                                };

                                // 1) 不透明底色遮罩垫片，干净覆盖按钮底下的尾部文字
                                let mask_br =
                                    rt.CreateSolidColorBrush(&row_surface.to_d2d(1.0), None)?;
                                let mask_rr = D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: (btn_rc.left as f32 - 7.0 * s).max(left_x),
                                        top: y0_f + 2.5,
                                        right: cw_f - pad_x_f - 3.0,
                                        bottom: y1_f - 2.5,
                                    },
                                    radiusX: radius,
                                    radiusY: radius,
                                };
                                rt.FillRoundedRectangle(&mask_rr, &mask_br);

                                // 2) 浮层暖红圆角删除按钮 + 抗锯齿 × 图标
                                let del_fill = row_surface.blend(
                                    self.palette.error_text,
                                    if self.palette.is_dark { 0.26 } else { 0.14 },
                                );
                                let del_bd = row_surface.blend(self.palette.error_text, 0.55);
                                let del_fill_br =
                                    rt.CreateSolidColorBrush(&del_fill.to_d2d(1.0), None)?;
                                let del_bd_br =
                                    rt.CreateSolidColorBrush(&del_bd.to_d2d(1.0), None)?;
                                let btn_rr = D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: btn_rc.left as f32 + 0.5,
                                        top: btn_rc.top as f32 + 0.5,
                                        right: btn_rc.right as f32 - 0.5,
                                        bottom: btn_rc.bottom as f32 - 0.5,
                                    },
                                    radiusX: 5.5 * s,
                                    radiusY: 5.5 * s,
                                };
                                rt.FillRoundedRectangle(&btn_rr, &del_fill_br);
                                rt.DrawRoundedRectangle(&btn_rr, &del_bd_br, 1.0, None);

                                let bx = (btn_rc.left + btn_rc.right) as f32 * 0.5;
                                let by = (btn_rc.top + btn_rc.bottom) as f32 * 0.5;
                                let xh = 3.8 * s;
                                let sw = (1.45 * s).max(1.2);
                                rt.DrawLine(
                                    Vector2 {
                                        X: bx - xh,
                                        Y: by - xh,
                                    },
                                    Vector2 {
                                        X: bx + xh,
                                        Y: by + xh,
                                    },
                                    &error_br,
                                    sw,
                                    stroke,
                                );
                                rt.DrawLine(
                                    Vector2 {
                                        X: bx + xh,
                                        Y: by - xh,
                                    },
                                    Vector2 {
                                        X: bx - xh,
                                        Y: by + xh,
                                    },
                                    &error_br,
                                    sw,
                                    stroke,
                                );
                            }
                        }
                    }
                }

                // 4. 极简细滚动条（严格限定在 [tab_h, list_bottom] 区间）
                let list_h = (list_bottom - tab_h).max(1);
                let total_h = self.content_height_px();
                if total_h > list_h {
                    let thumb_h = ((list_h as f32 / total_h as f32) * list_h as f32).max(24.0 * s);
                    let max_scroll = (total_h - list_h).max(1) as f32;
                    let thumb_y = tab_h_f
                        + (self.scroll_y_px as f32 / max_scroll)
                            * (list_h as f32 - thumb_h - 4.0).max(1.0)
                        + 2.0;
                    let sb_color = bg_color.blend(self.palette.muted_text, 0.35);
                    let sb_br = rt.CreateSolidColorBrush(&sb_color.to_d2d(1.0), None)?;
                    let sb_rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: cw_f - 5.0 * s,
                            top: thumb_y,
                            right: cw_f - 2.0,
                            bottom: thumb_y + thumb_h,
                        },
                        radiusX: 2.0 * s,
                        radiusY: 2.0 * s,
                    };
                    rt.FillRoundedRectangle(&sb_rr, &sb_br);
                }
            }

            rt.PopAxisAlignedClip();

            // 5. 「文件历史」最底部固定清空栏
            if self.tab == SidebarTab::History {
                rt.FillRectangle(
                    &D2D_RECT_F {
                        left: 0.0,
                        top: list_bottom_f,
                        right: cw_f - 1.0,
                        bottom: list_bottom_f + 1.0,
                    },
                    &border_br,
                );

                let btn_rc = self.clear_button_rect(cw, ch);
                let is_empty = self.history.is_empty();
                let is_hov = !is_empty && self.hover == HoverTarget::ClearHistoryBtn;

                let (fill_c, bd_c, fg_c, fg_alpha) = if is_empty {
                    (
                        bg_color,
                        self.palette.toolbar_border.blend(bg_color, 0.45),
                        self.palette.muted_text,
                        0.48f32,
                    )
                } else if is_hov {
                    (
                        bg_color.blend(
                            self.palette.error_text,
                            if self.palette.is_dark { 0.22 } else { 0.11 },
                        ),
                        self.palette
                            .toolbar_border
                            .blend(self.palette.error_text, 0.55),
                        self.palette.error_text,
                        1.0,
                    )
                } else {
                    let rest_bg = if self.palette.is_dark {
                        bg_color.blend(RgbColor::new(255, 255, 255), 0.045)
                    } else {
                        bg_color.blend(RgbColor::new(255, 255, 255), 0.58)
                    };
                    (
                        rest_bg,
                        self.palette.toolbar_border,
                        self.palette.muted_text,
                        1.0,
                    )
                };

                let fill_br = rt.CreateSolidColorBrush(&fill_c.to_d2d(1.0), None)?;
                let bd_br = rt.CreateSolidColorBrush(&bd_c.to_d2d(1.0), None)?;
                let fg_br = rt.CreateSolidColorBrush(&fg_c.to_d2d(fg_alpha), None)?;
                let btn_rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: btn_rc.left as f32 + 0.5,
                        top: btn_rc.top as f32 + 0.5,
                        right: btn_rc.right as f32 - 0.5,
                        bottom: btn_rc.bottom as f32 - 0.5,
                    },
                    radiusX: 6.5 * s,
                    radiusY: 6.5 * s,
                };
                rt.FillRoundedRectangle(&btn_rr, &fill_br);
                rt.DrawRoundedRectangle(&btn_rr, &bd_br, 1.0, None);

                let btn_cx = (btn_rc.left + btn_rc.right) as f32 * 0.5;
                let btn_cy = (btn_rc.top + btn_rc.bottom) as f32 * 0.5;
                let icon_cx = btn_cx - 42.0 * s;
                self.draw_trash_icon(rt, icon_cx, btn_cy, &fg_br, stroke);

                if let Some(fmt_clear) =
                    Self::create_text_format(dwrite, 12.0 * s, false, false, false)
                {
                    Self::draw_text(
                        dwrite,
                        rt,
                        &fmt_clear,
                        "清空历史记录",
                        icon_cx + 9.0 * s,
                        btn_rc.top as f32 - 0.5 * s,
                        (btn_rc.right as f32 - (icon_cx + 9.0 * s)).max(20.0),
                        (btn_rc.bottom - btn_rc.top) as f32,
                        &fg_br,
                    );
                }
            }

            rt.EndDraw(None, None)
        }
    }
}

fn format_history_subtitle(entry: &HistoryEntry, now_secs: u64) -> String {
    let diff = now_secs.saturating_sub(entry.last_opened_secs);
    let rel = if diff < 60 {
        "刚刚".to_string()
    } else if diff < 3600 {
        format!("{} 分钟前", diff / 60)
    } else if diff < 86400 {
        format!("{} 小时前", diff / 3600)
    } else {
        format!("{} 天前", diff / 86400)
    };

    let parent_name = Path::new(&entry.path)
        .parent()
        .and_then(|p| {
            p.file_name()
                .or_else(|| p.as_os_str().is_empty().then_some(p.as_os_str()))
        })
        .and_then(|s| s.to_str())
        .unwrap_or("");

    if parent_name.is_empty() {
        rel
    } else {
        format!("{rel} · {parent_name}")
    }
}

fn lparam_coords(lparam: LPARAM) -> (i32, i32) {
    let x = (lparam.0 & 0xFFFF) as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    (x, y)
}

unsafe extern "system" fn sidebar_wnd_proc(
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

    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut SidebarState;
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }

    if msg == WM_NCDESTROY {
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
        }
        return LRESULT(0);
    }

    let state = unsafe { &mut *ptr };

    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_SIZE => {
            state.clamp_scroll();
            state.invalidate();
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            state.paint_to_dc(hdc);
            let _ = unsafe { EndPaint(hwnd, &ps) };
            LRESULT(0)
        }
        WM_PRINTCLIENT => {
            state.paint_to_dc(HDC(wparam.0 as *mut c_void));
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let cursor_id = if state.hover != HoverTarget::None {
                IDC_HAND
            } else {
                IDC_ARROW
            };
            if let Ok(cur) = unsafe { LoadCursorW(None, cursor_id) } {
                unsafe {
                    SetCursor(Some(cur));
                }
            }
            LRESULT(1)
        }
        WM_MOUSEMOVE => {
            if !state.tracking_leave {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                if unsafe { TrackMouseEvent(&mut tme) }.is_ok() {
                    state.tracking_leave = true;
                }
            }
            let (x, y) = lparam_coords(lparam);
            let next = state.hit_test(x, y);
            if next != state.hover {
                state.hover = next;
                state.invalidate();
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            state.tracking_leave = false;
            if state.hover != HoverTarget::None {
                state.hover = HoverTarget::None;
                state.invalidate();
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let step = state.scale(36);
            let old = state.scroll_y_px;
            state.scroll_y_px -= (delta as i32 * step) / 120;
            state.clamp_scroll();
            if state.scroll_y_px != old {
                state.refresh_hover_from_cursor();
                state.invalidate();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = lparam_coords(lparam);
            match state.hit_test(x, y) {
                HoverTarget::Tab(tab) => {
                    if state.tab != tab {
                        state.tab = tab;
                        state.scroll_y_px = 0;
                        state.hover = state.hit_test(x, y);
                        state.invalidate();
                    }
                }
                HoverTarget::HistoryDelete(idx) => {
                    if idx < state.history.len()
                        && let Ok(parent) = unsafe { GetParent(hwnd) }
                        && !parent.is_invalid()
                        && !parent.0.is_null()
                    {
                        let _ = unsafe {
                            PostMessageW(
                                Some(parent),
                                WM_APP_SIDEBAR_HISTORY_DELETE,
                                WPARAM(idx),
                                LPARAM(0),
                            )
                        };
                    }
                }
                HoverTarget::ClearHistoryBtn => {
                    if !state.history.is_empty()
                        && let Ok(parent) = unsafe { GetParent(hwnd) }
                        && !parent.is_invalid()
                        && !parent.0.is_null()
                    {
                        let _ = unsafe {
                            PostMessageW(
                                Some(parent),
                                WM_APP_SIDEBAR_HISTORY_CLEAR,
                                WPARAM(0),
                                LPARAM(0),
                            )
                        };
                    }
                }
                HoverTarget::Row(idx) => {
                    if let Ok(parent) = unsafe { GetParent(hwnd) }
                        && !parent.is_invalid()
                        && !parent.0.is_null()
                    {
                        match state.tab {
                            SidebarTab::Outline => {
                                if let Some(item) = state.outline.get(idx) {
                                    state.active_block_index = Some(item.block_index);
                                    state.invalidate();
                                    let _ = unsafe {
                                        PostMessageW(
                                            Some(parent),
                                            WM_APP_SIDEBAR_OUTLINE_JUMP,
                                            WPARAM(item.block_index),
                                            LPARAM(item.start_line as isize),
                                        )
                                    };
                                }
                            }
                            SidebarTab::History => {
                                if idx < state.history.len() {
                                    let _ = unsafe {
                                        PostMessageW(
                                            Some(parent),
                                            WM_APP_SIDEBAR_HISTORY_OPEN,
                                            WPARAM(idx),
                                            LPARAM(0),
                                        )
                                    };
                                }
                            }
                        }
                    }
                }
                HoverTarget::None => {}
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
