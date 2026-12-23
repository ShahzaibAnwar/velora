//! Offer Velora for magnet links and .torrent files.
//!
//! Windows lets only the user choose a default app, so this registers Velora as a candidate (all under
//! HKCU) and opens the settings page where the choice is made. Only done when the user asks for it.

use serde::Serialize;
use velora_engine::ErrorInfo;

#[derive(Debug, Clone, Copy, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FileTypes {
    pub supported: bool,
    /// Velora is what Windows opens these with.
    pub magnet: bool,
    pub torrent: bool,
}

#[cfg(windows)]
mod imp {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    use super::*;

    const TORRENT: &str = "Velora.Torrent";
    const MAGNET: &str = "Velora.Magnet";
    const CAPABILITIES: &str = r"Software\Velora\Capabilities";

    fn err(e: std::io::Error) -> ErrorInfo {
        ErrorInfo::new("file_types", format!("Couldn't register Velora with Windows: {e}"))
    }

    pub fn register() -> Result<(), ErrorInfo> {
        let exe = std::env::current_exe().map_err(err)?;
        let exe = exe.to_string_lossy();
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let set = |path: &str, values: &[(&str, &str)]| -> Result<(), ErrorInfo> {
            let (key, _) = hkcu.create_subkey(path).map_err(err)?;
            values.iter().try_for_each(|(name, value)| key.set_value(name, value)).map_err(err)
        };
        for (id, title) in [(TORRENT, "Torrent"), (MAGNET, "Magnet link")] {
            let class = format!(r"Software\Classes\{id}");
            set(&class, &[("", title)])?;
            set(&format!(r"{class}\DefaultIcon"), &[("", &format!("{exe},0"))])?;
            set(&format!(r"{class}\shell\open\command"), &[("", &format!("\"{exe}\" \"%1\""))])?;
        }
        set(&format!(r"Software\Classes\{MAGNET}"), &[("URL Protocol", "")])?;
        set(r"Software\Classes\.torrent\OpenWithProgids", &[(TORRENT, "")])?;
        set(CAPABILITIES, &[("ApplicationName", "Velora"), ("ApplicationDescription", "Velora Download Manager")])?;
        set(&format!(r"{CAPABILITIES}\FileAssociations"), &[(".torrent", TORRENT)])?;
        set(&format!(r"{CAPABILITIES}\UrlAssociations"), &[("magnet", MAGNET)])?;
        set(r"Software\RegisteredApplications", &[("Velora", CAPABILITIES)])?;
        // SAFETY: no pointers are passed; tells Explorer that associations changed.
        unsafe {
            use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
            SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, std::ptr::null(), std::ptr::null());
        }
        Ok(())
    }

    pub fn status() -> FileTypes {
        let chosen = |path: &str, id: &str| {
            let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey(format!(r"{path}\UserChoice"));
            key.and_then(|k| k.get_value::<String, _>("ProgId")).is_ok_and(|v| v == id)
        };
        FileTypes {
            supported: true,
            magnet: chosen(r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\magnet", MAGNET),
            torrent: chosen(r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.torrent", TORRENT),
        }
    }
}

#[cfg(windows)]
pub use imp::{register, status};

#[cfg(not(windows))]
pub fn register() -> Result<(), ErrorInfo> {
    Err(ErrorInfo::new("unsupported", "Only available on Windows."))
}

#[cfg(not(windows))]
pub fn status() -> FileTypes {
    FileTypes::default()
}
