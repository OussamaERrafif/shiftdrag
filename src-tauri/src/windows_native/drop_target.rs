use anyhow::Result;
use std::{
    cell::{Cell, RefCell},
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
};
use tauri::{AppHandle, DragDropEvent, Manager, PhysicalPosition};
use windows::{
    core::{implement, w, Error, Ref, PCWSTR},
    Win32::{
        Foundation::{
            COLORREF, DRAGDROP_E_ALREADYREGISTERED, E_POINTER, HINSTANCE, HWND, POINT, POINTL, RECT,
        },
        Graphics::Gdi::{GetStockObject, ScreenToClient, BLACK_BRUSH, HBRUSH},
        System::{
            Com::{CoTaskMemFree, IDataObject},
            LibraryLoader::GetModuleHandleW,
            Ole::{
                IDropTarget, IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
                DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE,
            },
            SystemServices::MODIFIERKEYS_FLAGS,
        },
        UI::{
            Shell::{
                DragQueryFileW, IShellItemArray, SHCreateShellItemArrayFromDataObject, HDROP,
                SIGDN_FILESYSPATH,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowRect, RegisterClassW,
                SetLayeredWindowAttributes, SetWindowPos, ShowWindow, HWND_TOPMOST, LWA_ALPHA,
                SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WNDCLASSW, WS_EX_LAYERED,
                WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
            },
        },
    },
};

thread_local! {
    static DROP_WINDOWS: RefCell<Vec<HWND>> = const { RefCell::new(Vec::new()) };
    static WHEEL_SURFACE: Cell<Option<HWND>> = const { Cell::new(None) };
}

pub(crate) fn register_targets(app: &AppHandle) -> Result<()> {
    // WebView2 handles drops on its registered child windows. The top-level
    // targets cover a window whose browser surface is still being shown.
    for label in ["main", "shelf"] {
        let Some(window) = app.get_webview_window(label) else {
            continue;
        };
        let hwnd = super::hwnd(&window)?;
        register(app, hwnd, label)?;
    }
    let surface = new_wheel_surface()?;
    if let Err(error) = register(app, surface, "wheel") {
        unsafe {
            let _ = DestroyWindow(surface);
        }
        return Err(error);
    }
    WHEEL_SURFACE.set(Some(surface));
    Ok(())
}

