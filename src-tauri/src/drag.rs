//! Bir kopyayı Tuckler'dan başka bir uygulamaya sürükleyip bırakmak (OLE sürükle-bırak).
//!
//! Metin CF_UNICODETEXT olarak, dosyalar kabuk nesnesi olarak (Gezgin'e kopyalanır,
//! taşınmaz), görsel geçici bir PNG dosyası ve CF_DIB olarak gider. Geçici dosya bir
//! dakika sonra silinir.

use crate::watcher::ClipContent;

/// Sürüklenen görselin geçici klasörü.
pub fn temp_dir() -> std::path::PathBuf {
    std::env::temp_dir().join("Tuckler-drag")
}

/// Önceki sürüklemelerden kalan dosyalar (açılışta ve her sürüklemede).
pub fn clear_temp() {
    let _ = std::fs::remove_dir_all(temp_dir());
}

#[cfg(windows)]
pub use win::drag_out;

#[cfg(windows)]
mod win {
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};

    use windows::core::{implement, BOOL, HRESULT, PCWSTR};
    use windows::Win32::Foundation::{DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, S_OK};
    use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL};
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows::Win32::System::Ole::{
        DoDragDrop, IDropSource, IDropSource_Impl, OleInitialize, CF_DIB, CF_UNICODETEXT, DROPEFFECT, DROPEFFECT_COPY,
    };
    use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{ILFree, SHCreateDataObject, SHParseDisplayName};

    use super::ClipContent;

    #[implement(IDropSource)]
    struct Source;

    impl IDropSource_Impl for Source_Impl {
        fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
            if escape.as_bool() {
                DRAGDROP_S_CANCEL
            } else if keys.0 & MK_LBUTTON.0 == 0 {
                DRAGDROP_S_DROP
            } else {
                S_OK
            }
        }
        fn GiveFeedback(&self, _effect: DROPEFFECT) -> HRESULT {
            DRAGDROP_S_USEDEFAULTCURSORS
        }
    }

    fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
        s.encode_wide().chain(Some(0)).collect()
    }

    /// Baytlar HGLOBAL'e kopyalanıp veri nesnesine verilir (sahipliği nesneye geçer).
    fn set_global(data: &IDataObject, format: u16, bytes: &[u8]) -> windows::core::Result<()> {
        unsafe {
            let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
            let p = GlobalLock(h) as *mut u8;
            if p.is_null() {
                return Err(windows::core::Error::from_thread());
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
            let _ = GlobalUnlock(h);
            let fmt = FORMATETC { cfFormat: format, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
            let medium = STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: h }, pUnkForRelease: Default::default() };
            data.SetData(&fmt, &medium, true)
        }
    }

    /// Var olan dosyaların kabuk veri nesnesi (CF_HDROP ve kabuğun diğer biçimleri).
    fn files_object(paths: &[PathBuf]) -> windows::core::Result<IDataObject> {
        let mut pidls: Vec<*mut ITEMIDLIST> = Vec::new();
        for p in paths.iter().filter(|p| p.exists()) {
            let name = wide(p.as_os_str());
            let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
            if unsafe { SHParseDisplayName(PCWSTR(name.as_ptr()), None, &mut pidl, 0, None) }.is_ok() && !pidl.is_null() {
                pidls.push(pidl);
            }
        }
        let list: Vec<*const ITEMIDLIST> = pidls.iter().map(|&p| p as *const _).collect();
        let result = if list.is_empty() {
            Err(windows::core::Error::new(windows::Win32::Foundation::E_INVALIDARG, "no file to drag"))
        } else {
            // Mutlak PIDL'ler: kök klasör yok.
            unsafe { SHCreateDataObject(None, Some(&list), None) }
        };
        for p in pidls {
            unsafe { ILFree(Some(p)) };
        }
        result
    }

    fn empty_object() -> windows::core::Result<IDataObject> {
        unsafe { SHCreateDataObject(None, None, None) }
    }

    /// Sürüklemeyi başlatır; bırakılana ya da Esc'e basılana kadar döner (ana iş parçacığı).
    /// Bırakıldıysa `true`.
    pub fn drag_out(content: &ClipContent, png: Option<(&Path, &[u8])>) -> Result<bool, String> {
        let _ = unsafe { OleInitialize(None) };
        let data = match content {
            ClipContent::Text { plain, .. } => {
                let data = empty_object().map_err(|e| e.to_string())?;
                let bytes: Vec<u8> = plain.encode_utf16().chain(Some(0)).flat_map(u16::to_le_bytes).collect();
                set_global(&data, CF_UNICODETEXT.0, &bytes).map_err(|e| e.to_string())?;
                data
            }
            ClipContent::Files(paths) => files_object(paths).map_err(|e| e.to_string())?,
            ClipContent::Image { bmp } => {
                // Dosya olarak (sohbet uygulamaları, Gezgin) ve CF_DIB olarak (Word, Paint).
                let (path, bytes) = png.ok_or("no image file")?;
                std::fs::create_dir_all(path.parent().ok_or("bad path")?).map_err(|e| e.to_string())?;
                std::fs::write(path, bytes).map_err(|e| e.to_string())?;
                let data = files_object(&[path.to_path_buf()]).map_err(|e| e.to_string())?;
                if bmp.len() > 14 {
                    let _ = set_global(&data, CF_DIB.0, &bmp[14..]);
                }
                data
            }
        };
        let source: IDropSource = Source.into();
        let mut effect = DROPEFFECT(0);
        let hr = unsafe { DoDragDrop(&data, &source, DROPEFFECT_COPY, &mut effect) };
        Ok(hr == DRAGDROP_S_DROP && effect.0 != 0)
    }
}
