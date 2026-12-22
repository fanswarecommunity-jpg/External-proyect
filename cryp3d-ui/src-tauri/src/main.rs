// Hides the extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod engine;
mod executor;
mod math;
mod memory;
mod offsets;
mod overlay;
mod roblox;
mod sky;

use engine::{EngineConfig, EngineState, EngineStatus};
use serde::Deserialize;
use std::{fs, path::PathBuf, process::Command};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, State, WebviewWindow, WindowEvent,
};

const MAIN_WINDOW: &str = "main";
const RELEASE_API: &str = "https://api.github.com/repos/fanswarecommunity-jpg/External-proyect/releases/latest";
const RELEASE_DOWNLOAD_PREFIX: &str = "https://github.com/fanswarecommunity-jpg/External-proyect/releases/download/";
const RELEASE_PAGE: &str = "https://github.com/fanswarecommunity-jpg/External-proyect/releases/latest";

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<GithubAsset>,
}

#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
}

#[derive(serde::Serialize)]
struct UpdateInfo {
    current_version: String,
    latest_version: String,
    update_available: bool,
    release_url: String,
    asset_name: Option<String>,
}

async fn latest_release() -> Result<GithubRelease, String> {
    let client = reqwest::Client::builder()
        .user_agent("Cryp3d-Updater/1.0")
        .redirect(reqwest::redirect::Policy::limited(10))
        .build()
        .map_err(|e| format!("Could not initialize updater: {e}"))?;

    // Primary source: GitHub's structured Releases API.
    let response = client.get(RELEASE_API)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send().await
        .map_err(|e| format!("Could not contact GitHub: {e}"))?;

    if response.status().is_success() {
        return response.json::<GithubRelease>().await
            .map_err(|e| format!("GitHub returned an invalid release response: {e}"));
    }

    let status = response.status();
    let remaining = response.headers().get("x-ratelimit-remaining")
        .and_then(|v| v.to_str().ok()).unwrap_or("unknown").to_string();
    let reset = response.headers().get("x-ratelimit-reset")
        .and_then(|v| v.to_str().ok()).unwrap_or("unknown").to_string();
    let retry_after = response.headers().get("retry-after")
        .and_then(|v| v.to_str().ok()).unwrap_or("unknown").to_string();
    let body = response.text().await.unwrap_or_default();
    let body = body.chars().take(500).collect::<String>();

    if status == reqwest::StatusCode::NOT_FOUND {
        return Err("There are no published GitHub Releases yet (HTTP 404).".into());
    }

    // Fallback: the public releases page can work when anonymous API quota is exhausted.
    if status == reqwest::StatusCode::FORBIDDEN || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        let page_response = client.get(RELEASE_PAGE).send().await
            .map_err(|e| format!("GitHub API returned {status}; releases-page fallback failed: {e}"))?;
        if page_response.status().is_success() {
            let final_url = page_response.url().to_string();
            let html = page_response.text().await
                .map_err(|e| format!("Could not read GitHub release page: {e}"))?;
            let tag = final_url.trim_end_matches('/').rsplit('/').next()
                .filter(|s| !s.is_empty() && *s != "latest")
                .ok_or_else(|| format!("GitHub API rate limit: HTTP {status}, remaining={remaining}, reset={reset}, retry-after={retry_after}. {body}"))?
                .to_string();

            // GitHub now loads the asset list lazily, so the plain release page has no .exe links.
            // The "expanded_assets" fragment contains them.
            let assets_url = format!("https://github.com/fanswarecommunity-jpg/External-proyect/releases/expanded_assets/{tag}");
            let html = match client.get(&assets_url).send().await {
                Ok(r) if r.status().is_success() => r.text().await.unwrap_or(html),
                _ => html,
            };

            let asset_pattern = regex::Regex::new(
                r#"href="(/fanswarecommunity-jpg/External-proyect/releases/download/[^"]+?\.exe(?:\?[^"]*)?)""#
            ).map_err(|e| format!("Could not initialize release-page parser: {e}"))?;
            let mut assets = Vec::new();
            for capture in asset_pattern.captures_iter(&html) {
                if let Some(path) = capture.get(1) {
                    let url = format!("https://github.com{}", path.as_str().replace("&amp;", "&"));
                    let name = url.split('/').last().unwrap_or("Cryp3d-setup.exe")
                        .split('?').next().unwrap_or("Cryp3d-setup.exe").to_string();
                    if !assets.iter().any(|a: &GithubAsset| a.name == name) {
                        assets.push(GithubAsset { name, browser_download_url: url });
                    }
                }
            }
            // Last resort: the installer name produced by the release workflow is predictable.
            if assets.is_empty() {
                let version = tag.trim_start_matches(|c| c == 'v' || c == 'V');
                let name = format!("Cryp3d_{version}_x64-setup.exe");
                assets.push(GithubAsset { browser_download_url: format!("{RELEASE_DOWNLOAD_PREFIX}{tag}/{name}"), name });
            }
            return Ok(GithubRelease { tag_name: tag, html_url: final_url, draft: false, prerelease: false, assets });
        }
        return Err(format!("GitHub API rejected the request (HTTP {status}; remaining={remaining}; reset={reset}; retry-after={retry_after}). Releases page returned HTTP {}. API message: {}", page_response.status(), body));
    }

    Err(format!("GitHub Releases API returned HTTP {status}. API message: {body}"))
}

