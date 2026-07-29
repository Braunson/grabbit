// Grabbit — a thin Tauri wrapper around yt-dlp.
// yt-dlp.exe + ffmpeg.exe live in %LOCALAPPDATA%\ca.geekybeaver.grabbit\bin
// (a user-writable dir, so `yt-dlp -U` can replace itself without admin rights).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde::Serialize;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};

const YTDLP_URL: &str =
    "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";
const FFMPEG_URL: &str =
    "https://github.com/yt-dlp/FFmpeg-Builds/releases/latest/download/ffmpeg-master-latest-win64-gpl.zip";

/// Holds the currently-running yt-dlp process so the UI can cancel it.
struct ActiveChild(Mutex<Option<Child>>);

fn bin_dir(app: &AppHandle) -> PathBuf {
    let dir = app
        .path()
        .app_local_data_dir()
        .expect("no app data dir")
        .join("bin");
    std::fs::create_dir_all(&dir).ok();
    dir
}

fn ytdlp_exe(app: &AppHandle) -> PathBuf {
    #[cfg(windows)]
    return bin_dir(app).join("yt-dlp.exe");
    #[cfg(not(windows))]
    return bin_dir(app).join("yt-dlp");
}

/// Reject anything that isn't a plain http(s) URL before it reaches yt-dlp's argv.
/// yt-dlp treats any argument starting with `-` as an option (e.g. `--exec`,
/// `--config-location`), so an unvalidated "URL" is an argument-injection /
/// code-execution vector. We require an http/https scheme here; callers must
/// still pass the value after a `--` end-of-options separator as defence in depth.
fn validate_url(url: &str) -> Result<(), String> {
    let lower = url.trim().to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        Ok(())
    } else {
        Err("Invalid URL: only http:// and https:// links are allowed".into())
    }
}

/// Prevent a console window flashing up when we spawn processes on Windows.
#[cfg(windows)]
fn no_window(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}
#[cfg(not(windows))]
fn no_window(_cmd: &mut Command) {}

/// If the installer bundled a yt-dlp.exe (in the read-only resources dir),
/// copy it into the writable bin dir on first run so `-U` self-updates work.
fn bootstrap_from_bundle(app: &AppHandle) {
    let target = ytdlp_exe(app);
    if target.exists() {
        return;
    }
    if let Ok(res) = app.path().resource_dir() {
        let bundled = res.join("resources").join("yt-dlp.exe");
        if bundled.exists() {
            std::fs::copy(&bundled, &target).ok();
        }
    }
}

#[derive(Serialize)]
struct Status {
    ytdlp: bool,
    ffmpeg: bool,
    version: Option<String>,
}

#[tauri::command]
fn get_status(app: AppHandle) -> Status {
    bootstrap_from_bundle(&app);
    let dir = bin_dir(&app);
    let ytdlp_path = ytdlp_exe(&app);
    let ytdlp = ytdlp_path.exists();
    let ffmpeg = dir.join("ffmpeg.exe").exists() || dir.join("ffmpeg").exists();

    let version = if ytdlp {
        let mut c = Command::new(&ytdlp_path);
        c.arg("--version").stdout(Stdio::piped()).stderr(Stdio::null());
        no_window(&mut c);
        c.output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    } else {
        None
    };

    Status { ytdlp, ffmpeg, version }
}

/// Streamed download with percentage events so the UI can show a bar.
fn download_file(url: &str, dest: &PathBuf, app: &AppHandle, event: &str) -> Result<(), String> {
    let resp = reqwest::blocking::get(url).map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("Download failed: HTTP {}", resp.status()));
    }
    let total = resp.content_length().unwrap_or(0);
    let mut reader = resp;
    let mut file = std::fs::File::create(dest).map_err(|e| e.to_string())?;
    let mut buf = [0u8; 65536];
    let mut done: u64 = 0;
    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        done += n as u64;
        if total > 0 {
            let _ = app.emit(event, (done * 100 / total) as u32);
        }
    }
    Ok(())
}

