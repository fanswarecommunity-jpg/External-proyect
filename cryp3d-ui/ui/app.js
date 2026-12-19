(() => {
  "use strict";

  // ---------- Window buttons (Tauri) ----------
  const tauri = window.__TAURI__;
  const invoke = tauri && tauri.core ? tauri.core.invoke : null;

  const call = (cmd) => {
    if (invoke) invoke(cmd).catch((err) => console.error(cmd, err));
  };

  document.getElementById("btn-minimize").addEventListener("click", () => call("minimize_window"));
  // Close = hide the window, the app keeps living in the system tray.
  document.getElementById("btn-close").addEventListener("click", () => call("hide_to_tray"));

  // ---------- GitHub Releases updater ----------
  const updateButton = document.getElementById("btn-update");
  let checkingUpdates = false;

  async function checkForUpdates(automatic = false) {
    if (!invoke || checkingUpdates) return;
    checkingUpdates = true;
    updateButton.disabled = true;
    updateButton.textContent = "Checking…";
    try {
      const info = await invoke("check_for_updates");
      if (!info.update_available) {
        updateButton.textContent = "Up to date";
        if (!automatic) window.alert(`Cryp3d is up to date (v${info.current_version}).`);
        return;
      }
      if (!info.asset_name) {
        throw new Error("A Windows .exe installer was not found in the latest GitHub release.");
      }
      const install = window.confirm(
        `A new Cryp3d version is available: v${info.latest_version}.\n` +
        `Installed version: v${info.current_version}.\n\n` +
        "Install the update now? Cryp3d will close and the installer will replace the existing version."
      );
      if (install) {
        updateButton.textContent = "Installing…";
        await invoke("install_latest_update");
      }
    } catch (error) {
      console.error("Update check failed:", error);
      updateButton.textContent = "Update error";
      if (!automatic) window.alert(`Could not check/install updates: ${error}`);
    } finally {
      checkingUpdates = false;
      updateButton.disabled = false;
      if (updateButton.textContent === "Checking…") updateButton.textContent = "Check updates";
    }
  }

  updateButton.addEventListener("click", () => checkForUpdates(false));
  // Check once on startup; users can also trigger a check manually.
  window.setTimeout(() => checkForUpdates(true), 1800);

  // ---------- Tabs ----------
  const tabs = Array.from(document.querySelectorAll(".tab"));
  const panels = Array.from(document.querySelectorAll(".panel"));

  function selectTab(name, focus = false) {
    tabs.forEach((tab) => {
      const active = tab.dataset.tab === name;
      tab.classList.toggle("active", active);
      tab.setAttribute("aria-selected", String(active));
      tab.tabIndex = active ? 0 : -1;
      if (active && focus) tab.focus();
    });
    panels.forEach((panel) => {
      panel.hidden = panel.id !== `panel-${name}`;
    });
  }

  tabs.forEach((tab, i) => {
    tab.addEventListener("click", () => selectTab(tab.dataset.tab));

    // Arrow keys move between tabs.
    tab.addEventListener("keydown", (e) => {
      let next = null;
      if (e.key === "ArrowRight") next = tabs[(i + 1) % tabs.length];
      if (e.key === "ArrowLeft") next = tabs[(i - 1 + tabs.length) % tabs.length];
      if (next) {
        e.preventDefault();
        selectTab(next.dataset.tab, true);
      }
    });
  });

  // No browser context menu inside the app window.
  document.addEventListener("contextmenu", (e) => e.preventDefault());
})();
