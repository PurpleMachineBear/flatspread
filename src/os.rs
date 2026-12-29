//! What differs between macOS and Linux: the window, the file manager and access to USB.

#[cfg(target_os = "macos")]
pub use mac::*;
#[cfg(not(target_os = "macos"))]
pub use other::*;

/// Moves a file or folder as the freedesktop.org trash specification says, so that file managers
/// show it and can put it back. They find it by its place below `top`.
#[cfg(any(test, not(target_os = "macos")))]
fn to_trash(p: &std::path::Path, trash: &std::path::Path, top: &std::path::Path) -> std::io::Result<()> {
    use std::fs;
    use std::io::Write;
    let p = std::path::absolute(p)?;
    let (files, info) = (trash.join("files"), trash.join("info"));
    fs::create_dir_all(&files)?;
    fs::create_dir_all(&info)?;
    let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let from = if top.parent().is_some() { p.strip_prefix(top).unwrap_or(&p) } else { &p };
    let at = crate::sys::percent(from.as_os_str().as_encoded_bytes());
    for n in 1.. {
        let name = if n == 1 { name.clone() } else { format!("{name} {n}") };
        let note = info.join(format!("{name}.trashinfo"));
        match fs::File::options().write(true).create_new(true).open(&note) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            f => write!(f?, "[Trash Info]\nPath={at}\nDeletionDate={}\n", &crate::sys::now().rfc3339()[..19])?,
        }
        return fs::rename(&p, files.join(&name)).inspect_err(|_| drop(fs::remove_file(&note)));
    }
    unreachable!()
}

/// The trash of the disk a file lies on, and where that disk begins.
#[cfg(any(test, not(target_os = "macos")))]
fn trash_beside(p: &std::path::Path) -> std::io::Result<(std::path::PathBuf, std::path::PathBuf)> {
    use std::os::unix::fs::MetadataExt;
    extern "C" {
        fn getuid() -> u32;
    }
    let (p, me) = (std::path::absolute(p)?, unsafe { getuid() });
    let disk = std::fs::symlink_metadata(&p)?.dev();
    let top = p.ancestors().skip(1).take_while(|a| a.metadata().is_ok_and(|m| m.dev() == disk)).last().unwrap_or(&p).to_path_buf();
    // One for everybody, if it was set up safely, or one's own.
    let all = top.join(".Trash");
    let safe = std::fs::symlink_metadata(&all).is_ok_and(|m| m.is_dir() && m.mode() & 0o1000 != 0);
    Ok((if safe { all.join(me.to_string()) } else { top.join(format!(".Trash-{me}")) }, top))
}

#[test]
fn the_trash_keeps_what_it_is_given() {
    use std::fs;
    let d = std::env::temp_dir().join(format!("flatspread-trash-{}", crate::sys::random_hex(8)));
    let (book, trash) = (d.join("a b%"), d.join("Trash"));
    for n in ["a b%", "a b% 2"] {
        fs::create_dir_all(&book).unwrap();
        fs::write(book.join("x"), b"1").unwrap();
        to_trash(&book, &trash, "/".as_ref()).unwrap();
        assert!(!book.exists() && trash.join("files").join(n).join("x").exists());
        let note = fs::read_to_string(trash.join("info").join(format!("{n}.trashinfo"))).unwrap();
        assert!(note.starts_with("[Trash Info]\nPath=/") && note.contains("/a%20b%25\nDeletionDate=20"), "{note}");
    }
    assert!(to_trash(&book, &trash, "/".as_ref()).is_err());
    assert_eq!(fs::read_dir(trash.join("info")).unwrap().count(), 2);
    // On another disk the place is told from where that disk begins.
    fs::create_dir_all(&book).unwrap();
    to_trash(&book, &trash, &d).unwrap();
    assert!(fs::read_to_string(trash.join("info/a b% 3.trashinfo")).unwrap().contains("\nPath=a%20b%25\n"));
    let (own, top) = trash_beside(&trash).unwrap();
    assert!(own.starts_with(&top) && d.starts_with(&top) && own.to_string_lossy().contains(".Trash"));
    fs::remove_dir_all(&d).unwrap();
}

