//! Starting Tether when you log in, in the background (no window), so
//! messages and calls reach you without opening it first.
//!
//! Linux: a systemd user service tied to the graphical session, which GNOME,
//! KDE and wlroots sessions like Mango all start; XDG autostart where there's
//! no systemd. Windows: the "Run" key in the registry.

/// The argument that starts Tether without showing its window.
pub const BACKGROUND: &str = "--background";

#[cfg(target_os = "linux")]
mod imp {
    use std::path::PathBuf;

    use anyhow::Context;

    const UNIT: &str = "tether.service";

    fn config() -> PathBuf {
        gtk::glib::user_config_dir()
    }

    fn systemd() -> bool {
        std::path::Path::new("/run/systemd/system").exists()
    }

    fn unit() -> PathBuf {
        config().join("systemd/user").join(UNIT)
    }

    fn wants() -> PathBuf {
        config().join("systemd/user/graphical-session.target.wants").join(UNIT)
    }

    fn desktop_file() -> PathBuf {
        config().join("autostart").join(format!("{}.desktop", crate::APP_ID))
    }

    pub fn enabled() -> bool {
        if systemd() { wants().exists() } else { desktop_file().exists() }
    }

    pub fn set(on: bool) -> anyhow::Result<()> {
        let program = std::env::current_exe().context("finding Tether's program")?;
        // systemd and desktop files both split on spaces; quote the path.
        let program = format!("\"{}\"", program.display().to_string().replace('"', "\\\""));
        if systemd() {
            if on {
                std::fs::create_dir_all(wants().parent().unwrap())?;
                std::fs::write(
                    unit(),
                    format!(
                        "[Unit]\n\
                         Description=Tether, in the background\n\
                         PartOf=graphical-session.target\n\
                         After=graphical-session.target\n\n\
                         [Service]\n\
                         ExecStart={program} {}\n\n\
                         [Install]\n\
                         WantedBy=graphical-session.target\n",
                        super::BACKGROUND
                    ),
                )?;
                let _ = std::fs::remove_file(wants());
                std::os::unix::fs::symlink(unit(), wants())?;
            } else {
                let _ = std::fs::remove_file(wants());
                let _ = std::fs::remove_file(unit());
            }
            // Tell systemd now rather than at the next login; harmless if it can't.
            let _ = std::process::Command::new("systemctl").args(["--user", "daemon-reload"]).status();
        } else if on {
            std::fs::create_dir_all(desktop_file().parent().unwrap())?;
            std::fs::write(
                desktop_file(),
                format!(
                    "[Desktop Entry]\nType=Application\nName=Tether\nIcon={}\nExec={program} {}\nNoDisplay=true\n",
                    crate::APP_ID,
                    super::BACKGROUND
                ),
            )?;
        } else {
            let _ = std::fs::remove_file(desktop_file());
        }
        Ok(())
    }
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
    };

    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const NAME: &str = "Tether";

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    pub fn enabled() -> bool {
        let (key, name) = (wide(KEY), wide(NAME));
        let mut size = 0u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut size,
            )
        };
        status == 0
    }

    pub fn set(on: bool) -> anyhow::Result<()> {
        let (key, name) = (wide(KEY), wide(NAME));
        let status = if on {
            let program = std::env::current_exe()?;
            let command = wide(&format!("\"{}\" {}", program.display(), super::BACKGROUND));
            unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    key.as_ptr(),
                    name.as_ptr(),
                    REG_SZ,
                    command.as_ptr().cast(),
                    (command.len() * 2) as u32,
                )
            }
        } else {
            match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) } {
                // Already off.
                2 => 0,
                status => status,
            }
        };
        if status != 0 {
            anyhow::bail!("Windows wouldn't change it (error {status})");
        }
        Ok(())
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod imp {
    pub fn enabled() -> bool {
        false
    }
    pub fn set(_on: bool) -> anyhow::Result<()> {
        anyhow::bail!("not on this system")
    }
}

pub use imp::{enabled, set};
