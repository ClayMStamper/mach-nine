//! Makes the app one that Windows knows: in the Start menu, on the desktop, and in
//! the list of installed programs. The programs themselves stay where they are.

use std::path::{Path, PathBuf};

use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::*;
use windows::core::{GUID, HSTRING, Interface, PCWSTR, Result};

const ENTRY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\MachNine";

fn folder(which: &GUID) -> Result<PathBuf> {
    unsafe {
        let path = SHGetKnownFolderPath(which, KF_FLAG_DEFAULT, None)?;
        let text = path.to_string().unwrap_or_default();
        CoTaskMemFree(Some(path.0 as *const _));
        Ok(text.into())
    }
}

fn shortcuts() -> Result<[PathBuf; 2]> {
    let name = "Mach Nine.lnk";
    Ok([
        folder(&FOLDERID_Programs)?.join(name),
        folder(&FOLDERID_Desktop)?.join(name),
    ])
}

fn link(to: &Path, at: &Path) -> Result<()> {
    let text = |p: &Path| HSTRING::from(p.as_os_str());
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&text(to))?;
        link.SetIconLocation(&text(to), 0)?;
        link.SetDescription(&HSTRING::from(
            "Say what you want; Claude does it on this PC",
        ))?;
        if let Some(folder) = std::env::var_os("USERPROFILE") {
            link.SetWorkingDirectory(&HSTRING::from(folder.as_os_str()))?;
        }
        link.cast::<IPersistFile>()?.Save(&text(at), true)
    }
}

fn note(name: &str, kind: REG_VALUE_TYPE, value: &[u8]) -> Result<()> {
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(ENTRY),
            &HSTRING::from(name),
            kind.0,
            Some(value.as_ptr().cast()),
            value.len() as u32,
        )
        .ok()
    }
}

pub fn install() -> std::result::Result<String, String> {
    let here = std::env::current_exe().map_err(|e| e.to_string())?;
    let app = here.with_file_name("mach9-app.exe");
    // From the installer, which has a way of its own to take everything out again.
    let remover = Some(here.with_file_name("Uninstall.exe")).filter(|p| p.is_file());
    if !app.is_file() {
        return Err(format!(
            "{} is missing. Install Mach Nine again.",
            app.display()
        ));
    }
    let work = || -> Result<()> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        for at in shortcuts()? {
            link(&app, &at)?;
        }
        let words = |text: String| -> Vec<u8> {
            let units = text.encode_utf16().chain([0]);
            units.flat_map(u16::to_le_bytes).collect()
        };
        for (name, text) in [
            ("DisplayName", "Mach Nine".to_string()),
            ("DisplayVersion", env!("CARGO_PKG_VERSION").to_string()),
            ("DisplayIcon", app.display().to_string()),
            ("Publisher", "ClayMStamper".to_string()),
            (
                "InstallLocation",
                here.parent().unwrap_or(&here).display().to_string(),
            ),
            (
                "UninstallString",
                match &remover {
                    Some(remover) => format!("\"{}\"", remover.display()),
                    None => format!("\"{}\" uninstall", here.display()),
                },
            ),
        ] {
            note(name, REG_SZ, &words(text))?;
        }
        note("NoModify", REG_DWORD, &1u32.to_le_bytes())?;
        note("NoRepair", REG_DWORD, &1u32.to_le_bytes())?;
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
        Ok(())
    };
    work().map_err(|e| format!("Windows would not have it: {e}"))?;
    Ok("Mach Nine is in the Start menu and on the desktop. Ctrl+Alt+9 brings it up while it is open.".into())
}

pub fn uninstall() -> std::result::Result<String, String> {
    let here = std::env::current_exe().map_err(|e| e.to_string())?;
    if here.with_file_name("Uninstall.exe").is_file() {
        return Err("This one came with the installer. Remove it in Windows under Settings, Apps, Installed apps.".into());
    }
    for at in shortcuts().map_err(|e| e.to_string())? {
        if at.exists() {
            std::fs::remove_file(&at).map_err(|e| format!("{}: {e}", at.display()))?;
        }
    }
    // It may never have been there.
    let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(HSTRING::from(ENTRY).as_ptr())) };
    Ok("Mach Nine is out of the Start menu. `cargo uninstall mach9` removes the programs; your preferences in ~/.mach9 stay.".into())
}