fn normalized_version(value: &str) -> Result<semver::Version, String> {
    semver::Version::parse(value.trim_start_matches(|c| c == 'v' || c == 'V'))
        .map_err(|e| format!("Invalid release version '{value}': {e}"))
}

#[tauri::command]
async fn check_for_updates() -> Result<UpdateInfo, String> {
    let current = env!("CARGO_PKG_VERSION").to_string();
    let release = latest_release().await?;
    if release.draft || release.prerelease {
        return Err("The latest GitHub release is not a stable published release.".into());
    }
    let latest = release.tag_name.trim_start_matches(|c| c == 'v' || c == 'V').to_string();
    let update_available = normalized_version(&latest)? > normalized_version(&current)?;
    let asset_name = release.assets.iter()
        .filter(|asset| asset.name.to_ascii_lowercase().ends_with(".exe"))
        .find(|asset| asset.name.to_ascii_lowercase().contains("setup"))
        .or_else(|| release.assets.iter().find(|asset| asset.name.to_ascii_lowercase().ends_with(".exe")))
        .map(|asset| asset.name.clone());

    Ok(UpdateInfo {
        current_version: current,
        latest_version: latest,
        update_available,
        release_url: release.html_url,
        asset_name,
    })
}

#[tauri::command]
async fn install_latest_update(app: AppHandle) -> Result<(), String> {
    #[cfg(not(target_os = "windows"))]
    return Err("Automatic installation is currently supported on Windows only.".into());

    #[cfg(target_os = "windows")]
    {
        let current = normalized_version(env!("CARGO_PKG_VERSION"))?;
        let release = latest_release().await?;
        if release.draft || release.prerelease {
            return Err("The latest GitHub release is not a stable published release.".into());
        }
        let latest = normalized_version(&release.tag_name)?;
        if latest <= current {
            return Err("Cryp3d is already up to date.".into());
        }
        let asset = release.assets.iter()
            .filter(|asset| asset.name.to_ascii_lowercase().ends_with(".exe"))
            .find(|asset| asset.name.to_ascii_lowercase().contains("setup"))
            .or_else(|| release.assets.iter().find(|asset| asset.name.to_ascii_lowercase().ends_with(".exe")))
            .ok_or_else(|| "The latest release does not contain a Windows .exe installer.".to_string())?;
        if !asset.browser_download_url.starts_with(RELEASE_DOWNLOAD_PREFIX) {
            return Err("The installer URL is not from the configured official GitHub releases.".into());
        }

        let bytes = reqwest::Client::builder()
            .user_agent("Cryp3d-Updater")
            .build().map_err(|e| e.to_string())?
            .get(&asset.browser_download_url)
            .send().await.map_err(|e| format!("Installer download failed: {e}"))?
            .error_for_status().map_err(|e| format!("Installer download failed: {e}"))?
            .bytes().await.map_err(|e| format!("Could not read installer: {e}"))?;

        let safe_version = latest.to_string();
        let installer_path = std::env::temp_dir().join(format!("Cryp3d-update-{safe_version}.exe"));
        fs::write(&installer_path, &bytes).map_err(|e| format!("Could not save installer: {e}"))?;
        Command::new(&installer_path)
            .arg("/S")
            .spawn()
            .map_err(|e| format!("Could not start the installer: {e}"))?;

        // The NSIS installer updates the existing installation in place; exiting
        // first releases the running executable so Windows can replace it.
        app.exit(0);
        Ok(())
    }
}

/// Brings the main window back from the tray (or from minimized).
fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

