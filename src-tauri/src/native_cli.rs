//! Interactive system CLIs. No managed profile, prompt rewriting or shell.
use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use std::{
    collections::HashMap,
    env,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::Duration,
};
use tauri::{State, ipc::Channel};

enum Input {
    Data(String),
    Size(PtySize),
}
#[derive(Default, Clone)]
pub struct Terminals(Arc<Mutex<HashMap<String, mpsc::SyncSender<Input>>>>);

impl Terminals {
    pub fn clear(&self) {
        self.0.lock().unwrap().clear();
    }
    fn send(&self, id: &str, msg: Input) -> Result<(), String> {
        self.0
            .lock()
            .unwrap()
            .get(id)
            .ok_or("终端已退出")?
            .try_send(msg)
            .map_err(|_| "终端繁忙或已退出".into())
    }
}

fn size(cols: u16, rows: u16) -> PtySize {
    PtySize {
        cols: cols.clamp(2, 1000),
        rows: rows.clamp(1, 500),
        pixel_width: 0,
        pixel_height: 0,
    }
}
#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Codex,
    Agy,
}

fn command(root: &Path, provider: Provider) -> Result<CommandBuilder, String> {
    if !root.is_absolute() || !root.is_dir() {
        return Err("请选择有效的工作目录".into());
    }
    let mut dirs: Vec<_> = env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .filter(|p| p.is_absolute())
        .collect();
    #[cfg(target_os = "macos")]
    dirs.extend([
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
    ]);
    let name = match provider {
        Provider::Codex => "codex",
        Provider::Agy => {
            #[cfg(windows)]
            let location = ("LOCALAPPDATA", "agy/bin");
            #[cfg(not(windows))]
            let location = ("HOME", ".local/bin");
            if let Some(base) = env::var_os(location.0)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
            {
                dirs.push(base.join(location.1));
            }
            "agy"
        }
    };
    let binary = format!("{name}{}", env::consts::EXE_SUFFIX);
    let exe = dirs
        .iter()
        .map(|p| p.join(&binary))
        .find(|p| p.is_file())
        .ok_or(match provider {
            Provider::Codex => "未找到系统 Codex CLI，请检查安装和 PATH",
            Provider::Agy => {
                "未找到 Antigravity CLI（agy）。请安装后重试，若修改了 PATH 请重启 SciBento。"
            }
        })?;
    let mut cmd = CommandBuilder::new(exe);
    cmd.cwd(root);
    cmd.env("PWD", root);
    cmd.env("PATH", env::join_paths(dirs).map_err(|e| e.to_string())?);
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    Ok(cmd)
}

#[tauri::command]
pub fn cli_start(
    state: State<'_, Terminals>,
    root: PathBuf,
    provider: Option<Provider>,
    cols: u16,
    rows: u16,
    output: Channel<Vec<u8>>,
) -> Result<String, String> {
    let cmd = command(&root, provider.unwrap_or(Provider::Codex))?;
    let pair = native_pty_system()
        .openpty(size(cols, rows))
        .map_err(|e| e.to_string())?;
    let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
    let mut writer = pair.master.take_writer().map_err(|e| e.to_string())?;
    let mut child = pair.slave.spawn_command(cmd).map_err(|e| e.to_string())?;
    drop(pair.slave);
    let id = uuid::Uuid::new_v4().to_string();
    let key = id.clone();
    let pool = state.inner().clone();
    let (tx, rx) = mpsc::sync_channel(512);
    pool.0.lock().unwrap().insert(id.clone(), tx);
    let reader_pool = pool.clone();
    let reader_key = id.clone();
    thread::spawn(move || {
        let mut bytes = [0; 8192];
        loop {
            match reader.read(&mut bytes) {
                Ok(0) => break,
                Ok(n) => {
                    if output.send(bytes[..n].to_vec()).is_err() {
                        break;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        reader_pool.0.lock().unwrap().remove(&reader_key);
        let _ = output.send(vec![]);
    });
    thread::spawn(move || {
        while let Ok(None) = child.try_wait() {
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(Input::Data(data)) => {
                    if writer
                        .write_all(data.as_bytes())
                        .and_then(|_| writer.flush())
                        .is_err()
                    {
                        break;
                    }
                }
                Ok(Input::Size(s)) => {
                    let _ = pair.master.resize(s);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => break,
            }
        }
        pool.0.lock().unwrap().remove(&key);
        if !matches!(child.try_wait(), Ok(Some(_))) {
            let _ = child.kill();
        }
        let _ = child.wait();
    });
    Ok(id)
}

#[tauri::command]
pub fn cli_write(state: State<'_, Terminals>, id: String, data: String) -> Result<(), String> {
    state.send(&id, Input::Data(data))
}
#[tauri::command]
pub fn cli_resize(
    state: State<'_, Terminals>,
    id: String,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    state.send(&id, Input::Size(size(cols, rows)))
}
#[tauri::command]
pub fn cli_stop(state: State<'_, Terminals>, id: String) {
    state.0.lock().unwrap().remove(&id);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cli_requires_an_existing_absolute_directory() {
        assert!(command(Path::new("."), Provider::Agy).is_err());
        assert!(
            command(
                &env::temp_dir().join(uuid::Uuid::new_v4().to_string()),
                Provider::Codex
            )
            .is_err()
        );
    }
    #[test]
    fn only_supported_cli_names_are_accepted() {
        for name in ["agy", "codex"] {
            assert!(serde_json::from_str::<Provider>(&format!("{name:?}")).is_ok());
        }
        assert!(serde_json::from_str::<Provider>(r#""agy --help""#).is_err());
    }
    #[test]
    #[ignore = "requires local Codex and Antigravity CLI installations"]
    fn native_terminals_run_concurrently() {
        let codex = thread::spawn(|| check_version(Provider::Codex));
        let agy = thread::spawn(|| check_version(Provider::Agy));
        codex.join().unwrap();
        agy.join().unwrap();
    }

    fn check_version(provider: Provider) {
        let mut cmd = command(&env::temp_dir(), provider).unwrap();
        cmd.arg("--version");
        let pair = native_pty_system().openpty(size(80, 24)).unwrap();
        let mut reader = pair.master.try_clone_reader().unwrap();
        let mut writer = pair.master.take_writer().unwrap();
        thread::spawn(move || {
            let mut buf = [0; 4096];
            while let Ok(n @ 1..) = reader.read(&mut buf) {
                // ConPTY asks for the cursor position before launching the CLI.
                // In the app xterm sends this response.
                if buf[..n].windows(4).any(|w| w == b"\x1b[6n") {
                    let _ = writer.write_all(b"\x1b[1;1R");
                }
            }
        });
        let mut child = pair.slave.spawn_command(cmd).unwrap();
        drop(pair.slave);
        for _ in 0..150 {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(status.success());
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
        let _ = child.kill();
        panic!("CLI --version timed out");
    }
    #[test]
    fn closing_terminals_disconnects_input() {
        let pool = Terminals::default();
        let (tx, rx) = mpsc::sync_channel(1);
        pool.0.lock().unwrap().insert("a".into(), tx);
        pool.clear();
        assert!(rx.recv().is_err());
        assert!(pool.send("a", Input::Size(size(0, 0))).is_err());
    }
}
