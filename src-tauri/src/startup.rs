//! Windows sign-in opens the tray. Explicit launches reveal the existing window.
use std::ffi::OsStr;

pub fn tray_launch(args: impl IntoIterator<Item = impl AsRef<OsStr>>) -> bool {
    args.into_iter().any(|arg| arg.as_ref() == "--tray")
}

#[cfg(any(windows, test))]
fn command(exe: &std::path::Path) -> Result<String, String> {
    let path = exe
        .to_str()
        .ok_or("Windows could not read Bunni’s installation path.")?;
    let command = format!(r#""{path}" --tray"#);
    if command.encode_utf16().count() > 260 {
        return Err("The installation path is too long for Windows startup.".into());
    }
    Ok(command)
}

// Read Windows' actual registration instead of storing a second preference in
// the download queue. Only a packaged app can change its own fixed entry.
#[tauri::command]
pub fn windows_startup(enabled: Option<bool>) -> Result<Option<bool>, String> {
    #[cfg(windows)]
    if !cfg!(debug_assertions)
        && matches!(
            tauri::utils::platform::bundle_type(),
            Some(tauri::utils::config::BundleType::Nsis)
        )
    {
        return registration(enabled).map(Some);
    }
    let _ = enabled;
    Ok(None)
}

#[cfg(windows)]
fn registration(enabled: Option<bool>) -> Result<bool, String> {
    use std::{env, io::ErrorKind};
    use winreg::{
        RegKey,
        enums::{HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE},
    };
    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const NAME: &str = "Bunni";
    let error = |e: std::io::Error| format!("Windows startup is unavailable. {e}");
    let expected = command(&env::current_exe().map_err(error)?)?;
    let access = if enabled.is_some() {
        KEY_QUERY_VALUE | KEY_SET_VALUE
    } else {
        KEY_QUERY_VALUE
    };
    let run = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(RUN, access)
        .map_err(error)?;
    let active = match run.get_value::<String, _>(NAME) {
        Ok(value) if value.eq_ignore_ascii_case(&expected) => true,
        Ok(_) => return Err("Another Bunni installation owns this Windows startup entry.".into()),
        Err(e) if e.kind() == ErrorKind::NotFound => false,
        Err(e) => return Err(error(e)),
    };
    match enabled {
        Some(true) if !active => run.set_value(NAME, &expected).map_err(error)?,
        Some(false) if active => run.delete_value(NAME).map_err(error)?,
        _ => return Ok(active),
    }
    Ok(!active)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn sign_in_and_manual_launch_are_distinct() {
        assert!(tray_launch(["bunni.exe", "--tray"]));
        assert!(tray_launch(["--tray"]));
        assert!(!tray_launch(["bunni.exe"]));
        assert!(!tray_launch(["bunni.exe", "--tray-other"]));
        let path = Path::new(r"C:\Users\Zoë Smith\AppData\Local\Bunni\bunni.exe");
        assert_eq!(
            command(path).unwrap(),
            r#""C:\Users\Zoë Smith\AppData\Local\Bunni\bunni.exe" --tray"#
        );
        assert!(command(Path::new(&"a".repeat(260))).is_err());
    }
}
