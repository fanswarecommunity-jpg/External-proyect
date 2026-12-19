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