fn register(app: &AppHandle, hwnd: HWND, label: &'static str) -> Result<()> {
    let target: IDropTarget = FileTarget {
        app: app.clone(),
        hwnd,
        label,
        active: Cell::new(false),
    }
    .into();
    match unsafe { RegisterDragDrop(hwnd, &target) } {
        Ok(()) => DROP_WINDOWS.with_borrow_mut(|windows| windows.push(hwnd)),
        Err(error) if error.code() == DRAGDROP_E_ALREADYREGISTERED => {}
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

fn new_wheel_surface() -> Result<HWND> {
    // Keep the drop target separate from WebView2's child HWND while the wheel
    // is visible over an external drag. One alpha step leaves the wheel visible.
    unsafe {
        let instance = HINSTANCE(GetModuleHandleW(PCWSTR::null())?.0);
        let class = WNDCLASSW {
            hInstance: instance,
            lpszClassName: w!("ShiftDragDropSurface"),
            lpfnWndProc: Some(surface_message),
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(Error::from_thread().into());
        }
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.lpszClassName,
            w!("ShiftDrag drop surface"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(instance),
            None,
        )?;
        if let Err(error) = SetLayeredWindowAttributes(hwnd, COLORREF(0), 1, LWA_ALPHA) {
            let _ = DestroyWindow(hwnd);
            return Err(error.into());
        }
        Ok(hwnd)
    }
}

unsafe extern "system" fn surface_message(
    hwnd: HWND,
    message: u32,
    w: windows::Win32::Foundation::WPARAM,
    l: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    unsafe { DefWindowProcW(hwnd, message, w, l) }
}

pub(crate) fn show_wheel_surface(wheel: HWND) -> Result<()> {
    if let Some(surface) = WHEEL_SURFACE.get() {
        unsafe {
            let mut area = RECT::default();
            GetWindowRect(wheel, &mut area)?;
            SetWindowPos(
                surface,
                Some(HWND_TOPMOST),
                area.left,
                area.top,
                area.right - area.left,
                area.bottom - area.top,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )?;
        }
    }
    Ok(())
}

pub(crate) fn hide_wheel_surface() {
    if let Some(surface) = WHEEL_SURFACE.get() {
        unsafe {
            let _ = ShowWindow(surface, SW_HIDE);
        }
    }
}

pub(crate) fn revoke_targets() {
    DROP_WINDOWS.with_borrow_mut(|windows| {
        for hwnd in windows.drain(..) {
            unsafe {
                let _ = RevokeDragDrop(hwnd);
            }
        }
    });
    if let Some(surface) = WHEEL_SURFACE.take() {
        unsafe {
            let _ = DestroyWindow(surface);
        }
    }
}

#[implement(IDropTarget)]
struct FileTarget {
    app: AppHandle,
    hwnd: HWND,
    label: &'static str,
    active: Cell<bool>,
}

impl FileTarget {
    fn position(&self, point: &POINTL) -> PhysicalPosition<f64> {
        let mut point = POINT {
            x: point.x,
            y: point.y,
        };
        unsafe {
            let _ = ScreenToClient(self.hwnd, &mut point);
        }
        PhysicalPosition::new(f64::from(point.x), f64::from(point.y))
    }

    fn emit(&self, event: DragDropEvent) {
        crate::desktop::on_drop(&self.app, self.label, &event);
    }
}

impl IDropTarget_Impl for FileTarget_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        point: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let effect = unsafe { effect.as_mut() }.ok_or_else(|| Error::from_hresult(E_POINTER))?;
        let paths = data.as_ref().map(dropped_paths).unwrap_or_default();
        self.active
            .set(!paths.is_empty() && effect.0 & DROPEFFECT_COPY.0 != 0);
        *effect = if self.active.get() {
            DROPEFFECT_COPY
        } else {
            DROPEFFECT_NONE
        };
        if self.active.get() {
            self.emit(DragDropEvent::Enter {
                paths,
                position: self.position(point),
            });
        }
        Ok(())
    }

    fn DragOver(
        &self,
        _keys: MODIFIERKEYS_FLAGS,
        point: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        set_effect(effect, self.active.get())?;
        if self.active.get() {
            self.emit(DragDropEvent::Over {
                position: self.position(point),
            });
        }
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        if self.active.replace(false) {
            self.emit(DragDropEvent::Leave);
        }
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        point: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let active = self.active.replace(false);
        let paths = data
            .as_ref()
            .filter(|_| active)
            .map(dropped_paths)
            .unwrap_or_default();
        set_effect(effect, !paths.is_empty())?;
        if !paths.is_empty() {
            self.emit(DragDropEvent::Drop {
                paths,
                position: self.position(point),
            });
        }
        Ok(())
    }
}

fn set_effect(effect: *mut DROPEFFECT, copy: bool) -> windows::core::Result<()> {
    let effect = unsafe { effect.as_mut() }.ok_or_else(|| Error::from_hresult(E_POINTER))?;
    *effect = if copy {
        DROPEFFECT_COPY
    } else {
        DROPEFFECT_NONE
    };
    Ok(())
}

fn dropped_paths(data: &IDataObject) -> Vec<PathBuf> {
    unsafe {
        if let Ok(mut medium) = data.GetData(&super::file_drop::format()) {
            let drop = HDROP(medium.u.hGlobal.0);
            let paths = (0..DragQueryFileW(drop, u32::MAX, None))
                .map(|index| {
                    let size = DragQueryFileW(drop, index, None);
                    let mut name = vec![0u16; size as usize + 1];
                    let length = DragQueryFileW(drop, index, Some(&mut name));
                    PathBuf::from(OsString::from_wide(&name[..length as usize]))
                })
                .collect();
            ReleaseStgMedium(&mut medium);
            return paths;
        }
        let Ok(items): windows::core::Result<IShellItemArray> =
            SHCreateShellItemArrayFromDataObject(data)
        else {
            return Vec::new();
        };
        (0..items.GetCount().unwrap_or_default())
            .filter_map(|index| {
                let item = items.GetItemAt(index).ok()?;
                let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
                let path = PathBuf::from(OsString::from_wide(name.as_wide()));
                CoTaskMemFree(Some(name.0.cast()));
                Some(path)
            })
            .collect()
    }
}