#[tauri::command]
async fn install_ytdlp(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dest = ytdlp_exe(&app);
        download_file(YTDLP_URL, &dest, &app, "install_progress")
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn install_ffmpeg(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let dir = bin_dir(&app);
        let zip_path = dir.join("ffmpeg.zip");
        download_file(FFMPEG_URL, &zip_path, &app, "install_progress")?;

        let file = std::fs::File::open(&zip_path).map_err(|e| e.to_string())?;
        let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
            let name = entry.name().to_string();
            if name.ends_with("ffmpeg.exe") || name.ends_with("ffprobe.exe") {
                let out_name = name.rsplit('/').next().unwrap_or(&name).to_string();
                let mut out =
                    std::fs::File::create(dir.join(out_name)).map_err(|e| e.to_string())?;
                std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
            }
        }
        std::fs::remove_file(&zip_path).ok();
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// yt-dlp updates itself from GitHub. Run on every launch (fire-and-forget from the UI).
#[tauri::command]
async fn update_ytdlp(app: AppHandle) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || -> Result<String, String> {
        let exe = ytdlp_exe(&app);
        let mut c = Command::new(&exe);
        c.arg("-U").stdout(Stdio::piped()).stderr(Stdio::piped());
        no_window(&mut c);
        let out = c.output().map_err(|e| e.to_string())?;
        Ok(format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Fetch video metadata (title, thumbnail, duration…) without downloading.
/// Returns yt-dlp's raw JSON for the first item.
#[tauri::command]
async fn probe(app: AppHandle, url: String, browser: String) -> Result<String, String> {
    validate_url(&url)?;
    tauri::async_runtime::spawn_blocking(move || -> Result<String, String> {
        let exe = ytdlp_exe(&app);
        let mut c = Command::new(&exe);
        c.args([
            "-j",
            "--no-download",
            "--no-playlist",
            "--playlist-items",
            "1",
            "--socket-timeout",
            "10",
        ]);
        if !browser.is_empty() {
            c.args(["--cookies-from-browser", &browser]);
        }
        // `--` ends option parsing so the URL can never be read as a yt-dlp flag.
        c.arg("--")
        .arg(&url)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
        no_window(&mut c);
        let out = c.output().map_err(|e| e.to_string())?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).to_string())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Kill the currently-running download, if any.
#[tauri::command]
fn cancel_download(app: AppHandle) -> bool {
    let state = app.state::<ActiveChild>();
    let mut guard = state.0.lock().unwrap();
    if let Some(child) = guard.as_mut() {
        return child.kill().is_ok();
    }
    false
}

#[tauri::command]
async fn start_download(
    app: AppHandle,
    url: String,
    quality: String,
    dest: String,
    playlist: bool,
    browser: String,
) -> Result<i32, String> {
    validate_url(&url)?;
    tauri::async_runtime::spawn_blocking(move || -> Result<i32, String> {
        let dir = bin_dir(&app);
        let exe = ytdlp_exe(&app);

        let mut c = Command::new(&exe);
        c.arg("--ffmpeg-location")
            .arg(&dir)
            .arg("--newline")
            .arg("--windows-filenames")
            .arg("--progress-template")
            .arg("download:PCT %(progress._percent_str)s|%(progress._speed_str)s|%(progress._eta_str)s");

        if !browser.is_empty() {
            c.args(["--cookies-from-browser", &browser]);
        }

        if playlist {
            c.arg("--yes-playlist");
        } else {
            c.arg("--no-playlist");
        }

        match quality.as_str() {
            "audio" => {
                c.args(["-x", "--audio-format", "mp3", "--audio-quality", "0"]);
            }
            "1080" => {
                c.args([
                    "-f",
                    "bv*[height<=1080]+ba/b[height<=1080]",
                    "--merge-output-format",
                    "mp4",
                ]);
            }
            "2160" => {
                c.args([
                    "-f",
                    "bv*[height<=2160]+ba/b[height<=2160]",
                    "--merge-output-format",
                    "mp4",
                ]);
            }
            _ => {
                c.args(["-f", "bv*+ba/b", "--merge-output-format", "mp4"]);
            }
        }

        c.arg("-o")
            .arg(format!("{}/%(title)s.%(ext)s", dest.trim_end_matches(['/', '\\'])));
        // `--` ends option parsing so the URL can never be read as a yt-dlp flag.
        c.arg("--").arg(&url);

        c.stdout(Stdio::piped()).stderr(Stdio::piped());
        no_window(&mut c);

        let mut child = c.spawn().map_err(|e| e.to_string())?;
        let stdout = child.stdout.take().ok_or("no stdout")?;
        let stderr = child.stderr.take().ok_or("no stderr")?;

        // Park the child in shared state so cancel_download can reach it.
        *app.state::<ActiveChild>().0.lock().unwrap() = Some(child);

        let app2 = app.clone();
        let err_thread = std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().flatten() {
                let _ = app2.emit("dl_line", line);
            }
        });

        for line in BufReader::new(stdout).lines().flatten() {
            let _ = app.emit("dl_line", line);
        }

        err_thread.join().ok();

        // Take the child back out and reap it.
        let taken = app.state::<ActiveChild>().0.lock().unwrap().take();
        match taken {
            Some(mut child) => {
                let status = child.wait().map_err(|e| e.to_string())?;
                Ok(status.code().unwrap_or(-1))
            }
            None => Ok(-1),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Open a file or folder with the OS default handler. Done in Rust (via
/// Explorer) to sidestep the opener plugin's path-permission scoping entirely.
#[tauri::command]
fn open_path(path: String) -> Result<(), String> {
    #[cfg(windows)]
    {
        let mut c = Command::new("explorer");
        c.arg(&path);
        no_window(&mut c);
        c.spawn().map_err(|e| e.to_string())?;
    }
    #[cfg(not(windows))]
    {
        Command::new("xdg-open")
            .arg(&path)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn history_path(app: &AppHandle) -> PathBuf {
    app.path()
        .app_local_data_dir()
        .expect("no app data dir")
        .join("history.json")
}

#[tauri::command]
fn load_history(app: AppHandle) -> String {
    std::fs::read_to_string(history_path(&app)).unwrap_or_else(|_| "[]".into())
}

#[tauri::command]
fn save_history(app: AppHandle, json: String) -> Result<(), String> {
    std::fs::write(history_path(&app), json).map_err(|e| e.to_string())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_notification::init())
        .manage(ActiveChild(Mutex::new(None)))
        .invoke_handler(tauri::generate_handler![
            get_status,
            install_ytdlp,
            install_ffmpeg,
            update_ytdlp,
            probe,
            cancel_download,
            start_download,
            open_path,
            load_history,
            save_history
        ])
        .run(tauri::generate_context!())
        .expect("error while running Grabbit");
}
