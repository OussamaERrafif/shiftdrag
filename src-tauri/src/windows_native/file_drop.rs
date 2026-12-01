use anyhow::{bail, Result};
use std::{mem::size_of, path::PathBuf, ptr};
use windows::{
    core::{implement, Error, Ref, BOOL, HRESULT},
    Win32::{
        Foundation::{
            GlobalFree, DATA_S_SAMEFORMATETC, DRAGDROP_S_CANCEL, DRAGDROP_S_DROP,
            DRAGDROP_S_USEDEFAULTCURSORS, DV_E_FORMATETC, E_NOTIMPL, E_POINTER,
            OLE_E_ADVISENOTSUPPORTED, S_OK,
        },
        System::{
            Com::{
                IAdviseSink, IDataObject, IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA,
                DATADIR_GET, DVASPECT_CONTENT, FORMATETC, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
            },
            Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE},
            Ole::{
                DoDragDrop, IDropSource, IDropSource_Impl, CF_HDROP, DROPEFFECT, DROPEFFECT_COPY,
            },
            SystemServices::MODIFIERKEYS_FLAGS,
        },
        UI::Shell::{SHCreateStdEnumFmtEtc, DROPFILES},
    },
};

#[implement(IDropSource)]
struct FileDrag;

impl IDropSource_Impl for FileDrag_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, _keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        if escape.as_bool() {
            DRAGDROP_S_CANCEL
        } else if super::left_down() {
            S_OK
        } else {
            DRAGDROP_S_DROP
        }
    }

    fn GiveFeedback(&self, _effect: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

pub(super) fn drag(paths: &[PathBuf]) -> Result<()> {
    let source: IDropSource = FileDrag.into();
    let mut effect = DROPEFFECT::default();
    unsafe {
        DoDragDrop(&data_object(paths)?, &source, DROPEFFECT_COPY, &mut effect).ok()?;
    }
    Ok(())
}

#[implement(IDataObject)]
struct FileDrop {
    // DROPFILES expects a stream of terminated wide paths followed by a second terminator.
    paths: Vec<u16>,
}

pub(super) fn data_object(paths: &[PathBuf]) -> Result<IDataObject> {
    if paths.is_empty() {
        bail!("Choose at least one file.");
    }
    let mut list = Vec::new();
    for path in paths {
        if !path.exists() {
            bail!("The file no longer exists: {}", path.display());
        }
        list.extend(super::wide(path.as_os_str())?);
    }
    list.push(0);
    Ok(FileDrop { paths: list }.into())
}

pub(super) fn format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

impl IDataObject_Impl for FileDrop_Impl {
    fn GetData(&self, requested: *const FORMATETC) -> windows::core::Result<STGMEDIUM> {
        self.QueryGetData(requested).ok()?;
        let header_size = size_of::<DROPFILES>();
        let bytes = header_size + std::mem::size_of_val(self.paths.as_slice());
        unsafe {
            let handle = GlobalAlloc(GMEM_MOVEABLE, bytes)?;
            let buffer = GlobalLock(handle).cast::<u8>();
            if buffer.is_null() {
                let error = Error::from_thread();
                let _ = GlobalFree(Some(handle));
                return Err(error);
            }
            buffer.cast::<DROPFILES>().write(DROPFILES {
                pFiles: header_size as u32,
                fWide: BOOL(1),
                ..Default::default()
            });
            buffer
                .add(header_size)
                .cast::<u16>()
                .copy_from_nonoverlapping(self.paths.as_ptr(), self.paths.len());
            let _ = GlobalUnlock(handle);
            Ok(STGMEDIUM {
                tymed: TYMED_HGLOBAL.0 as u32,
                u: STGMEDIUM_0 { hGlobal: handle },
                ..Default::default()
            })
        }
    }

    fn QueryGetData(&self, requested: *const FORMATETC) -> HRESULT {
        let Some(requested) = (unsafe { requested.as_ref() }) else {
            return E_POINTER;
        };
        let supported = format();
        if requested.cfFormat == supported.cfFormat
            && requested.dwAspect == supported.dwAspect
            && requested.lindex == supported.lindex
            && (requested.tymed & supported.tymed) != 0
        {
            S_OK
        } else {
            DV_E_FORMATETC
        }
    }

    fn GetCanonicalFormatEtc(&self, _input: *const FORMATETC, output: *mut FORMATETC) -> HRESULT {
        if output.is_null() {
            return E_POINTER;
        }
        unsafe {
            (*output).ptd = ptr::null_mut();
        }
        DATA_S_SAMEFORMATETC
    }

    fn GetDataHere(
        &self,
        _format: *const FORMATETC,
        _medium: *mut STGMEDIUM,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn SetData(
        &self,
        _format: *const FORMATETC,
        _medium: *const STGMEDIUM,
        _release: BOOL,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn EnumFormatEtc(&self, direction: u32) -> windows::core::Result<IEnumFORMATETC> {
        if direction != DATADIR_GET.0 as u32 {
            return Err(E_NOTIMPL.into());
        }
        unsafe { SHCreateStdEnumFmtEtc(&[format()]) }
    }

    fn DAdvise(
        &self,
        _format: *const FORMATETC,
        _flags: u32,
        _sink: Ref<IAdviseSink>,
    ) -> windows::core::Result<u32> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }

    fn DUnadvise(&self, _connection: u32) -> windows::core::Result<()> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }

    fn EnumDAdvise(&self) -> windows::core::Result<IEnumSTATDATA> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
}
