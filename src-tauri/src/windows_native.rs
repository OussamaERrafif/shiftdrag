mod drop_target;
mod file_drop;

use crate::{
    catalog::Mode,
    wheel::{self, ShortcutGate},
};
use anyhow::{anyhow, bail, Result};
pub(super) use drop_target::{hide_wheel_surface, register_targets, revoke_targets};
use file_drop::data_object;
use std::{
    cell::RefCell,
    ffi::OsStr,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread::{self, JoinHandle},
    time::Duration,
};
use tauri::{AppHandle, Manager, PhysicalPosition, WebviewWindow};
use windows::{
    core::PCWSTR,
    Win32::{
        Foundation::{
            GlobalFree, GENERIC_READ, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
        },
        Graphics::{
            Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST},
            Imaging::{
                CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICImagingFactory,
                IWICPalette, WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom,
                WICDecodeMetadataCacheOnLoad,
            },
        },
        System::{
            Com::{
                CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IBindCtx,
                CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
            },
            DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
            Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE},
            Ole::{
                OleFlushClipboard, OleInitialize, OleSetClipboard, OleUninitialize, CF_UNICODETEXT,
            },
        },
        UI::{
            Input::KeyboardAndMouse::GetAsyncKeyState,
            Shell::{
                Common::ITEMIDLIST, DefSubclassProc, RemoveWindowSubclass,
                SHOpenFolderAndSelectItems, SHParseDisplayName, SetWindowSubclass,
            },
            WindowsAndMessaging::{
                GetCursorPos, GetSystemMetrics, PostMessageW, SendNotifyMessageW, SM_CXDRAG,
                SM_CYDRAG, WM_APP,
            },
        },
    },
};

#[derive(Clone, Copy)]
pub enum Gesture {
    Mode { mode: Mode, dragged: bool },
    Page(i32),
    Escape,
    Released,
}

const DISPATCH_ID: usize = 0x5344;
const INPUT_MESSAGE: u32 = WM_APP + 43;
const DRAG_MESSAGE: u32 = WM_APP + 44;

struct Dispatch {
    app: AppHandle,
    hwnd: HWND,
    monitor: InputMonitor,
    drag: Option<Vec<PathBuf>>,
}

thread_local! {
    static DISPATCH: RefCell<Option<Dispatch>> = const { RefCell::new(None) };
}

pub fn install_dispatch(app: &AppHandle) -> Result<()> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| anyhow!("The ShiftDrag workspace is unavailable."))?;
    let hwnd = hwnd(&window)?;
    let monitor = InputMonitor::start(hwnd)?;
    if !unsafe { SetWindowSubclass(hwnd, Some(dispatch), DISPATCH_ID, 0).as_bool() } {
        bail!("Could not create the Windows drag dispatcher.");
    }
    DISPATCH.with_borrow_mut(|slot| {
        *slot = Some(Dispatch {
            app: app.clone(),
            hwnd,
            monitor,
            drag: None,
        })
    });
    Ok(())
}

pub fn uninstall_dispatch() {
    DISPATCH.with_borrow_mut(|slot| {
        if let Some(state) = slot.take() {
            drop(state.monitor);
            unsafe {
                let _ = RemoveWindowSubclass(state.hwnd, Some(dispatch), DISPATCH_ID);
            }
        }
    });
}

unsafe extern "system" fn dispatch(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    match msg {
        INPUT_MESSAGE => {
            if !matches!(w.0, LEFT_RELEASE | ESCAPE) && !left_down() {
                return LRESULT(0);
            }
            let app = DISPATCH.with_borrow(|slot| slot.as_ref().map(|state| state.app.clone()));
            if let (Some(app), Some(event)) = (app, gesture_for_key(w.0, l.0 != 0)) {
                crate::desktop::gesture(&app, event);
            }
            LRESULT(0)
        }
        DRAG_MESSAGE => {
            let request = DISPATCH.with_borrow_mut(|slot| {
                let state = slot.as_mut()?;
                Some((state.app.clone(), state.drag.take()?))
            });
            if let Some((app, paths)) = request.filter(|_| left_down()) {
                if let Err(error) = drag_files(&paths) {
                    crate::desktop::report(&app, format!("{error:#}"));
                }
            }
            LRESULT(0)
        }
        _ => unsafe { DefSubclassProc(hwnd, msg, w, l) },
    }
}

