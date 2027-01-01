//! Installing the launcher itself, without a third-party wizard: the launcher's own executable
//! is the installer.
//!
//! - **Windows**: `dev-launcher-windows-<arch>-setup.exe` is the launcher. Started under that
//!   name (or with `--setup`) it shows the install screen, copies itself to
//!   `%LOCALAPPDATA%\Programs\DEV\Launcher` (or `Program Files\DEV\Launcher` for everyone, elevated through
//!   UAC), adds the Start menu and desktop shortcuts and the "Installed apps" entry, whose
//!   uninstall command is `dev-launcher.exe --uninstall`.
//! - **Linux AppImage**: on first start from anywhere else it offers to move itself to
//!   `~/Applications`, add a menu entry and icon, and link `~/.local/bin/dev-launcher`.
//! - **macOS**: the DMG is drag-and-drop; nothing to do here.
//!
//! Headless: `--install [--everyone] [--desktop-shortcut]`, `--uninstall --quiet [--remove-data]`.

use std::path::{Path, PathBuf};

use crate::paths;

/// The display name: the "Installed apps" entry, the shortcuts and the data folders.
pub const NAME: &str = "D.E.V. Launcher";
/// Every D.E.V. app installs in this suite folder (`Programs\DEV\<App>`).
#[cfg_attr(not(windows), allow(dead_code))]
const SUITE_FOLDER: &str = "DEV";
/// The launcher's own folder in the suite folder.
#[cfg_attr(not(windows), allow(dead_code))]
const APP_FOLDER: &str = "Launcher";
#[cfg_attr(not(windows), allow(dead_code))]
const REG_ID: &str = "dev.skryx.devlauncher";
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const APPIMAGE_NAME: &str = "DEV-Launcher.AppImage";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// Windows: install in Program Files for every user (asks for administrator rights).
    pub everyone: bool,
    /// Windows: a shortcut on the desktop too.
    pub desktop_shortcut: bool,
}

/// What the setup screen is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Install,
    Uninstall,
}

/// Whether this start should show the setup screen instead of the launcher.
pub fn mode_for_this_start(forced: Option<Mode>) -> Option<Mode> {
    if forced.is_some() {
        return forced;
    }
    let exe = std::env::current_exe().ok()?;
    if cfg!(windows) {
        let stem = exe.file_stem()?.to_string_lossy().to_ascii_lowercase();
        return stem.contains("setup").then_some(Mode::Install);
    }
    if cfg!(target_os = "linux") {
        // An AppImage started from Downloads (or anywhere but its installed place).
        let appimage = PathBuf::from(std::env::var_os("APPIMAGE")?);
        if Some(&appimage) == installed_program().as_ref() || appimage_setup_declined(&appimage) {
            return None;
        }
        return Some(Mode::Install);
    }
    None
}

/// The installed launcher, if any.
pub fn installed_program() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        return win::installed().map(|(dir, _)| dir.join("dev-launcher.exe")).filter(|p| p.exists());
    }
    #[cfg(target_os = "linux")]
    {
        let p = linux_target();
        return p.exists().then_some(p);
    }
    #[allow(unreachable_code)]
    None
}

/// Windows: `%LOCALAPPDATA%\Programs` for one user, `Program Files` for everyone.
#[cfg_attr(not(windows), allow(dead_code))]
fn windows_programs(everyone: bool) -> PathBuf {
    if everyone { std::env::var_os("ProgramFiles").map_or_else(|| PathBuf::from(r"C:\Program Files"), PathBuf::from) } else { paths::windows_user_programs() }
}

/// Where a new install goes (Windows: `Programs\DEV\Launcher`).
pub fn target_dir(opts: Options) -> PathBuf {
    if cfg!(windows) { windows_programs(opts.everyone).join(SUITE_FOLDER).join(APP_FOLDER) } else { paths::user_applications() }
}