#[cfg(target_os = "macos")]
mod mac {
    use crate::app::msg;
    use crate::device::{bridge, usb, Source};
    use crate::lang::say;
    use crate::sys::command;
    use std::fs;
    use std::os::unix::fs::DirBuilderExt;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::Path;
    use std::process::Command;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    #[cfg(not(test))] // the object file is linked into the app only
    mod cocoa {
        use crate::lang::{now, say};
        use std::ffi::{c_char, CStr, CString};
        extern "C" {
            fn runWindow(url: *const c_char, texts: *const *const c_char, quit: extern "C" fn(), stake: extern "C" fn() -> *mut c_char);
            fn systemLanguages() -> *const c_char;
            fn useLanguage(l: *const c_char);
            fn showAlert(text: *const c_char);
            fn moveToTrash(path: *const c_char) -> *const c_char;
            fn chooseFolder(from: *const c_char, ok: *const c_char) -> *const c_char;
        }
        pub fn trash(p: &std::path::Path) -> Result<(), String> {
            let p = CString::new(p.as_os_str().as_encoded_bytes()).map_err(|e| e.to_string())?;
            let e = unsafe { moveToTrash(p.as_ptr()) };
            if e.is_null() { Ok(()) } else { Err(unsafe { CStr::from_ptr(e) }.to_string_lossy().into_owned()) }
        }
        /// Waits until somebody has chosen a folder in the window, or thought better of it.
        pub fn folder(from: &std::path::Path) -> Option<std::path::PathBuf> {
            use std::os::unix::ffi::OsStrExt;
            let (from, ok) = (CString::new(from.as_os_str().as_bytes()).ok()?, CString::new(say(["Choose", "選擇", "选取"])).ok()?);
            let to = unsafe { chooseFolder(from.as_ptr(), ok.as_ptr()) };
            (!to.is_null()).then(|| std::ffi::OsStr::from_bytes(unsafe { CStr::from_ptr(to) }.to_bytes()).into())
        }
        static QUIT: std::sync::OnceLock<Box<dyn Fn() + Send + Sync>> = std::sync::OnceLock::new();
        extern "C" fn quit() {
            if let Some(f) = QUIT.get() {
                f();
            }
        }
        static STAKE: std::sync::OnceLock<Box<dyn Fn() -> Option<String> + Send + Sync>> = std::sync::OnceLock::new();
        /// The text is kept for good, as it is asked for once or twice at most.
        extern "C" fn stake() -> *mut c_char {
            STAKE.get().and_then(|f| CString::new(f()?).ok()).map_or(std::ptr::null_mut(), CString::into_raw)
        }
        pub fn window(app: &std::sync::Arc<crate::app::api::App>) {
            let (a, b) = (app.clone(), app.clone());
            let _ = QUIT.set(Box::new(move || a.quit()));
            let _ = STAKE.set(Box::new(move || b.at_stake()));
            let u = CString::new(app.url()).unwrap_or_default();
            let menu = [
                ["Hide Flatspread", "隱藏 Flatspread", "隐藏 Flatspread"],
                ["Quit Flatspread", "結束 Flatspread", "退出 Flatspread"],
                ["Edit", "編輯", "编辑"],
                ["Undo", "還原", "撤销"],
                ["Redo", "重做", "重做"],
                ["Cut", "剪下", "剪切"],
                ["Copy", "拷貝", "拷贝"],
                ["Paste", "貼上", "粘贴"],
                ["Select All", "全選", "全选"],
                ["View", "顯示方式", "显示"],
                ["Actual Size", "實際大小", "实际大小"],
                ["Zoom In", "放大", "放大"],
                ["Zoom Out", "縮小", "缩小"],
                ["Window", "視窗", "窗口"],
                ["Minimize", "縮到最小", "最小化"],
                ["Close", "關閉", "关闭"],
                ["Go Back", "返回", "返回"],
                ["Quit Anyway", "仍要結束", "仍要退出"],
                ["Settings…", "設定…", "设置…"],
                ["File", "檔案", "文件"],
                ["New Book…", "新增書本…", "新建书本…"],
                ["Import Photos…", "匯入照片…", "导入照片…"],
                ["Export…", "匯出…", "导出…"],
            ]
            .map(|t| CString::new(say(t)).unwrap_or_default());
            let l = CString::new(now()).unwrap_or_default();
            unsafe { useLanguage(l.as_ptr()) }
            unsafe { runWindow(u.as_ptr(), menu.each_ref().map(|t| t.as_ptr()).as_ptr(), quit, stake) }
        }
        pub fn languages() -> Vec<String> {
            let l = unsafe { CStr::from_ptr(systemLanguages()) };
            l.to_string_lossy().split(',').map(String::from).collect()
        }
        pub fn alert(m: &str) {
            let m = CString::new(m).unwrap_or_default();
            unsafe { showAlert(m.as_ptr()) }
        }
    }
    #[cfg(test)]
    mod cocoa {
        pub fn window(_: &std::sync::Arc<crate::app::api::App>) {}
        pub fn alert(_: &str) {}
        pub fn trash(_: &std::path::Path) -> Result<(), String> {
            Ok(())
        }
        pub fn folder(_: &std::path::Path) -> Option<std::path::PathBuf> {
            None
        }
        pub fn languages() -> Vec<String> {
            Vec::new()
        }
    }