pub fn queue_drag(paths: Vec<PathBuf>) -> Result<()> {
    DISPATCH.with_borrow_mut(|slot| {
        let state = slot
            .as_mut()
            .ok_or_else(|| anyhow!("The Windows drag dispatcher is unavailable."))?;
        if state.drag.is_some() {
            bail!("A file drag is already waiting to start.");
        }
        state.drag = Some(paths);
        if let Err(error) =
            unsafe { PostMessageW(Some(state.hwnd), DRAG_MESSAGE, WPARAM(0), LPARAM(0)) }
        {
            state.drag = None;
            return Err(error.into());
        }
        Ok(())
    })
}

const LEFT_RELEASE: usize = 0;
const SHIFT: usize = 16;
const CONTROL: usize = 17;
const ALT: usize = 18;
const ESCAPE: usize = 27;
const PAGE_UP: usize = 33;
const PAGE_DOWN: usize = 34;
const SHORTCUTS: [usize; 6] = [SHIFT, ALT, CONTROL, PAGE_UP, PAGE_DOWN, ESCAPE];

fn gesture_for_key(key: usize, dragged: bool) -> Option<Gesture> {
    Some(match key {
        LEFT_RELEASE => Gesture::Released,
        SHIFT => Gesture::Mode {
            mode: Mode::Convert,
            dragged,
        },
        ALT => Gesture::Mode {
            mode: Mode::Tools,
            dragged,
        },
        CONTROL => Gesture::Mode {
            mode: Mode::Actions,
            dragged,
        },
        ESCAPE => Gesture::Escape,
        PAGE_UP => Gesture::Page(-1),
        PAGE_DOWN => Gesture::Page(1),
        _ => return None,
    })
}

struct InputMonitor(Arc<AtomicBool>, Option<JoinHandle<()>>);

impl InputMonitor {
    fn start(hwnd: HWND) -> Result<Self> {
        let running = Arc::new(AtomicBool::new(true));
        let state = running.clone();
        let handle = hwnd.0 as usize;
        let thread = thread::Builder::new()
            .name("ShiftDrag input".into())
            .spawn(move || {
                let hwnd = HWND(handle as *mut _);
                // OLE's nested message loop processes sent messages while a
                // file is held. Ordinary posted messages wait until release.
                let notify = |key: usize, dragged: bool| unsafe {
                    SendNotifyMessageW(hwnd, INPUT_MESSAGE, WPARAM(key), LPARAM(dragged as isize))
                        .is_ok()
                };
                let mut gate = ShortcutGate::default();
                let mut origin = None;
                while state.load(Ordering::Acquire) {
                    let held = left_down();
                    let dragged = if held {
                        let point = cursor();
                        let start = origin.get_or_insert(point);
                        unsafe {
                            (point.x - start.x).abs() >= GetSystemMetrics(SM_CXDRAG).max(4)
                                || (point.y - start.y).abs() >= GetSystemMetrics(SM_CYDRAG).max(4)
                        }
                    } else {
                        if origin.take().is_some() && !notify(LEFT_RELEASE, false) {
                            break;
                        }
                        false
                    };
                    for key in SHORTCUTS {
                        let pressed = key_pressed(key);
                        if gate.accept(key as u32, pressed) && (held || key == ESCAPE) {
                            let _ = notify(key, dragged);
                        }
                    }
                    thread::park_timeout(Duration::from_millis(if held { 8 } else { 20 }));
                }
            })?;
        Ok(Self(running, Some(thread)))
    }
}

