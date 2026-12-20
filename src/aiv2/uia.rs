//! UI Automation / Win32 メッセージによるバックグラウンド操作
//!
//! A.I.VOICE2 Editor は Flutter 製のため、ネイティブ UIA (IUIAutomation) でのみ UI が見える。
//! Flutter のボタンは LegacyIAccessible の DoDefaultAction で押せ、
//! テキスト欄はフォーカス後に WM_KEYDOWN / WM_CHAR を FLUTTERVIEW へ PostMessage すると入力できる。
//! 標準のファイルダイアログ(#32770)は Value / Invoke パターンで操作する。

use anyhow::{anyhow, Context, Result};
use windows::core::{w, BSTR, PCWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT, TRUE, WPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn init_com() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

#[derive(Clone)]
pub struct Elem {
    pub el: IUIAutomationElement,
    pub name: String,
    pub ct: i32,
    pub rect: RECT,
    pub value: String,
    pub aid: String,
    pub class: String,
}

impl std::fmt::Debug for Elem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "ct={} name={:?} aid={:?} cls={:?} val={:?} rect=({},{},{},{})",
            self.ct, self.name, self.aid, self.class, self.value, self.rect.left, self.rect.top, self.rect.right, self.rect.bottom
        )
    }
}

pub const CT_BUTTON: i32 = 50000;
pub const CT_EDIT: i32 = 50004;
pub const CT_TEXT: i32 = 50020;

impl Elem {
    pub fn do_default_action(&self) -> Result<()> {
        unsafe {
            let p: IUIAutomationLegacyIAccessiblePattern = self.el.GetCurrentPatternAs(UIA_LegacyIAccessiblePatternId)?;
            p.DoDefaultAction()?;
        }
        Ok(())
    }
    pub fn invoke(&self) -> Result<()> {
        unsafe {
            let p: IUIAutomationInvokePattern = self.el.GetCurrentPatternAs(UIA_InvokePatternId)?;
            p.Invoke()?;
        }
        Ok(())
    }
    pub fn set_value(&self, text: &str) -> Result<()> {
        unsafe {
            let p: IUIAutomationValuePattern = self.el.GetCurrentPatternAs(UIA_ValuePatternId)?;
            p.SetValue(&BSTR::from(text))?;
        }
        Ok(())
    }
    pub fn center(&self) -> (i32, i32) {
        ((self.rect.left + self.rect.right) / 2, (self.rect.top + self.rect.bottom) / 2)
    }
}

pub struct Uia {
    pub auto: IUIAutomation,
    cache: IUIAutomationCacheRequest,
}

impl Uia {
    pub fn new() -> Result<Self> {
        init_com();
        unsafe {
            let auto: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)
                .or_else(|_| CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER))
                .context("UI Automation を初期化できません")?;
            let cache = auto.CreateCacheRequest()?;
            for pid in [
                UIA_NamePropertyId,
                UIA_ControlTypePropertyId,
                UIA_BoundingRectanglePropertyId,
                UIA_ValueValuePropertyId,
                UIA_AutomationIdPropertyId,
                UIA_ClassNamePropertyId,
            ] {
                cache.AddProperty(pid)?;
            }
            cache.SetTreeFilter(&auto.RawViewCondition()?)?;
            cache.SetTreeScope(TreeScope_Element)?;
            Ok(Self { auto, cache })
        }
    }

    /// ウィンドウ配下の全要素（自身を含む）
    pub fn snapshot(&self, hwnd: HWND) -> Result<Vec<Elem>> {
        unsafe {
            let root = self.auto.ElementFromHandle(hwnd).map_err(|e| anyhow!("ElementFromHandle: {e}"))?;
            let cond = self.auto.RawViewCondition()?;
            let mut out = vec![self.to_elem_current(&root)];
            let arr = root.FindAllBuildCache(TreeScope_Descendants, &cond, &self.cache)?;
            let n = arr.Length()?;
            for i in 0..n {
                let e = arr.GetElement(i)?;
                out.push(self.to_elem_cached(&e));
            }
            Ok(out)
        }
    }

    fn to_elem_cached(&self, e: &IUIAutomationElement) -> Elem {
        unsafe {
            let value = e
                .GetCachedPropertyValue(UIA_ValueValuePropertyId)
                .ok()
                .and_then(|v| BSTR::try_from(&v).ok())
                .map(|b| b.to_string())
                .unwrap_or_default();
            Elem {
                el: e.clone(),
                name: e.CachedName().map(|b| b.to_string()).unwrap_or_default(),
                ct: e.CachedControlType().map(|c| c.0).unwrap_or(0),
                rect: e.CachedBoundingRectangle().unwrap_or_default(),
                value,
                aid: e.CachedAutomationId().map(|b| b.to_string()).unwrap_or_default(),
                class: e.CachedClassName().map(|b| b.to_string()).unwrap_or_default(),
            }
        }
    }

    fn to_elem_current(&self, e: &IUIAutomationElement) -> Elem {
        unsafe {
            Elem {
                el: e.clone(),
                name: e.CurrentName().map(|b| b.to_string()).unwrap_or_default(),
                ct: e.CurrentControlType().map(|c| c.0).unwrap_or(0),
                rect: e.CurrentBoundingRectangle().unwrap_or_default(),
                value: String::new(),
                aid: e.CurrentAutomationId().map(|b| b.to_string()).unwrap_or_default(),
                class: e.CurrentClassName().map(|b| b.to_string()).unwrap_or_default(),
            }
        }
    }
}