// ---------- Config files (the app's own settings, stored in the app config folder) ----------
fn configs_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?.join("configs");
    fs::create_dir_all(&dir).map_err(|e| format!("Could not create the configs folder: {e}"))?;
    Ok(dir)
}

fn config_path(app: &AppHandle, name: &str) -> Result<PathBuf, String> {
    let clean: String = name.chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')).collect();
    let clean = clean.trim();
    if clean.is_empty() || clean.chars().count() > 24 {
        return Err("Config names must be 1-24 letters, numbers, spaces, - or _.".into());
    }
    Ok(configs_dir(app)?.join(format!("{clean}.c3d")))
}

#[tauri::command]
fn save_config(app: AppHandle, name: String, data: String) -> Result<(), String> {
    if data.len() > 65_536 {
        return Err("Config is too large.".into());
    }
    fs::write(config_path(&app, &name)?, data).map_err(|e| format!("Could not save config: {e}"))
}

#[tauri::command]
fn list_configs(app: AppHandle) -> Result<Vec<String>, String> {
    let mut names: Vec<String> = fs::read_dir(configs_dir(&app)?)
        .map_err(|e| e.to_string())?
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("c3d") {
                path.file_stem().and_then(|s| s.to_str()).map(String::from)
            } else {
                None
            }
        })
        .collect();
    names.sort();
    Ok(names)
}

#[tauri::command]
fn load_config(app: AppHandle, name: String) -> Result<String, String> {
    fs::read_to_string(config_path(&app, &name)?).map_err(|e| format!("Could not read config: {e}"))
}

#[tauri::command]
fn delete_config(app: AppHandle, name: String) -> Result<(), String> {
    fs::remove_file(config_path(&app, &name)?).map_err(|e| format!("Could not delete config: {e}"))
}

#[derive(serde::Serialize)]
struct RobloxStatus {
    running: bool,
    supported: bool,
}

/// Windows process-list API declarations. Using Toolhelp avoids launching
/// tasklist.exe (and the transient console window it creates) on every poll.
#[cfg(target_os = "windows")]
mod process_check {
    use std::{ffi::c_void, mem};

    type Handle = *mut c_void;

    const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
    const INVALID_HANDLE_VALUE: isize = -1;

    #[repr(C)]
    #[allow(non_snake_case)] // Win32 PROCESSENTRY32W field names must match the C ABI.
    struct ProcessEntry32W {
        dwSize: u32,
        cntUsage: u32,
        th32ProcessID: u32,
        th32DefaultHeapID: usize,
        th32ModuleID: u32,
        cntThreads: u32,
        th32ParentProcessID: u32,
        pcPriClassBase: i32,
        dwFlags: u32,
        szExeFile: [u16; 260],
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateToolhelp32Snapshot(flags: u32, process_id: u32) -> Handle;
        fn Process32FirstW(snapshot: Handle, entry: *mut ProcessEntry32W) -> i32;
        fn Process32NextW(snapshot: Handle, entry: *mut ProcessEntry32W) -> i32;
        fn CloseHandle(handle: Handle) -> i32;
    }

    pub fn is_roblox_running() -> Result<bool, String> {
        // SAFETY: The snapshot handle is checked before use, the entry structure
        // is initialized with its required size, and the handle is always closed.
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snapshot as isize == INVALID_HANDLE_VALUE {
                return Err("Windows could not create a process snapshot.".into());
            }

            let mut entry: ProcessEntry32W = mem::zeroed();
            entry.dwSize = mem::size_of::<ProcessEntry32W>() as u32;

            let mut found = false;
            if Process32FirstW(snapshot, &mut entry) != 0 {
                loop {
                    let end = entry.szExeFile.iter().position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
                    if name.eq_ignore_ascii_case("RobloxPlayerBeta.exe") {
                        found = true;
                        break;
                    }
                    if Process32NextW(snapshot, &mut entry) == 0 {
                        break;
                    }
                }
            }

            CloseHandle(snapshot);
            Ok(found)
        }
    }
}

/// Informational process-presence check only. This does not open, inspect,
/// attach to, or modify the Roblox process.
#[tauri::command]
fn get_roblox_status() -> Result<RobloxStatus, String> {
    #[cfg(target_os = "windows")]
    {
        return Ok(RobloxStatus {
            running: process_check::is_roblox_running()?,
            supported: true,
        });
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(RobloxStatus { running: false, supported: false })
    }
}