// TEMPORARY folder move (added 2027-01-01): remove after a few releases.
// Up to 1.0.2 the launcher installed in `Programs\D.E.V. Launcher`. An install sitting exactly
// there moves to the suite folder on its next update; a folder the user chose stays.

/// Windows: the folder releases up to 1.0.2 installed in, for this scope.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn old_default_dir(everyone: bool) -> PathBuf {
    windows_programs(everyone).join(NAME)
}

/// The same folder, as Windows compares paths (case, separators, a trailing separator).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn same_dir(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase();
    norm(a) == norm(b)
}

/// The folder an install or update goes in: the recorded one, unless it is exactly the old
/// default (then the new default), or nothing is recorded (the new default).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn choose_dir(recorded: Option<&Path>, new_default: &Path, old_default: &Path) -> PathBuf {
    match recorded {
        Some(dir) if !same_dir(dir, old_default) => dir.to_path_buf(),
        _ => new_default.to_path_buf(),
    }
}

/// Where this install or update goes, given what is already installed for this scope.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn planned_dir(opts: Options) -> PathBuf {
    #[cfg(windows)]
    {
        let recorded = win::installed_for(opts.everyone);
        return choose_dir(recorded.as_deref(), &target_dir(opts), &old_default_dir(opts.everyone));
    }
    #[allow(unreachable_code)]
    target_dir(opts)
}

/// Windows, `--updated`: this copy was updated in place in the old default folder for one user
/// (by 1.0.2, which doesn't know about the move). It installs itself in the new folder and
/// returns the copy there, for the caller to start instead. `None`: nothing to move.
pub fn move_running_copy() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let me = std::env::current_exe().ok()?;
        let old = old_default_dir(false);
        if !me.parent().is_some_and(|p| same_dir(p, &old)) {
            return None;
        }
        // 1.0.2 restarts the tray and the window at once: only one of them may install, the
        // other waits here and then finds the new folder recorded. The lock ends with the process.
        let _lock = move_lock();
        let dir = win::installed_for(false)?;
        if same_dir(&dir, &old)
            && let Err(e) = win::install(Options { everyone: false, desktop_shortcut: false })
        {
            log::error!("setup: couldn't move to the new folder: {e}");
            return None;
        }
        let dir = win::installed_for(false)?;
        let exe = dir.join("dev-launcher.exe");
        return (!same_dir(&dir, &old) && exe.is_file()).then_some(exe);
    }
    #[allow(unreachable_code)]
    None
}

/// The lock that lets one process at a time move the launcher (`None`: carry on without it).
#[cfg(windows)]
fn move_lock() -> Option<std::fs::File> {
    let dir = paths::data_dir();
    let opened =
        std::fs::create_dir_all(&dir).and_then(|()| std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("folder-move.lock")));
    match opened.and_then(|f| f.lock().map(|()| f)) {
        Ok(f) => Some(f),
        Err(e) => {
            log::warn!("setup: no move lock ({e})");
            None
        }
    }
}

/// Windows, one user: install the downloaded launcher `setup` in the new folder (an update of a
/// copy in the old default folder) and show `version` in "Installed apps".
pub fn move_with_update(setup: &Path, version: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        win::install_from(setup, Options { everyone: false, desktop_shortcut: false })?;
        win::record_version(version, false);
        return Ok(());
    }
    #[allow(unreachable_code)]
    {
        let _ = (setup, version);
        Err("only Windows installs move folders".into())
    }
}

/// Windows, one user: delete the old default folder once nothing runs from it. Only the files
/// the launcher put there go; a folder with anything else in it stays.
pub fn remove_old_default_dir() {
    #[cfg(windows)]
    {
        let old = old_default_dir(false);
        let running_there = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| same_dir(p, &old))).unwrap_or(true);
        if !old.is_dir() || running_there || win::installed_for(false).is_some_and(|dir| same_dir(&dir, &old)) {
            return;
        }
        let Ok(entries) = std::fs::read_dir(&old) else { return };
        for e in entries.flatten() {
            if owned_file(&e.file_name().to_string_lossy()) && e.path().is_file() {
                // A copy still running keeps its file: the folder then stays until next time.
                let _ = std::fs::remove_file(e.path());
            }
        }
        // Not recursive: it goes only if it is empty now.
        if std::fs::remove_dir(&old).is_ok() {
            log::info!("setup: removed the old folder {}", old.display());
        }
    }
}

