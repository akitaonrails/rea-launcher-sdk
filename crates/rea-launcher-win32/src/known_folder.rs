//! Windows Known Folders (`Documents`, `Public\Documents`, `Saved Games`).
//!
//! Windows 11 with OneDrive Known Folder Move redirects `FOLDERID_Documents`
//! (`CSIDL_PERSONAL`) to `%USERPROFILE%\OneDrive\Documents` while leaving
//! `%USERPROFILE%` itself untouched. A game that asks `shell32` for
//! `CSIDL_PERSONAL` (`SEGA Rally_SSE1.exe`, `DiRT.exe`;
//! rea-sega-rally-revo#14) reads the redirected folder, so a launcher that
//! joins `%USERPROFILE%` with `"Documents"` writes its configuration where
//! the game never looks.
//!
//! Each helper queries `SHGetKnownFolderPath` first, falls back to
//! `SHGetFolderPathW` where a legacy `CSIDL_*` exists, and falls back to the
//! standard environment variable (`USERPROFILE` or `PUBLIC`) on non-Windows
//! hosts or stripped environments.

use std::ffi::OsStr;
use std::path::PathBuf;

/// The current user's `Documents` folder (`FOLDERID_Documents` /
/// `CSIDL_PERSONAL`), including OneDrive or Explorer folder redirection.
pub fn documents() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::{CSIDL_PERSONAL, FOLDERID_Documents};
        if let Some(path) =
            known_folder(&FOLDERID_Documents).or_else(|| csidl_folder(CSIDL_PERSONAL as i32))
        {
            return Some(path);
        }
    }
    legacy_documents()
}

/// The unredirected `%USERPROFILE%\Documents` path, for carrying over a
/// file an older launcher wrote there when [`documents`] points elsewhere
/// (such as `%USERPROFILE%\OneDrive\Documents`).
pub fn legacy_documents() -> Option<PathBuf> {
    documents_from_env(std::env::var_os("USERPROFILE").as_deref())
}

/// The shared `Public\Documents` folder (`FOLDERID_PublicDocuments` /
/// `CSIDL_COMMON_DOCUMENTS`).
pub fn public_documents() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::{CSIDL_COMMON_DOCUMENTS, FOLDERID_PublicDocuments};
        if let Some(path) = known_folder(&FOLDERID_PublicDocuments)
            .or_else(|| csidl_folder(CSIDL_COMMON_DOCUMENTS as i32))
        {
            return Some(path);
        }
    }
    public_documents_from_env(std::env::var_os("PUBLIC").as_deref())
}

/// The current user's `Saved Games` folder (`FOLDERID_SavedGames`),
/// falling back to `%USERPROFILE%\Saved Games`.
pub fn saved_games() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::FOLDERID_SavedGames;
        if let Some(path) = known_folder(&FOLDERID_SavedGames) {
            return Some(path);
        }
    }
    saved_games_from_env(std::env::var_os("USERPROFILE").as_deref())
}

/// Pure fallback for [`documents`] and [`legacy_documents`].
pub fn documents_from_env(user_profile: Option<&OsStr>) -> Option<PathBuf> {
    non_empty_dir(user_profile).map(|p| p.join("Documents"))
}

/// Pure fallback for [`public_documents`].
pub fn public_documents_from_env(public_dir: Option<&OsStr>) -> Option<PathBuf> {
    non_empty_dir(public_dir).map(|p| p.join("Documents"))
}

/// Pure fallback for [`saved_games`].
pub fn saved_games_from_env(user_profile: Option<&OsStr>) -> Option<PathBuf> {
    non_empty_dir(user_profile).map(|p| p.join("Saved Games"))
}

fn non_empty_dir(value: Option<&OsStr>) -> Option<PathBuf> {
    let value = value?;
    (!value.is_empty()).then(|| PathBuf::from(value))
}

#[cfg(windows)]
fn known_folder(id: &windows_sys::core::GUID) -> Option<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::ptr::null_mut;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::SHGetKnownFolderPath;

    let mut raw: windows_sys::core::PWSTR = null_mut();
    // SAFETY: `id` points to a static GUID and `raw` receives a
    // CoTaskMemAlloc-allocated NUL-terminated UTF-16 string (or null on
    // failure), which we copy before freeing with `CoTaskMemFree`.
    unsafe {
        let hr = SHGetKnownFolderPath(id, 0, null_mut(), &mut raw);
        let out = if hr >= 0 && !raw.is_null() {
            let mut len = 0usize;
            while *raw.add(len) != 0 {
                len += 1;
            }
            let text = OsString::from_wide(std::slice::from_raw_parts(raw, len));
            (!text.is_empty()).then(|| PathBuf::from(text))
        } else {
            None
        };
        if !raw.is_null() {
            CoTaskMemFree(raw as *const _);
        }
        out
    }
}

#[cfg(windows)]
fn csidl_folder(csidl: i32) -> Option<PathBuf> {
    use std::ptr::null_mut;
    use windows_sys::Win32::UI::Shell::SHGetFolderPathW;

    let mut buf = [0u16; 260];
    // SAFETY: `SHGetFolderPathW` writes a NUL-terminated UTF-16 path of at
    // most `MAX_PATH` (260) wide characters into `buf`.
    let hr = unsafe { SHGetFolderPathW(null_mut(), csidl, null_mut(), 0, buf.as_mut_ptr()) };
    if hr < 0 {
        return None;
    }
    let text = crate::wide::from_wide(&buf);
    (!text.is_empty()).then(|| PathBuf::from(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn environment_fallbacks_ignore_missing_and_empty_variables() {
        assert_eq!(documents_from_env(None), None);
        assert_eq!(documents_from_env(Some(OsStr::new(""))), None);
        assert_eq!(
            documents_from_env(Some(OsStr::new(r"C:\Users\Alice"))),
            Some(PathBuf::from(r"C:\Users\Alice").join("Documents"))
        );
        assert_eq!(
            public_documents_from_env(Some(OsStr::new(r"C:\Users\Public"))),
            Some(PathBuf::from(r"C:\Users\Public").join("Documents"))
        );
        assert_eq!(
            saved_games_from_env(Some(OsStr::new(r"C:\Users\Alice"))),
            Some(PathBuf::from(r"C:\Users\Alice").join("Saved Games"))
        );
    }

    #[cfg(windows)]
    #[test]
    fn shell_known_folders_resolve_under_windows_and_wine() {
        let docs = documents().expect("Documents resolves");
        let public = public_documents().expect("Public Documents resolves");
        let saves = saved_games().expect("Saved Games resolves");
        assert!(!docs.as_os_str().is_empty(), "{docs:?}");
        assert!(!public.as_os_str().is_empty(), "{public:?}");
        assert!(!saves.as_os_str().is_empty(), "{saves:?}");
    }
}
