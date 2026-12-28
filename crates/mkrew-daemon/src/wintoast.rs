//! Windows toasts (ADR 0079): shown through WinRT with `activationType="protocol"`, so a click
//! on the banner, or later in the Notification Center, opens the notice's `mkrew://` link
//! even after this process forgot the toast. They show under Mkrew's own name and icon
//! ([`register_app`], ADR 0144).

use mkrew_core::link::{pr_link, session_link};
use mkrew_protocol::SessionState;
use windows::Data::Xml::Dom::XmlDocument;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use windows::core::HSTRING;

use std::io;
use std::path::{Path, PathBuf};

use crate::notify::Notice;

/// Mkrew's app id: Windows takes the toast header's name and icon from [`APP_KEY`].
const APP_ID: &str = "Mkrew";
const APP_KEY: &str = r"Software\Classes\AppUserModelId\Mkrew";
/// The pictures of a toast, written to [`pictures_dir`]: Windows reads them from files.
const APP_PICTURE: &str = "mkrew.png";
const NEEDS_INPUT_PICTURE: &str = "needs-input.png";
const DONE_PICTURE: &str = "done.png";
const PICTURES: [(&str, &[u8]); 3] = [
    (APP_PICTURE, include_bytes!("../resources/toast/mkrew.png")),
    (
        NEEDS_INPUT_PICTURE,
        include_bytes!("../resources/toast/needs-input.png"),
    ),
    (DONE_PICTURE, include_bytes!("../resources/toast/done.png")),
];
/// Where `mkrew://` is registered for the user.
const CLASSES_KEY: &str = r"Software\Classes\mkrew";

/// The toast for `notice`: title, body, the OS default sound or silence, the picture of the
/// session's state from `pictures`, and, when it is about pull requests or a session, the link
/// that a click or its Open button opens.
fn toast_xml(notice: &Notice, pictures: Option<&Path>) -> String {
    let audio = if notice.sound {
        r#"<audio src="ms-winsoundevent:Notification.Default"/>"#
    } else {
        r#"<audio silent="true"/>"#
    };
    let link = match &notice.pr {
        Some(pr) => Some(pr_link(pr)),
        None => notice
            .session_id
            .map(|id| session_link(id, notice.project_id, notice.machine.as_deref())),
    };
    let (launch, actions) = link.map_or_else(Default::default, |link| {
        let link = escape(&link);
        (
            format!(r#" activationType="protocol" launch="{link}""#),
            format!(
                r#"<actions><action content="Open" activationType="protocol" arguments="{link}"/></actions>"#
            ),
        )
    });
    let picture = match notice.state {
        Some(SessionState::NeedsInput) => Some(NEEDS_INPUT_PICTURE),
        Some(SessionState::Done) => Some(DONE_PICTURE),
        _ => None,
    };
    let image = pictures
        .zip(picture)
        .map_or_else(String::new, |(dir, name)| {
            let path = escape(&dir.join(name).display().to_string());
            format!(r#"<image placement="appLogoOverride" src="file:///{path}"/>"#)
        });
    format!(
        r#"<toast{launch}><visual><binding template="ToastGeneric"><text>{}</text><text>{}</text>{image}</binding></visual>{actions}{audio}</toast>"#,
        escape(&notice.title),
        escape(&notice.body),
    )
}

/// Shows `notice`; returns once Windows has it (nothing waits for a click).
pub(crate) fn show(notice: &Notice) -> windows::core::Result<()> {
    let doc = XmlDocument::new()?;
    doc.LoadXml(&HSTRING::from(toast_xml(notice, pictures_dir().as_deref())))?;
    let toast = ToastNotification::CreateToastNotification(&doc)?;
    // A session's newer toast takes the place of its older one in the Notification Center.
    if let Some(id) = notice.session_id {
        toast.SetTag(&HSTRING::from(id.to_string()))?;
    }
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?.Show(&toast)
}

/// `%LOCALAPPDATA%\mkrew\toast`: one folder for every daemon of the user, so a test or dev
/// daemon with its own data dir never leaves [`APP_KEY`] pointing into a deleted folder.
fn pictures_dir() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty())?;
    Some(PathBuf::from(local).join("mkrew").join("toast"))
}