/// Files the launcher's install and its updates leave in its folder.
#[cfg_attr(not(windows), allow(dead_code))]
fn owned_file(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n == "dev-launcher.exe" || n == "dev-launcher.exe.new" || n == ".dev-launcher-update.exe" || (n.starts_with("dev-launcher.exe") && n.ends_with(".old"))
}
// (end of TEMPORARY folder move)

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn linux_target() -> PathBuf {
    paths::user_applications().join(APPIMAGE_NAME)
}

fn declined_marker() -> PathBuf {
    paths::config_dir().join("appimage-setup-declined")
}

/// "Run without installing" was chosen for this AppImage.
fn appimage_setup_declined(appimage: &Path) -> bool {
    std::fs::read_to_string(declined_marker()).is_ok_and(|s| s.lines().any(|l| Path::new(l) == appimage))
}

pub fn decline_appimage_setup() {
    if let Some(a) = std::env::var_os("APPIMAGE") {
        let mut s = std::fs::read_to_string(declined_marker()).unwrap_or_default();
        s.push_str(&format!("{}\n", PathBuf::from(a).display()));
        let _ = paths::write_atomic(&declined_marker(), s.as_bytes());
    }
}

/// Install the running executable. Returns the installed program.
pub fn install(opts: Options) -> Result<PathBuf, String> {
    // An older copy's tray steps aside; the new copy starts its own when it opens.
    crate::agent::send(crate::agent::Endpoint::Tray, &crate::agent::Cmd::Quit);
    #[cfg(windows)]
    {
        if opts.everyone && !win::is_elevated() {
            let mut args = vec!["--install", "--everyone"];
            if opts.desktop_shortcut {
                args.push("--desktop-shortcut");
            }
            win::run_elevated(&args)?;
            return Ok(planned_dir(opts).join("dev-launcher.exe"));
        }
        return win::install(opts);
    }
    #[cfg(target_os = "linux")]
    {
        let _ = opts;
        return linux::install();
    }
    #[allow(unreachable_code)]
    {
        let _ = opts;
        Err("the launcher installs itself on Windows and Linux; on macOS drag it to Applications".into())
    }
}

/// Remove the installed launcher (the running one, when started with `--uninstall`).
pub fn uninstall(remove_data: bool) -> Result<(), String> {
    // The tray would keep the program busy (Windows can't delete it) and start again at login.
    crate::agent::remove_all();
    #[cfg(windows)]
    {
        if win::installed().is_some_and(|(_, everyone)| everyone) && !win::is_elevated() {
            let mut args = vec!["--uninstall", "--quiet"];
            if remove_data {
                args.push("--remove-data");
            }
            return win::run_elevated(&args);
        }
        win::uninstall()?;
    }
    #[cfg(target_os = "linux")]
    linux::uninstall()?;
    if remove_data {
        for dir in [paths::config_dir(), paths::data_dir(), paths::cache_dir()] {
            paths::remove_any(&dir);
        }
    }
    Ok(())
}

/// Start the installed launcher and let this process end.
pub fn launch_installed(program: &Path) -> Result<(), String> {
    let mut cmd = std::process::Command::new(program);
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    // The new copy must not think it runs inside this AppImage.
    for var in ["APPIMAGE", "APPDIR", "ARGV0", "OWD"] {
        cmd.env_remove(var);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0000_0008 | 0x0000_0200);
    }
    cmd.spawn().map(|_| ()).map_err(|e| format!("couldn't start {} ({e})", program.display()))
}

/// Windows: the install folder recorded for one scope (`everyone`: for every user).
pub fn windows_install_for(everyone: bool) -> Option<PathBuf> {
    #[cfg(windows)]
    return win::installed_for(everyone);
    #[cfg(not(windows))]
    {
        let _ = everyone;
        None
    }
}