    /// What the user reads, best first.
    pub use cocoa::languages;
    /// Shows the app until it is quit, and then ends the program. Must run on the main thread.
    pub use cocoa::window;
    pub fn alert(m: &str) {
        cocoa::alert(if m == msg::IN_USE { say(["Flatspread is already running and uses the same library.", "Flatspread 已經在執行，正在使用同一個書庫。", "Flatspread 已经在运行，正在使用同一个书库。"]) } else { m })
    }

    pub fn show(p: &Path) {
        run(command("/usr/bin/open").arg("-R").arg(p));
    }
    pub fn open(p: &Path) {
        run(command("/usr/bin/open").arg(p));
    }
    pub fn trash(p: &Path) -> Result<(), String> {
        cocoa::trash(p)
    }
    /// How to ask for a folder
    pub fn chooser() -> Option<fn(&Path) -> Option<std::path::PathBuf>> {
        Some(cocoa::folder)
    }
    fn run(c: &mut Command) {
        if let Ok(mut c) = c.spawn() {
            std::thread::spawn(move || c.wait());
        }
    }

    fn quote(s: &str) -> String {
        format!("'{}'", s.replace('\'', r"'\''"))
    }

    /// What runs with administrator rights. The helper lies in a folder this user can write to, so
    /// it is copied where nobody else can, and only runs if it is the one the app was built with.
    fn script(exe: &Path, sock: &Path, sha256: &str, below: &str) -> String {
        let (exe, sock) = (quote(&exe.to_string_lossy()), quote(&sock.to_string_lossy()));
        let same = if sha256.is_empty() { String::new() } else { format!(r#" && [ "$(/usr/bin/shasum -a 256 < "$d/usb" | /usr/bin/cut -c 1-64)" = {sha256} ]"#) };
        format!(
            r#"umask 077; d=$(/usr/bin/mktemp -d {below}/flatspread.XXXXXXXX) || exit 1; if /bin/cp {exe} "$d/usb" && /bin/chmod 700 "$d/usb"{same}; then ("$d/usb" {sock}; /bin/rm -rf "$d") >/dev/null 2>&1 & else /bin/rm -rf "$d"; echo "the USB helper was changed" >&2; exit 1; fi"#
        )
    }

    #[test]
    fn only_the_helper_it_was_built_with_runs() {
        let d = std::env::temp_dir().join(format!("flatspread it's \"{}\"", crate::sys::random_hex(8)));
        fs::create_dir_all(d.join("below")).unwrap();
        let (exe, out) = (d.join("usb"), d.join("out"));
        fs::write(&exe, "#!/bin/sh\necho \"$0\" > \"$1\"\n").unwrap();
        let hash = command("/usr/bin/shasum").args(["-a", "256"]).arg(&exe).output().unwrap().stdout;
        let hash = String::from_utf8(hash).unwrap().trim_start_matches('\\')[..64].to_string();
        // The folder is plain in the app; here only its name must do without quotes.
        let below = std::env::temp_dir().join(format!("flatspread-{}", crate::sys::random_hex(8)));
        fs::create_dir(&below).unwrap();
        let run = |hash: &str| {
            let sh = script(&exe, &out, hash, &below.to_string_lossy()).replace('\\', r"\\").replace('"', "\\\"");
            command("/usr/bin/osascript").arg("-e").arg(format!(r#"do shell script "{sh}""#)).output().unwrap()
        };
        let left = || fs::read_dir(&below).unwrap().count();
        let bad = run(&"0".repeat(64));
        assert!(!bad.status.success() && String::from_utf8_lossy(&bad.stderr).contains("was changed") && !out.exists() && left() == 0);
        for h in [&hash[..], ""] {
            let _ = fs::remove_file(&out);
            let good = run(h);
            assert!(good.status.success(), "{}", String::from_utf8_lossy(&good.stderr));
            let end = Instant::now() + Duration::from_secs(10);
            while left() > 0 && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(left() == 0 && fs::read_to_string(&out).unwrap().contains("/flatspread."), "ran from its own copy");
        }
        fs::remove_dir_all(&d).unwrap();
        fs::remove_dir_all(&below).unwrap();
    }

    /// Starts the USB helper through the standard macOS administrator prompt.
    pub fn connect() -> Result<Arc<dyn Source>, String> {
        if bridge::uid() == 0 {
            return usb::open();
        }
        let e = |e: std::io::Error| e.to_string();
        let exe = std::env::current_exe().map_err(e)?.with_file_name("flatspread-usb");
        if !exe.exists() {
            return Err(format!("{} is missing", exe.display()));
        }
        // Only this user can reach the socket.
        let dir = std::env::temp_dir().join(format!("flatspread-{}", crate::sys::random_hex(8)));
        fs::DirBuilder::new().mode(0o700).create(&dir).map_err(e)?;
        let r = ask(&exe, &dir.join("s"));
        let _ = fs::remove_dir_all(&dir);
        bridge::client(r?).map_err(e)
    }

    fn ask(exe: &Path, sock: &Path) -> Result<UnixStream, String> {
        let e = |e: std::io::Error| e.to_string();
        let l = UnixListener::bind(sock).map_err(e)?;
        let sh = script(exe, sock, option_env!("FLATSPREAD_USB_SHA256").unwrap_or(""), "/private/var/run");
        let sh = sh.replace('\\', r"\\").replace('"', "\\\"");
        let why = say([
            "Flatspread needs administrator rights to read the scanner directly. It also pauses the background program of the maker's software.",
            "Flatspread 需要管理員權限才能直接讀取掃描器，並會暫停原廠的背景程式。",
            "Flatspread 需要管理员权限才能直接读取扫描仪，并会暂停原厂的后台程序。",
        ]);
        let script = format!(r#"do shell script "{sh}" with prompt "{why}" with administrator privileges"#);
        let o = command("/usr/bin/osascript").arg("-e").arg(script).output().map_err(e)?;
        if !o.status.success() {
            let m = String::from_utf8_lossy(&o.stderr).trim().to_string();
            return Err(if m.contains("-128") { msg::CANCELLED.into() } else { m });
        }
        l.set_nonblocking(true).map_err(e)?;
        let end = Instant::now() + Duration::from_secs(15);
        while Instant::now() < end {
            match l.accept() {
                Ok((c, _)) if bridge::peer(&c) == Some(0) => {
                    c.set_nonblocking(false).map_err(e)?;
                    return Ok(c);
                }
                _ => std::thread::sleep(Duration::from_millis(30)),
            }
        }
        Err("the scanner bridge did not start".into())
    }
    pub fn quit() {}
}

#[cfg(not(target_os = "macos"))]
mod other {
    use crate::device::{usb, Source};
    use crate::sys::command;
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;

    static BROWSER: AtomicU32 = AtomicU32::new(0);

    fn run(c: &mut Command) -> bool {
        let Ok(mut c) = c.stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return false };
        std::thread::spawn(move || c.wait());
        true
    }

    fn has(name: &str) -> bool {
        std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(name).is_file()))
    }

    /// A persistent browser profile per library so Chromium runs as its own process (closing the
    /// window ends Flatspread) and remembers the window size without touching the user's browser.
    fn profile(root: &Path) -> (PathBuf, bool) {
        let key = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
        let mut h = 0xcbf29ce484222325u64;
        for &b in key.as_os_str().as_encoded_bytes() {
            h = (h ^ b as u64).wrapping_mul(0x100000001b3);
        }
        let base = std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|d| d.is_absolute())
            .or_else(|| Some(std::env::home_dir()?.join(".cache")));
        if let Some(dir) = base.map(|b| b.join(format!("flatspread/browser-{h:016x}"))) {
            if std::fs::create_dir_all(&dir).is_ok() {
                return (dir, false);
            }
        }
        (std::env::temp_dir().join(format!("flatspread-browser-{}", std::process::id())), true)
    }

    /// Opens an isolated Chromium app window and returns when it is closed, or falls back to the
    /// default browser until a signal ends the program.
    pub fn window(app: &Arc<crate::app::api::App>) {
        let url = app.url();
        // Without such a page there is only the plain address.
        let at = app.entrance().map_or(url.clone(), |p| format!("file://{}", crate::sys::percent(p.canonicalize().unwrap_or(p).as_os_str().as_encoded_bytes())));
        let (dir, temp) = profile(app.root());
        let app_arg = format!("--app={at}");
        let mut user_data = OsString::from("--user-data-dir=");
        user_data.push(&dir);
        let mut child = None;
        for b in ["google-chrome", "chromium", "chromium-browser", "microsoft-edge"] {
            let mut c = command(b);
            c.arg(&app_arg)
                .arg("--class=flatspread")
                .arg("--no-first-run")
                .arg("--no-default-browser-check")
                .arg("--password-store=basic")
                .arg(&user_data)
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            if let Ok(p) = c.spawn() {
                child = Some(p);
                break;
            }
        }
        if let Some(mut c) = child {
            BROWSER.store(c.id(), Ordering::Relaxed);
            let _ = c.wait();
            BROWSER.store(0, Ordering::Relaxed);
            if temp {
                let _ = std::fs::remove_dir_all(&dir);
            }
            return;
        }
        run(command("xdg-open").arg(&at));
        println!("Flatspread is running at {url} - press Ctrl-C to quit.");
        loop {
            std::thread::park();
        }
    }

    pub fn quit() {
        let pid = BROWSER.swap(0, Ordering::Relaxed);
        if pid != 0 {
            extern "C" {
                fn kill(pid: i32, sig: i32) -> i32;
            }
            unsafe { kill(pid as i32, 15) };
        }
    }

    pub fn alert(m: &str) {
        if has("zenity") {
            let _ = command("zenity").args(["--error", "--no-markup", "--title=Flatspread", "--text", m]).stdout(Stdio::null()).stderr(Stdio::null()).status();
        } else if has("kdialog") {
            let _ = command("kdialog").args(["--title", "Flatspread", "--error", m]).stdout(Stdio::null()).stderr(Stdio::null()).status();
        }
    }
    pub fn languages() -> Vec<String> {
        ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|v| std::env::var(v).ok().filter(|v| !v.is_empty())).into_iter().collect()
    }
    pub fn show(p: &Path) {
        open(p.parent().unwrap_or(p));
    }
    pub fn open(p: &Path) {
        run(command("xdg-open").arg(p));
    }
    /// How to ask for a folder, if one of the two programs for that is here.
    pub fn chooser() -> Option<fn(&Path) -> Option<std::path::PathBuf>> {
        if has("zenity") {
            Some(|from| answer(command("zenity").args(["--file-selection", "--directory"]).arg(format!("--filename={}/", from.display()))))
        } else if has("kdialog") {
            Some(|from| answer(command("kdialog").arg("--getexistingdirectory").arg(from)))
        } else {
            None
        }
    }
    /// The path that a program prints, unless it was cancelled
    fn answer(c: &mut Command) -> Option<std::path::PathBuf> {
        use std::os::unix::ffi::OsStrExt;
        let o = c.stderr(Stdio::null()).output().ok().filter(|o| o.status.success())?;
        let p = o.stdout.strip_suffix(b"\n").unwrap_or(&o.stdout);
        (!p.is_empty()).then(|| std::ffi::OsStr::from_bytes(p).into())
    }
    #[test]
    fn a_folder_may_have_any_name_and_none_is_an_answer() {
        let ask = |sh: &str| answer(command("sh").arg("-c").arg(sh));
        assert_eq!(ask("printf '/a b/\\n\n'"), Some("/a b/\n".into()));
        assert_eq!((ask("exit 1"), ask("echo /x; exit 1"), ask(":")), (None, None, None));
    }
    pub fn trash(p: &Path) -> Result<(), String> {
        let data = std::env::var_os("XDG_DATA_HOME").map(std::path::PathBuf::from).filter(|d| d.is_absolute());
        let data = data.or_else(|| Some(std::env::home_dir()?.join(".local/share"))).ok_or("no home folder")?;
        let done = super::to_trash(p, &data.join("Trash"), "/".as_ref());
        match done {
            Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => super::trash_beside(p).and_then(|(trash, top)| super::to_trash(p, &trash, &top)),
            r => r,
        }
        .map_err(|e| e.to_string())
    }
    pub fn connect() -> Result<Arc<dyn Source>, String> {
        usb::open() // the udev rule gives access
    }
}