impl Drop for InputMonitor {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
        if let Some(thread) = self.1.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

fn key_pressed(key: usize) -> bool {
    let pressed = |key| unsafe { GetAsyncKeyState(key) < 0 };
    pressed(key as i32)
        || match key {
            SHIFT => pressed(160) || pressed(161),
            CONTROL => pressed(162) || pressed(163),
            ALT => pressed(164) || pressed(165),
            _ => false,
        }
}

pub fn left_down() -> bool {
    unsafe { GetAsyncKeyState(1) < 0 }
}

pub fn cursor() -> POINT {
    let mut pos = POINT::default();
    let _ = unsafe { GetCursorPos(&mut pos) };
    pos
}

pub fn place_wheel(window: &WebviewWindow, pos: POINT, external: bool) -> Result<()> {
    let scale = window
        .monitor_from_point(pos.x as f64, pos.y as f64)?
        .map_or(1.0, |monitor| monitor.scale_factor());
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let area = unsafe {
        if GetMonitorInfoW(MonitorFromPoint(pos, MONITOR_DEFAULTTONEAREST), &mut info).as_bool() {
            info.rcWork
        } else {
            RECT {
                left: pos.x - 400,
                top: pos.y - 480,
                right: pos.x + 400,
                bottom: pos.y + 480,
            }
        }
    };
    let anchor = (wheel::CENTER * scale).round() as i32;
    let width = (wheel::WIDTH * scale).round() as i32;
    let height = (wheel::HEIGHT * scale).round() as i32;
    let x = (pos.x - anchor).clamp(area.left, (area.right - width).max(area.left));
    let y = (pos.y - anchor).clamp(area.top, (area.bottom - height).max(area.top));
    window.set_position(PhysicalPosition::new(x, y))?;
    window.set_focusable(!external)?;
    window.show()?;
    if external {
        drop_target::show_wheel_surface(hwnd(window)?)?;
    } else {
        window.set_focus()?;
    }
    Ok(())
}

fn hwnd(window: &WebviewWindow) -> Result<HWND> {
    Ok(HWND(window.hwnd()?.0))
}

pub(super) struct Ole;
impl Ole {
    pub(super) fn enter() -> Result<Self> {
        unsafe {
            OleInitialize(None)?;
        }
        Ok(Self)
    }
}
impl Drop for Ole {
    fn drop(&mut self) {
        unsafe {
            OleUninitialize();
        }
    }
}

struct ItemId(*mut ITEMIDLIST);
impl ItemId {
    fn parse(path: &Path) -> Result<Self> {
        let path = wide(path.as_os_str())?;
        let mut id = ptr::null_mut();
        unsafe {
            SHParseDisplayName(PCWSTR(path.as_ptr()), None::<&IBindCtx>, &mut id, 0, None)?;
        }
        if id.is_null() {
            bail!("Explorer could not resolve the path.");
        }
        Ok(Self(id))
    }
}
impl Drop for ItemId {
    fn drop(&mut self) {
        unsafe {
            CoTaskMemFree(Some(self.0.cast()));
        }
    }
}

pub fn copy_files(paths: &[PathBuf]) -> Result<()> {
    let _ole = Ole::enter()?;
    unsafe {
        OleSetClipboard(&data_object(paths)?)?;
        OleFlushClipboard()?;
    }
    Ok(())
}

fn drag_files(paths: &[PathBuf]) -> Result<()> {
    let _ole = Ole::enter()?;
    file_drop::drag(paths)
}

pub fn reveal(path: &Path) -> Result<()> {
    let _ole = Ole::enter()?;
    let id = ItemId::parse(path)?;
    unsafe {
        SHOpenFolderAndSelectItems(id.0, None, 0)?;
    }
    Ok(())
}

pub fn copy_paths(window: &WebviewWindow, paths: &[PathBuf]) -> Result<()> {
    let mut text = Vec::new();
    for (index, path) in paths.iter().enumerate() {
        if index != 0 {
            text.extend([13, 10]);
        }
        text.extend(path.as_os_str().encode_wide());
    }
    text.push(0);
    unsafe {
        OpenClipboard(Some(hwnd(window)?))?;
        let result = set_text(&text);
        let _ = CloseClipboard();
        result
    }
}

unsafe fn set_text(text: &[u16]) -> Result<()> {
    let handle = GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of_val(text))?;
    let pointer = GlobalLock(handle).cast::<u16>();
    if pointer.is_null() {
        let e = windows::core::Error::from_thread();
        let _ = GlobalFree(Some(handle));
        return Err(e.into());
    }
    pointer.copy_from_nonoverlapping(text.as_ptr(), text.len());
    let _ = GlobalUnlock(handle);
    let result = EmptyClipboard()
        .and_then(|()| SetClipboardData(CF_UNICODETEXT.0.into(), Some(HANDLE(handle.0))));
    if result.is_err() {
        let _ = GlobalFree(Some(handle));
    }
    result?;
    Ok(())
}