/// When the OS notifier starts: writes the pictures and names the app for Windows. Without the
/// pictures toasts still show, only plainer.
pub(crate) fn register_app() {
    let pictures = pictures_dir();
    if let Some(dir) = &pictures
        && let Err(e) = write_pictures(dir)
    {
        tracing::warn!(dir = %dir.display(), "writing the notification pictures failed: {e}");
    }
    let icon = pictures.map(|dir| dir.join(APP_PICTURE));
    if let Err(e) = name_app(APP_KEY, icon.as_deref()) {
        tracing::warn!("registering Mkrew for notifications failed: {e}");
    }
}

/// Writes each of [`PICTURES`] that is missing or differs from this build's.
fn write_pictures(dir: &Path) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    for (name, bytes) in PICTURES {
        let path = dir.join(name);
        if std::fs::read(&path).ok().as_deref() != Some(bytes) {
            std::fs::write(&path, bytes)?;
        }
    }
    Ok(())
}

/// The name and icon of the toast header, under `HKCU\<key>`.
fn name_app(key: &str, icon: Option<&Path>) -> io::Result<()> {
    set(key, Some("DisplayName"), "Mkrew")?;
    match icon {
        Some(icon) => set(key, Some("IconUri"), &icon.display().to_string()),
        None => Ok(()),
    }
}

/// XML text / attribute escaping.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

/// At daemon start (OS notifier on): points `mkrew://` at the UI next to this daemon.
pub(crate) fn register_link_handler() {
    use mkrew_core::paths::{ENV_SOCKET, Paths};
    let var = |key: &str| std::env::var(key).ok().filter(|v| !v.is_empty());
    // The user's default pipe: the paths as they would be without `MKREW_SOCKET`.
    let Ok(default) = Paths::resolve(|key| (key != ENV_SOCKET).then(|| var(key)).flatten()) else {
        return;
    };
    let socket_override = on_another_pipe(var(ENV_SOCKET).as_deref(), &default.socket);
    let Some(ui) = std::env::current_exe()
        .ok()
        .and_then(|exe| link_target(&exe, socket_override))
    else {
        return;
    };
    match register(CLASSES_KEY, &ui) {
        Ok(()) => tracing::info!(ui = %ui.display(), "mkrew:// links open the UI"),
        Err(e) => tracing::warn!("registering mkrew:// failed, toast clicks do nothing: {e}"),
    }
}

/// `mkrew.exe` next to `daemon_exe` when this daemon owns the link: the user's own daemon on
/// the default pipe (tests and dev daemons on another pipe never take it), with
/// the UI beside it.
fn link_target(daemon_exe: &Path, socket_override: bool) -> Option<PathBuf> {
    if socket_override {
        return None;
    }
    let ui = daemon_exe.parent()?.join("mkrew.exe");
    ui.is_file().then_some(ui)
}

/// Whether `socket` (`MKREW_SOCKET`, if set) is another pipe than the user's `default` one.
/// The UI sets `MKREW_SOCKET` to the default pipe when it starts the daemon, so being set is
/// not enough.
fn on_another_pipe(socket: Option<&str>, default: &str) -> bool {
    socket.is_some_and(|socket| !socket.eq_ignore_ascii_case(default))
}

/// The handler command line: both parts quoted (install paths may hold spaces).
fn open_command(ui: &Path) -> String {
    format!("\"{}\" \"%1\"", ui.display())
}

/// Writes the `mkrew://` handler under `HKCU\<key>`.
fn register(key: &str, ui: &Path) -> io::Result<()> {
    set(key, None, "URL:Mkrew")?;
    set(key, Some("URL Protocol"), "")?;
    set(
        &format!(r"{key}\shell\open\command"),
        None,
        &open_command(ui),
    )
}

/// One `REG_SZ` value under `HKCU\<key>` (created if missing); `None` = the key's default.
#[allow(unsafe_code)]
fn set(key: &str, name: Option<&str>, value: &str) -> io::Result<()> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain(std::iter::once(0)).collect() };
    let (key, name, value) = (wide(key), name.map(wide), wide(value));
    let bytes = u32::try_from(value.len() * 2).map_err(io::Error::other)?;
    // SAFETY: every pointer is a NUL-terminated UTF-16 buffer alive for the call; `bytes` is
    // `value`'s size including its NUL.
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ref().map_or(std::ptr::null(), |n| n.as_ptr()),
            REG_SZ,
            value.as_ptr().cast(),
            bytes,
        )
    };
    if status == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status as i32))
    }
}