pub fn window_text(h: HWND) -> String {
    let mut buf = [0u16; 1024];
    let n = unsafe { GetWindowTextW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub fn class_name(h: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub fn window_pid(h: HWND) -> u32 {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid));
    }
    pid
}

/// 表示中のトップレベルウィンドウ一覧
pub fn top_windows() -> Vec<HWND> {
    unsafe extern "system" fn cb(h: HWND, lp: LPARAM) -> BOOL {
        let v = &mut *(lp.0 as *mut Vec<HWND>);
        if IsWindowVisible(h).as_bool() {
            v.push(h);
        }
        TRUE
    }
    let mut v: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

pub fn flutter_view(main: HWND) -> Option<HWND> {
    unsafe { FindWindowExW(main, None, w!("FLUTTERVIEW"), PCWSTR::null()).ok() }
}

pub fn post_key(h: HWND, vk: u16) {
    unsafe {
        let _ = PostMessageW(h, WM_KEYDOWN, WPARAM(vk as usize), LPARAM(1));
        let _ = PostMessageW(h, WM_KEYUP, WPARAM(vk as usize), LPARAM(0xC000_0001u32 as i32 as isize));
    }
}

pub fn post_chars(h: HWND, text: &str) {
    for u in text.encode_utf16() {
        unsafe {
            let _ = PostMessageW(h, WM_CHAR, WPARAM(u as usize), LPARAM(1));
        }
        std::thread::sleep(std::time::Duration::from_millis(8));
    }
}

/// マウスホイール（スクリーン座標）
pub fn post_wheel(h: HWND, x: i32, y: i32, delta: i16) {
    let wp = ((delta as u16 as usize) << 16) as usize;
    let lp = (((y as u16 as u32) << 16) | (x as u16 as u32)) as isize;
    unsafe {
        let _ = PostMessageW(h, WM_MOUSEWHEEL, WPARAM(wp), LPARAM(lp));
    }
}

pub fn post_close(h: HWND) {
    unsafe {
        let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

pub fn is_window(h: HWND) -> bool {
    unsafe { IsWindow(h).as_bool() }
}

/// ウィンドウを前面に出す（Flutter のテキスト欄に入力するにはフォーカスが必要）
pub fn bring_to_front(h: HWND) -> bool {
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_MENU, KEYBD_EVENT_FLAGS};
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let fg = GetForegroundWindow();
        if fg == h {
            return true;
        }
        let fg_thread = GetWindowThreadProcessId(fg, None);
        let cur = GetCurrentThreadId();
        let attached = fg_thread != 0 && fg_thread != cur && AttachThreadInput(cur, fg_thread, true).as_bool();
        // Alt キーを送るとフォアグラウンドの制限が解除される
        let mk = |flags: KEYBD_EVENT_FLAGS| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_MENU, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
        };
        SendInput(&[mk(KEYBD_EVENT_FLAGS(0)), mk(KEYEVENTF_KEYUP)], std::mem::size_of::<INPUT>() as i32);
        let _ = BringWindowToTop(h);
        let ok = SetForegroundWindow(h).as_bool();
        if attached {
            let _ = AttachThreadInput(cur, fg_thread, false);
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
        ok || GetForegroundWindow() == h
    }
}

pub fn foreground_window() -> HWND {
    unsafe { GetForegroundWindow() }
}

pub fn set_dpi_aware() {
    unsafe {
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
            windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        );
    }
}