fn wide(text: &OsStr) -> Result<Vec<u16>> {
    let mut result = text.encode_wide().collect::<Vec<_>>();
    if result.contains(&0) {
        bail!("The path contains a null character.");
    }
    result.push(0);
    Ok(result)
}

pub fn decode_image(path: &Path) -> Result<image::DynamicImage> {
    struct Com;
    impl Drop for Com {
        fn drop(&mut self) {
            unsafe {
                CoUninitialize();
            }
        }
    }
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let _com = Com;
        let path = wide(path.as_os_str())?;
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let source = factory.CreateDecoderFromFilename(
            PCWSTR(path.as_ptr()),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnLoad,
        )?;
        let frame = source.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        let length = u64::from(w) * u64::from(h);
        if length == 0 || length > 100_000_000 {
            bail!("Image has invalid dimensions or exceeds 100 megapixels.");
        }
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &frame,
            &GUID_WICPixelFormat32bppRGBA,
            WICBitmapDitherTypeNone,
            None::<&IWICPalette>,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let mut pixels = vec![0u8; length as usize * 4];
        converter.CopyPixels(ptr::null(), w * 4, &mut pixels)?;
        image::RgbaImage::from_raw(w, h, pixels)
            .map(image::DynamicImage::ImageRgba8)
            .ok_or_else(|| anyhow!("Windows could not decode this image."))
    }
}

pub struct ProcessJob(windows::Win32::Foundation::HANDLE);

impl ProcessJob {
    pub fn attach(child: &std::process::Child) -> Result<Self> {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
            SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        };
        unsafe {
            let job = Self(CreateJobObjectW(None, PCWSTR::null())?);
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&limits).cast(),
                std::mem::size_of_val(&limits) as u32,
            )?;
            AssignProcessToJobObject(job.0, HANDLE(child.as_raw_handle()))?;
            Ok(job)
        }
    }

    pub fn stop(&self) -> bool {
        unsafe { windows::Win32::System::JobObjects::TerminateJobObject(self.0, 1).is_ok() }
    }
}

impl Drop for ProcessJob {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::{
        System::{
            Com::{DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL},
            Ole::{ReleaseStgMedium, CF_HDROP},
        },
        UI::Shell::{DragQueryFileW, HDROP},
    };

    #[test]
    fn native_shell_data_object_contains_files_from_distinct_parents() -> Result<()> {
        let _ole = Ole::enter()?;
        let temp = tempfile::tempdir()?;
        let nested = temp.path().join("another folder");
        std::fs::create_dir(&nested)?;
        let files = vec![temp.path().join("café.txt"), nested.join("second.txt")];
        for file in &files {
            std::fs::write(file, "sample")?;
        }
        let object = data_object(&files)?;
        let format = FORMATETC {
            cfFormat: CF_HDROP.0,
            ptd: ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        let mut medium = unsafe { object.GetData(&format)? };
        let actual = unsafe {
            let drop = HDROP(medium.u.hGlobal.0);
            let count = DragQueryFileW(drop, u32::MAX, None);
            let files = (0..count)
                .map(|index| {
                    let size = DragQueryFileW(drop, index, None);
                    let mut buffer = vec![0u16; size as usize + 1];
                    let length = DragQueryFileW(drop, index, Some(&mut buffer));
                    PathBuf::from(std::ffi::OsString::from_wide(&buffer[..length as usize]))
                })
                .collect::<Vec<_>>();
            ReleaseStgMedium(&mut medium);
            files
        };
        assert_eq!(actual, files);
        Ok(())
    }
}
