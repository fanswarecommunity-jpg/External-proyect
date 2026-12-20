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

  // ---------- In-app notifications (replaces native alert/confirm dialogs) ----------
  const toastHost = document.createElement("div");
  toastHost.id = "toasts";
  toastHost.setAttribute("aria-live", "polite");
  document.body.appendChild(toastHost);

  // type: "info" | "ok" | "err". With `actions` ([{label, value, primary}]) the toast waits for a choice
  // and resolves with its value; otherwise it closes itself after `duration` ms and resolves null.
  function toast(text, { type = "info", duration = 4000, actions = null } = {}) {
    return new Promise((resolve) => {
      const el = document.createElement("div");
      el.className = `toast ${type}`;
      el.setAttribute("role", actions ? "alertdialog" : "status");
      const dot = document.createElement("i");
      dot.className = "dot";
      const msg = document.createElement("div");
      msg.className = "msg";
      msg.textContent = text;
      el.append(dot, msg);

      let timer = 0;
      const close = (value) => {
        clearTimeout(timer);
        el.classList.add("out");
        setTimeout(() => el.remove(), 220);
        resolve(value);
      };
      if (actions) {
        actions.forEach((a) => {
          const b = document.createElement("button");
          b.type = "button";
          b.className = `btn${a.primary ? " primary" : ""}`;
          b.textContent = a.label;
          b.addEventListener("click", () => close(a.value));
          el.appendChild(b);
        });
      } else {
        const x = document.createElement("button");
        x.type = "button";
        x.className = "x";
        x.setAttribute("aria-label", "Dismiss");
        x.textContent = "×";
        x.addEventListener("click", () => close(null));
        el.appendChild(x);
        timer = setTimeout(() => close(null), duration);
      }
      toastHost.appendChild(el);
    });
  }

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
        if (!automatic) toast(`Cryp3d is up to date (v${info.current_version}).`, { type: "ok" });
        return;
      }
      if (!info.asset_name) {
        throw new Error("A Windows .exe installer was not found in the latest GitHub release.");
      }
      const install = await toast(
        `Update available: v${info.latest_version} (installed: v${info.current_version}). Cryp3d will close while the installer runs.`,
        { actions: [{ label: "Later", value: false }, { label: "Install now", value: true, primary: true }] }
      );
      if (install) {
        updateButton.textContent = "Installing…";
        await invoke("install_latest_update");
      }
    } catch (error) {
      console.error("Update check failed:", error);
      updateButton.textContent = "Update error";
      if (!automatic) toast(`Could not check/install updates: ${error}`, { type: "err", duration: 7000 });
    } finally {
      checkingUpdates = false;
      updateButton.disabled = false;
      if (updateButton.textContent === "Checking…") updateButton.textContent = "Check updates";
    }
  }

  updateButton.addEventListener("click", () => checkForUpdates(false));
  // Check once on startup; users can also trigger a check manually.
  window.setTimeout(() => checkForUpdates(true), 1800);


  // ---------- Roblox presence (informational only; no process attachment) ----------
  const robloxStatus = document.getElementById("roblox-status");
  async function refreshRobloxStatus() {
    if (!invoke || !robloxStatus) return;
    try {
      const status = await invoke("get_roblox_status");
      const state = !status.supported ? "unsupported" : status.running ? "open" : "closed";
      const label = !status.supported ? "Roblox: N/A" : status.running ? "Roblox: OPEN" : "Roblox: CLOSED";
      robloxStatus.dataset.state = state;
      robloxStatus.lastElementChild.textContent = label;
      robloxStatus.title = status.supported
        ? "Detects whether RobloxPlayerBeta.exe is running. No game memory or data is accessed."
        : "Roblox process detection is currently supported on Windows only.";
    } catch (error) {
      console.error("Roblox status check failed:", error);
      robloxStatus.dataset.state = "error";
      robloxStatus.lastElementChild.textContent = "Roblox: ERROR";
      robloxStatus.title = String(error);
    }
  }
  refreshRobloxStatus();
  // A lightweight native process snapshot every 5 seconds; pause checks while
  // the app is hidden/minimized and refresh immediately when it becomes visible.
  window.setInterval(() => {
    if (!document.hidden) refreshRobloxStatus();
  }, 5000);
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden) refreshRobloxStatus();
  });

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