#[cfg(test)]
mod tests {
    use mkrew_core::link::PrLink;
    use ulid::Ulid;

    use super::*;

    fn notice(title: &str, sound: bool) -> Notice {
        Notice {
            session_id: Some(Ulid::new()),
            project_id: Ulid::new(),
            title: title.into(),
            body: "Needs input".into(),
            sound,
            machine: None,
            pr: None,
            state: Some(SessionState::NeedsInput),
        }
    }

    #[test]
    fn a_toast_shows_the_picture_of_its_state() {
        let dir = Path::new(r"C:\Users\Jane & Co\mkrew\toast");
        let mut about = notice("a", true);
        let xml = toast_xml(&about, Some(dir));
        assert!(
            xml.contains(r"file:///C:\Users\Jane &amp; Co\mkrew\toast\needs-input.png"),
            "{xml}"
        );
        XmlDocument::new()
            .unwrap()
            .LoadXml(&HSTRING::from(&xml))
            .unwrap();
        about.state = Some(SessionState::Done);
        assert!(toast_xml(&about, Some(dir)).contains(r"\done.png"));
        about.state = None;
        assert!(!toast_xml(&about, Some(dir)).contains("<image"));
    }

    #[test]
    fn changed_pictures_are_written_again() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path().join("toast");
        write_pictures(&dir).unwrap();
        std::fs::write(dir.join(DONE_PICTURE), b"older").unwrap();
        write_pictures(&dir).unwrap();
        for (name, bytes) in PICTURES {
            assert_eq!(std::fs::read(dir.join(name)).unwrap(), bytes, "{name}");
        }
    }

    /// Writes only under a throwaway `HKCU\Software\MkrewTestApp-<pid>`, deleted before asserting.
    #[test]
    fn the_app_gets_its_name_and_icon() {
        let key = format!(r"Software\MkrewTestApp-{}", std::process::id());
        let icon = r"C:\Users\Jane\AppData\Local\mkrew\toast\mkrew.png";
        let written = name_app(&key, Some(Path::new(icon)));
        let read = (get(&key, Some("DisplayName")), get(&key, Some("IconUri")));
        delete_tree(&key);
        written.unwrap();
        assert_eq!(read, (Some("Mkrew".into()), Some(icon.into())));
    }

    #[test]
    fn a_click_opens_the_session_link() {
        let notice = notice("repo · claude", true);
        let xml = toast_xml(&notice, None);
        let launch = format!(
            r#"activationType="protocol" launch="{}""#,
            session_link(notice.session_id.unwrap(), notice.project_id, None)
        );
        assert!(xml.contains(&launch), "{xml}");
        assert!(
            xml.contains(r#"<action content="Open" activationType="protocol" arguments="mkrew://"#),
            "{xml}"
        );
        assert!(
            xml.contains("<text>repo · claude</text><text>Needs input</text>"),
            "{xml}"
        );
    }

    #[test]
    fn a_toast_without_a_session_has_no_link() {
        let mut failed = notice("⏰ nightly", true);
        failed.session_id = None;
        let xml = toast_xml(&failed, None);
        assert!(xml.starts_with("<toast><visual>"), "{xml}");
        assert!(!xml.contains("<action"), "{xml}");
    }

    /// A machine window's toast names its machine, so the click opens that machine's window.
    #[test]
    fn a_machine_toast_links_to_its_machine() {
        let mut remote = notice("repo · claude", true);
        remote.machine = Some("Home PC".into());
        let xml = toast_xml(&remote, None);
        assert!(xml.contains("&amp;machine=Home%20PC"), "{xml}");
        let launch = session_link(
            remote.session_id.unwrap(),
            remote.project_id,
            Some("Home PC"),
        );
        assert!(xml.contains(&escape(&launch)), "{xml}");
        assert!(
            !toast_xml(&notice("a", true), None).contains("machine="),
            "a notice without a machine keeps today's link"
        );
    }

    #[test]
    fn a_pr_toast_opens_the_pr_link() {
        let mut about = notice("#12 a <b> & \"c\"", true);
        about.session_id = None;
        about.pr = Some(PrLink {
            project: about.project_id,
            pr: None,
            thread: None,
        });
        let xml = toast_xml(&about, None);
        let launch = format!(
            r#"activationType="protocol" launch="{}""#,
            pr_link(about.pr.as_ref().unwrap())
        );
        assert!(xml.contains(&launch), "{xml}");
        assert!(xml.contains("#12 a &lt;b&gt; &amp; &quot;c&quot;"), "{xml}");
    }

    #[test]
    fn sound_follows_the_notice() {
        assert!(
            toast_xml(&notice("a", true), None)
                .contains(r#"<audio src="ms-winsoundevent:Notification.Default"/>"#)
        );
        assert!(toast_xml(&notice("a", false), None).contains(r#"<audio silent="true"/>"#));
    }

    /// A name may hold any character; Windows must still parse the toast.
    #[test]
    fn markup_in_names_is_escaped_and_parses() {
        let xml = toast_xml(&notice(r#"a & <b> "c" 'd'"#, false), None);
        assert!(
            xml.contains("<text>a &amp; &lt;b&gt; &quot;c&quot; &apos;d&apos;</text>"),
            "{xml}"
        );
        let doc = XmlDocument::new().unwrap();
        doc.LoadXml(&HSTRING::from(xml)).unwrap();
    }

    /// The daemon the UI starts gets `MKREW_SOCKET` = the default pipe: still the user's own.
    #[test]
    fn only_a_pipe_other_than_the_default_is_an_override() {
        let default = r"\\.\pipe\mkrew-Jane";
        assert!(!on_another_pipe(None, default));
        assert!(!on_another_pipe(Some(default), default));
        assert!(!on_another_pipe(Some(r"\\.\PIPE\MKREW-JANE"), default));
        assert!(on_another_pipe(Some(r"\\.\pipe\mkrew-test-1"), default));
    }

    #[test]
    fn only_the_default_pipe_daemon_with_the_ui_beside_it_owns_the_link() {
        let dir = tempfile::tempdir().unwrap();
        let daemon = dir.path().join("mkrew-daemon.exe");
        assert_eq!(link_target(&daemon, false), None, "no mkrew.exe yet");
        let ui = dir.path().join("mkrew.exe");
        std::fs::write(&ui, b"").unwrap();
        assert_eq!(link_target(&daemon, false), Some(ui));
        assert_eq!(link_target(&daemon, true), None, "own MKREW_SOCKET");
    }

    #[test]
    fn the_command_quotes_the_exe_and_the_link() {
        assert_eq!(
            open_command(Path::new(r"C:\Program Files\Mkrew\bin\mkrew.exe")),
            r#""C:\Program Files\Mkrew\bin\mkrew.exe" "%1""#
        );
    }

    /// Writes only under a throwaway `HKCU\Software\MkrewTest-<pid>`, deleted before asserting.
    #[test]
    fn the_handler_is_written_under_the_key() {
        let key = format!(r"Software\MkrewTest-{}", std::process::id());
        let ui = Path::new(r"C:\Program Files\Mkrew\bin\mkrew.exe");
        let written = register(&key, ui);
        let read = (
            get(&key, None),
            get(&key, Some("URL Protocol")),
            get(&format!(r"{key}\shell\open\command"), None),
        );
        delete_tree(&key);
        written.unwrap();
        assert_eq!(
            read,
            (
                Some("URL:Mkrew".into()),
                Some(String::new()),
                Some(open_command(ui))
            )
        );
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    #[allow(unsafe_code)]
    fn get(key: &str, name: Option<&str>) -> Option<String> {
        use windows_sys::Win32::System::Registry::{
            HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW,
        };
        let (key, name) = (wide(key), name.map(wide));
        let mut buf = [0u16; 512];
        let mut len = (buf.len() * 2) as u32;
        // SAFETY: NUL-terminated buffers alive for the call; `len` is `buf`'s size in bytes.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ref().map_or(std::ptr::null(), |n| n.as_ptr()),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut len,
            )
        };
        (status == 0)
            .then(|| String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)]))
    }

    #[allow(unsafe_code)]
    fn delete_tree(key: &str) {
        use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteTreeW};
        let key = wide(key);
        // SAFETY: NUL-terminated buffer alive for the call.
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, key.as_ptr()) };
    }
}