#[tauri::command]
fn sync_settings(state: State<'_, EngineState>, config: EngineConfig) {
    state.update_config(config);
}

#[tauri::command]
fn attach_roblox(state: State<'_, EngineState>) -> Result<EngineStatus, String> {
    state.attach()
}

#[tauri::command]
fn detach_roblox(state: State<'_, EngineState>) {
    state.detach();
}

#[tauri::command]
fn get_engine_status(state: State<'_, EngineState>) -> EngineStatus {
    state.get_status()
}

#[tauri::command]
fn get_windows_mode() -> String {
    #[cfg(target_os = "windows")]
    {
        #[repr(C)]
        #[allow(non_snake_case)]
        struct OsVersionInfoW {
            dwOSVersionInfoSize: u32,
            dwMajorVersion: u32,
            dwMinorVersion: u32,
            dwBuildNumber: u32,
            dwPlatformId: u32,
            szCSDVersion: [u16; 128],
        }

        #[link(name = "ntdll")]
        extern "system" {
            fn RtlGetVersion(lpVersionInformation: *mut OsVersionInfoW) -> i32;
        }

        unsafe {
            let mut info: OsVersionInfoW = std::mem::zeroed();
            info.dwOSVersionInfoSize = std::mem::size_of::<OsVersionInfoW>() as u32;
            if RtlGetVersion(&mut info) == 0 && info.dwBuildNumber >= 22000 {
                return "win11".into();
            }
        }
        return "win10".into();
    }
    #[cfg(not(target_os = "windows"))]
    {
        "win10".into()
    }
}

#[tauri::command]
fn apply_custom_sky_bytes(app: AppHandle, bytes: Vec<u8>) -> Result<String, String> {
    sky::apply_sky_bytes(&app, &bytes)
}

#[tauri::command]
async fn apply_custom_sky_id(app: AppHandle, asset_id: String) -> Result<String, String> {
    sky::apply_sky_asset_id(&app, &asset_id).await
}

#[tauri::command]
fn restore_custom_sky(app: AppHandle) -> Result<String, String> {
    sky::restore_sky(&app)
}

#[tauri::command]
fn inject_executor(
    app: AppHandle,
    dll_path: Option<String>,
) -> Result<executor::ExecutorInjectResult, String> {
    let res_dir = app.path().resource_dir().ok();
    executor::inject(dll_path, res_dir)
}

#[tauri::command]
fn get_executor_status() -> executor::ExecutorStatus {
    executor::get_status()
}

#[tauri::command]
fn execute_luau(
    code: String,
    chunk_name: String,
    identity: u8,
) -> Result<executor::ExecutorExecResult, String> {
    executor::execute(code, chunk_name, identity)
}

#[tauri::command]
fn set_executor_config(identity: u8, auto_exec: bool) -> Result<(), String> {
    executor::set_config(identity, auto_exec)
}

/// Minimize button.
#[tauri::command]
fn minimize_window(window: WebviewWindow) {
    let _ = window.minimize();
}

/// Close button: the app keeps running in the system tray.
#[tauri::command]
fn hide_to_tray(window: WebviewWindow) {
    let _ = window.hide();
}

fn main() {
    let engine_state = EngineState::new().expect("failed to initialize Cryp3d engine offsets");

    tauri::Builder::default()
        .manage(engine_state)
        .invoke_handler(tauri::generate_handler![
            minimize_window,
            hide_to_tray,
            check_for_updates,
            install_latest_update,
            save_config,
            list_configs,
            load_config,
            delete_config,
            get_roblox_status,
            sync_settings,
            attach_roblox,
            detach_roblox,
            get_engine_status,
            get_windows_mode,
            apply_custom_sky_bytes,
            apply_custom_sky_id,
            restore_custom_sky,
            inject_executor,
            get_executor_status,
            execute_luau,
            set_executor_config
        ])
        .setup(|app| {
            let show_item = MenuItem::with_id(app, "show", "Show", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &quit_item])?;

            TrayIconBuilder::with_id("main-tray")
                .icon(app.default_window_icon().cloned().expect("missing app icon"))
                .tooltip("Cryp3d")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => show_main_window(app),
                    "quit" => {
                        app.state::<EngineState>().detach();
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    // Left click on the tray icon restores the window.
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_main_window(tray.app_handle());
                    }
                })
                .build(app)?;

            Ok(())
        })
        // Alt+F4 / OS close requests behave like the close button: hide to tray.
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running Cryp3d");
}