/// Windows: after the launcher replaced its own executable, show the new version in the
/// "Installed apps" entry of that scope.
pub fn record_version(version: &str, everyone: bool) {
    #[cfg(windows)]
    win::record_version(version, everyone);
    #[cfg(not(windows))]
    let _ = (version, everyone);
}

/// Windows: run `program` (a new setup) as administrator with `args`, and wait for it.
pub fn run_elevated_program(program: &Path, args: &[&str]) -> Result<(), String> {
    #[cfg(windows)]
    return win::run_elevated_exe(program, args);
    #[cfg(not(windows))]
    {
        let _ = (program, args);
        Err("administrator setups exist only on Windows".into())
    }
}

/// Size of the installed files, for the "Installed apps" entry.
#[cfg_attr(not(windows), allow(dead_code))]
fn size_kb(path: &Path) -> u32 {
    std::fs::metadata(path).map_or(0, |m| (m.len() / 1024) as u32)
}

#[cfg(windows)]
mod win {
    use std::path::{Path, PathBuf};

    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE};

    use super::{NAME, Options, REG_ID, old_default_dir, planned_dir, same_dir, size_kb};

    const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
    const APP_PATHS: &str = r"Software\Microsoft\Windows\CurrentVersion\App Paths\dev-launcher.exe";

    fn root(everyone: bool) -> RegKey {
        RegKey::predef(if everyone { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER })
    }

    /// (install folder, for everyone) from the "Installed apps" entry.
    pub fn installed() -> Option<(PathBuf, bool)> {
        [false, true].into_iter().find_map(|everyone| installed_for(everyone).map(|dir| (dir, everyone)))
    }

    /// The install folder recorded for this scope.
    pub fn installed_for(everyone: bool) -> Option<PathBuf> {
        let k = root(everyone).open_subkey_with_flags(format!(r"{UNINSTALL}\{REG_ID}"), KEY_READ).ok()?;
        k.get_value::<String, _>("InstallLocation").ok().map(PathBuf::from)
    }

    pub fn is_elevated() -> bool {
        // Writing under HKLM works only for an elevated process.
        RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(r"Software", KEY_WRITE).is_ok()
    }

    /// Run this executable again as administrator (UAC) with `args`, and wait for it.
    pub fn run_elevated(args: &[&str]) -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        run_elevated_exe(&exe, args)
    }

    /// Run `exe` as administrator (UAC) with `args`, and wait for it.
    pub fn run_elevated_exe(exe: &Path, args: &[&str]) -> Result<(), String> {
        match crate::winshell::run_as_admin(exe, args)? {
            0 => Ok(()),
            1223 => Err("administrator permission was refused".into()),
            code => Err(format!("the elevated setup failed (exit {code})")),
        }
    }

    /// Keep the "Installed apps" entry's version current after an in-place update.
    pub fn record_version(version: &str, everyone: bool) {
        if installed_for(everyone).is_some()
            && let Ok(k) = root(everyone).open_subkey_with_flags(format!(r"{UNINSTALL}\{REG_ID}"), KEY_WRITE)
        {
            let _ = k.set_value("DisplayVersion", &version.to_string());
        }
    }

    fn start_menu(everyone: bool) -> Option<PathBuf> {
        let base = if everyone { std::env::var_os("ProgramData").map(PathBuf::from) } else { dirs::data_dir() };
        base.map(|b| b.join(r"Microsoft\Windows\Start Menu\Programs"))
    }

    fn desktop(everyone: bool) -> Option<PathBuf> {
        if everyone { std::env::var_os("PUBLIC").map(|p| PathBuf::from(p).join("Desktop")) } else { dirs::desktop_dir() }
    }

    fn shortcut(lnk: &Path, exe: &Path) -> Result<(), String> {
        crate::winshell::shortcut(lnk, exe, "Install, update and open the DraftCraft apps")
    }

    pub fn install(opts: Options) -> Result<PathBuf, String> {
        let me = std::env::current_exe().map_err(|e| e.to_string())?;
        install_from(&me, opts)
    }

    /// Install the launcher executable `me` (this one, or a newly downloaded one).
    pub fn install_from(me: &Path, opts: Options) -> Result<PathBuf, String> {
        // TEMPORARY folder move (added 2027-01-01): remove after a few releases.
        let old = old_default_dir(opts.everyone);
        let moving = installed_for(opts.everyone).is_some_and(|d| same_dir(&d, &old));
        let dir = planned_dir(opts);
        std::fs::create_dir_all(&dir).map_err(|e| format!("couldn't create {} ({e})", dir.display()))?;
        let exe = dir.join("dev-launcher.exe");
        if me.canonicalize().ok() != exe.canonicalize().ok() {
            // A running launcher keeps its file locked, but it can be renamed away.
            if exe.exists() {
                let old = dir.join("dev-launcher.exe.old");
                let _ = std::fs::remove_file(&old);
                std::fs::rename(&exe, &old).map_err(|e| format!("couldn't replace the installed launcher ({e})"))?;
            }
            let staged = dir.join("dev-launcher.exe.new");
            std::fs::copy(me, &staged).map_err(|e| format!("couldn't copy the launcher ({e})"))?;
            std::fs::rename(&staged, &exe).map_err(|e| format!("couldn't put the launcher in place ({e})"))?;
        }
        // Every Windows app is in the Start menu.
        let menu = start_menu(opts.everyone).ok_or("couldn't find the Start menu folder")?;
        shortcut(&menu.join(format!("{NAME}.lnk")), &exe)?;
        // A desktop shortcut asked for, or one there already (it follows the program).
        if let Some(d) = desktop(opts.everyone) {
            let lnk = d.join(format!("{NAME}.lnk"));
            if (opts.desktop_shortcut || lnk.exists())
                && let Err(e) = shortcut(&lnk, &exe)
            {
                log::warn!("no desktop shortcut: {e}");
            }
        }
        let root = root(opts.everyone);
        let (key, _) = root.create_subkey(format!(r"{UNINSTALL}\{REG_ID}")).map_err(|e| format!("couldn't register the launcher ({e})"))?;
        let exe_s = exe.display().to_string();
        let set = |name: &str, value: &str| key.set_value(name, &value.to_string()).map_err(|e| e.to_string());
        set("DisplayName", NAME)?;
        set("DisplayVersion", env!("CARGO_PKG_VERSION"))?;
        set("Publisher", "DraftCraft Engineering Ventures")?;
        set("DisplayIcon", &format!("{exe_s},0"))?;
        set("InstallLocation", &dir.display().to_string())?;
        set("UninstallString", &format!("\"{exe_s}\" --uninstall"))?;
        set("QuietUninstallString", &format!("\"{exe_s}\" --uninstall --quiet"))?;
        set("URLInfoAbout", crate::catalog::WEBSITE)?;
        let _ = key.set_value("NoModify", &1u32);
        let _ = key.set_value("NoRepair", &1u32);
        let _ = key.set_value("EstimatedSize", &size_kb(&exe));
        if let Ok((paths, _)) = root.create_subkey(APP_PATHS) {
            let _ = paths.set_value("", &exe_s);
        }
        if moving && !same_dir(&dir, &old) {
            log::info!("setup: moved from {} to {}", old.display(), dir.display());
            // For everyone, only this elevated setup may delete in Program Files: a hidden shell
            // does it once the old copy has exited. One user's new copy does it itself
            // (`remove_old_default_dir`).
            if opts.everyone {
                remove_dir_later(&old);
            }
        }
        Ok(exe)
    }

    /// TEMPORARY folder move (added 2027-01-01): remove after a few releases.
    /// Delete the launcher's files in `old`, then `old` itself if that left it empty, retrying
    /// for about ten minutes while the old copy still runs.
    fn remove_dir_later(old: &Path) {
        use std::os::windows::process::CommandExt;
        let d = old.display();
        // cmd expands `%...%` and `^` even inside quotes: such a path could point elsewhere.
        if d.to_string().contains(['%', '^']) {
            log::warn!("setup: not removing {d} (its path has % or ^); delete it by hand");
            return;
        }
        let script = format!(
            "for /l %i in (1,1,200) do @(ping 127.0.0.1 -n 4 >nul & del /f /q \"{d}\\dev-launcher.exe\" \"{d}\\dev-launcher.exe*.old\" \"{d}\\dev-launcher.exe.new\" \"{d}\\.dev-launcher-update.exe\" 2>nul & rmdir \"{d}\" 2>nul & if not exist \"{d}\" exit /b 0)"
        );
        let spawned = std::process::Command::new("cmd").arg("/c").raw_arg(script).current_dir(std::env::temp_dir()).creation_flags(0x0800_0000).spawn();
        if let Err(e) = spawned {
            log::warn!("setup: couldn't schedule removing {} ({e})", old.display());
        }
    }

    pub fn uninstall() -> Result<(), String> {
        let Some((dir, everyone)) = installed() else { return Err("D.E.V. Launcher isn't installed".into()) };
        for base in [start_menu(everyone), desktop(everyone)].into_iter().flatten() {
            let _ = std::fs::remove_file(base.join(format!("{NAME}.lnk")));
        }
        let root = root(everyone);
        let _ = root.delete_subkey_all(format!(r"{UNINSTALL}\{REG_ID}"));
        let _ = root.delete_subkey_all(APP_PATHS);
        // The running executable can't delete itself: a hidden shell removes the folder once it exits.
        let me = std::env::current_exe().ok();
        if me.as_ref().is_some_and(|m| m.starts_with(&dir)) {
            let script = format!("ping 127.0.0.1 -n 3 > nul & rmdir /s /q \"{}\"", dir.display());
            use std::os::windows::process::CommandExt;
            std::process::Command::new("cmd")
                .args(["/c", &script])
                .current_dir(std::env::temp_dir())
                .creation_flags(0x0800_0000)
                .spawn()
                .map_err(|e| e.to_string())?;
        } else {
            crate::paths::remove_any(&dir);
        }
        Ok(())
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::path::PathBuf;

    use super::linux_target;
    use crate::{assets, install, paths};

    fn entry() -> PathBuf {
        paths::linux_desktop_entries().join("dev-launcher.desktop")
    }

    fn icon() -> PathBuf {
        dirs::data_dir().unwrap_or_default().join("icons/hicolor/256x256/apps/dev-launcher.png")
    }

    fn bin_link() -> PathBuf {
        dirs::home_dir().unwrap_or_default().join(".local/bin/dev-launcher")
    }

    pub fn install() -> Result<PathBuf, String> {
        let source = std::env::var_os("APPIMAGE").map(PathBuf::from).ok_or("this copy isn't an AppImage")?;
        let target = linux_target();
        if source != target {
            install::install_appimage(&source, &target)?;
        }
        let _ = paths::write_atomic(&icon(), assets::APP_ICON_256);
        let exec = target.display().to_string().replace('"', "\\\"");
        let desktop = format!(
            "[Desktop Entry]\nType=Application\nName=D.E.V. Launcher\nComment=Install, update and open the DraftCraft Engineering Ventures apps\nComment[it]=Installa, aggiorna e apri le app di DraftCraft Engineering Ventures\nExec=\"{exec}\"\nIcon=dev-launcher\nTerminal=false\nCategories=Utility;Development;\nStartupWMClass=dev.skryx.devlauncher\nActions=Uninstall;\n\n[Desktop Action Uninstall]\nName=Uninstall D.E.V. Launcher\nName[it]=Disinstalla D.E.V. Launcher\nExec=\"{exec}\" --uninstall\n"
        );
        paths::write_atomic(&entry(), desktop.as_bytes()).map_err(|e| format!("couldn't add the menu entry ({e})"))?;
        let link = bin_link();
        if let Some(dir) = link.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::remove_file(&link);
        let _ = std::os::unix::fs::symlink(&target, &link);
        let _ = std::process::Command::new("update-desktop-database").arg(paths::linux_desktop_entries()).output();
        // The source in Downloads stays; it's the user's file.
        Ok(target)
    }

    pub fn uninstall() -> Result<(), String> {
        let target = linux_target();
        if std::fs::read_link(bin_link()).is_ok_and(|t| t == target) {
            let _ = std::fs::remove_file(bin_link());
        }
        let _ = std::fs::remove_file(entry());
        let _ = std::fs::remove_file(icon());
        let _ = std::process::Command::new("update-desktop-database").arg(paths::linux_desktop_entries()).output();
        // Deleting the running AppImage file is fine on Linux.
        match std::fs::remove_file(&target) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("couldn't remove {} ({e})", target.display())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Both scopes, as Windows spells them.
    const SCOPES: [(&str, &str); 2] = [
        (r"C:\Users\u\AppData\Local\Programs\DEV\Launcher", r"C:\Users\u\AppData\Local\Programs\D.E.V. Launcher"),
        (r"C:\Program Files\DEV\Launcher", r"C:\Program Files\D.E.V. Launcher"),
    ];

    #[test]
    fn old_default_moves_to_the_new_one() {
        for (new, old) in SCOPES {
            let (new, old) = (Path::new(new), Path::new(old));
            assert_eq!(choose_dir(Some(old), new, old), new);
            // However Windows wrote it down.
            let upper = PathBuf::from(old.to_string_lossy().to_uppercase() + "\\");
            assert_eq!(choose_dir(Some(&upper), new, old), new);
        }
    }

    #[test]
    fn a_chosen_folder_stays() {
        for (new, old) in SCOPES {
            let (new, old) = (Path::new(new), Path::new(old));
            for custom in [r"D:\Tools\D.E.V. Launcher", r"C:\Program Files\D.E.V. Launcher Beta", r"C:\Users\u\AppData\Local\Programs\D.E.V. Launcher\sub"] {
                assert_eq!(choose_dir(Some(Path::new(custom)), new, old), Path::new(custom));
            }
        }
    }

    #[test]
    fn the_new_folder_stays_and_nothing_recorded_gets_it() {
        for (new, old) in SCOPES {
            let (new, old) = (Path::new(new), Path::new(old));
            assert_eq!(choose_dir(Some(new), new, old), new);
            assert_eq!(choose_dir(None, new, old), new);
        }
    }

    #[test]
    fn the_other_scopes_old_default_is_a_chosen_folder() {
        let (new_user, old_user) = (Path::new(SCOPES[0].0), Path::new(SCOPES[0].1));
        let old_machine = Path::new(SCOPES[1].1);
        assert_eq!(choose_dir(Some(old_machine), new_user, old_user), old_machine);
    }

    #[test]
    fn only_the_launchers_files_are_removed() {
        for name in
            ["dev-launcher.exe", "DEV-LAUNCHER.EXE", "dev-launcher.exe.old", "dev-launcher.exe.1234.old", "dev-launcher.exe.new", ".dev-launcher-update.exe"]
        {
            assert!(owned_file(name), "{name}");
        }
        for name in ["notes.txt", "dev-launcher.exe.bak", "other.exe", "settings.toml"] {
            assert!(!owned_file(name), "{name}");
        }
    }

    #[test]
    #[cfg(windows)]
    fn the_new_folder_is_in_the_suite_folder() {
        for everyone in [false, true] {
            let opts = Options { everyone, desktop_shortcut: false };
            let dir = target_dir(opts);
            assert!(dir.ends_with(r"DEV\Launcher"), "{}", dir.display());
            assert!(!same_dir(&dir, &old_default_dir(everyone)));
            assert!(old_default_dir(everyone).ends_with(NAME));
        }
    }
}
