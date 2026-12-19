// Hides the extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde::Deserialize;
use std::{fs, process::Command};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, WebviewWindow, WindowEvent,
};

const MAIN_WINDOW: &str = "main";
const RELEASE_API: &str = "https://api.github.com/repos/fanswarecommunity-jpg/External-proyect/releases/latest";
const RELEASE_DOWNLOAD_PREFIX: &str = "https://github.com/fanswarecommunity-jpg/External-proyect/releases/download/";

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
    let response = reqwest::Client::builder()
        .user_agent("Cryp3d-Updater")
        .build()
        .map_err(|e| format!("Could not initialize updater: {e}"))?
        .get(RELEASE_API)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("Could not contact GitHub: {e}"))?;

    if !response.status().is_success() {
        return Err(format!("GitHub returned HTTP {}", response.status()));
    }
    response.json::<GithubRelease>().await
        .map_err(|e| format!("Could not read the latest GitHub release: {e}"))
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
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![minimize_window, hide_to_tray, check_for_updates, install_latest_update])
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
                    "quit" => app.exit(0),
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
