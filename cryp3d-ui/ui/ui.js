/* Cryp3d interface — UI-only components with local visual state.
   Nothing here talks to Roblox or any external process. */
(() => {
  "use strict";

  const tauri = window.__TAURI__, invoke = tauri && tauri.core ? tauri.core.invoke : null;

  // ---------- State (persisted locally) ----------
  const STORE = "cryp3d.ui.v1", CONFIGS = "cryp3d.ui.configs", TAB = "cryp3d.ui.tab";
  const DEFAULTS = {
    "aim.on": false, "aim.smooth": 50, "aim.stick": 40, "aim.mode": "rmb", "aim.wall": true, "aim.predict": false,
    "trig.on": false, "trig.react": 120, "trig.wall": true, "trig.mode": "rmb",
    "sil.on": false, "sil.showFov": false, "sil.fov": 90, "sil.hit": 75,
    "dl.on": false, "dl.stick": 50, "dl.react": 150,
    "esp.on": false, "esp.boxes": true, "esp.tracers": false, "esp.chams": false, "esp.life": true,
    "av.spin": true,
    "str.on": false, "str.amt": 35,
    "sky.on": false, "sky.id": "", "sky.view": "current", "sky.time": "day",
    "vis.skin": false, "cfg.preset": "", "os.mode": "",
    "fly.on": false, "fly.speed": 35, "noclip.on": false,
    "rage.on": false, "rage.speed": 50, "rage.tornado": false, "rage.behind": false,
    "whitelist": [],
  };
  const RANGE = { // key: [min, max, unit]
    "aim.smooth": [1, 100, "%"], "aim.stick": [1, 100, "%"], "trig.react": [0, 500, " ms"],
    "sil.fov": [10, 360, "°"], "sil.hit": [0, 100, "%"], "dl.stick": [1, 100, "%"], "dl.react": [0, 500, " ms"],
    "str.amt": [0, 100, "%"], "fly.speed": [1, 100, "%"], "rage.speed": [1, 100, "%"],
  };
  const read = (k) => { try { return JSON.parse(localStorage.getItem(k)); } catch { return null; } };
  const write = (k, v) => { try { localStorage.setItem(k, JSON.stringify(v)); } catch { /* storage unavailable */ } };
  const S = { ...DEFAULTS, whitelist: [] };
  const apply = (src) => Object.keys(DEFAULTS).forEach((k) => {
    if (!src) return;
    if (k === "whitelist") {
      if (Array.isArray(src[k])) S[k] = src[k].filter((x) => typeof x === "string" && x.trim().length > 0);
    } else if (typeof src[k] === typeof DEFAULTS[k]) {
      S[k] = src[k];
    }
  });
  apply(read(STORE));
  const save = () => write(STORE, S);

  // ---------- Icons ----------
  const svg = (d) => `<svg viewBox="0 0 16 16" aria-hidden="true">${d}</svg>`;
  const IC = {
    aim: svg('<circle cx="8" cy="8" r="5"/><path d="M8 1v3M8 12v3M1 8h3M12 8h3"/>'),
    bolt: svg('<path d="M9 1.5 3.5 9H8l-1 5.5L12.5 7H8z"/>'),
    eye: svg('<path d="M1 8s2.6-4.5 7-4.5S15 8 15 8s-2.6 4.5-7 4.5S1 8 1 8z"/><circle cx="8" cy="8" r="2"/>'),
    skull: svg('<path d="M3 7a5 5 0 0 1 10 0v2.5l-1.5 1V13h-7v-2.5L3 9.5z"/><path d="M6 8.2v.1M10 8.2v.1"/>'),
    esp: svg('<rect x="3" y="2" width="10" height="12" rx="1.5" stroke-dasharray="2 2"/><circle cx="8" cy="6" r="1.6"/><path d="M5.5 11.5c.5-1.5 1.5-2 2.5-2s2 .5 2.5 2"/>'),
    cube: svg('<path d="M8 1.5 14 5v6L8 14.5 2 11V5zM2 5l6 3.5L14 5M8 8.5v6"/>'),
    stretch: svg('<path d="M2 8h12M2 8l2.5-2.5M2 8l2.5 2.5M14 8l-2.5-2.5M14 8l-2.5 2.5"/>'),
    sky: svg('<path d="M4.5 12a3 3 0 0 1 .3-6 4 4 0 0 1 7.6 1.2A2.4 2.4 0 0 1 12 12z"/>'),
    brush: svg('<path d="M3 13c1.5 0 2.5-.5 2.5-2L12 4.5 11.5 4 5 10.5C3.5 10.5 3 11.5 3 13zM10.5 3l2.5 2.5"/>'),
    lock: svg('<rect x="3" y="7" width="10" height="7" rx="1.5"/><path d="M5.5 7V5a2.5 2.5 0 0 1 5 0"/>'),
    save: svg('<path d="M3 2.5h8l2 2V13.5H3zM5.5 2.5V6h5V2.5M5.5 13.5V9.5h5v4"/>'),
    upload: svg('<path d="M8 11V3M4.5 6.5 8 3l3.5 3.5M3 13h10"/>'),
    folder: svg('<path d="M2 4.5h4l1.5 1.5H14V12.5H2z"/>'),
    back: svg('<path d="M10 3 5 8l5 5"/>'),
    image: svg('<rect x="2" y="3" width="12" height="10" rx="1.5"/><circle cx="6" cy="7" r="1"/><path d="m3 12 3.5-3 3 2.5 2-1.5 2.5 2"/>'),
    cfg: svg('<path d="M2 4.5h7M12 4.5h2M2 11.5h2M7 11.5h7"/><circle cx="10.5" cy="4.5" r="1.5"/><circle cx="5.5" cy="11.5" r="1.5"/>'),
  };

  // ---------- Reusable components ----------
  const sw = (k, label, attrs = "") =>
    `<button type="button" class="sw" role="switch" data-key="${k}" aria-label="${label}" ${attrs}><i></i></button>`;
  const row = (label, control, sub = "") =>
    `<div class="row"><div class="lbl">${label}${sub ? `<small>${sub}</small>` : ""}</div>${control}</div>`;
  const toggleRow = (k, label, sub) => row(label, sw(k, label), sub);
  const slider = (k, label, sub) => {
    const [a, b] = RANGE[k];
    return row(label, `<div class="sl"><input type="range" min="${a}" max="${b}" step="1" data-key="${k}" aria-label="${label}"><output data-out="${k}"></output></div>`, sub);
  };
  const seg = (k, label, opts) => row(label,
    `<div class="seg" role="group" aria-label="${label}" data-key="${k}">${opts.map(([v, t]) => `<button type="button" data-v="${v}">${t}</button>`).join("")}</div>`);
  const MODES = [["rmb", "Right Mouse"], ["always", "Always"]];
  const exp = (k, inner) => `<div class="exp" data-expand="${k}"><div>${inner}</div></div>`;
  const badge = (t, c = "") => `<span class="badge ${c}">${t}</span>`;
  const card = ({ icon, title, desc, key, body, gate = true, cls = "", head = "" }) => `
    <article class="card ${cls}">
      <header class="card-h"><span class="ico">${IC[icon]}</span>
        <div class="ttl"><span class="ttl-line">${title}${head}</span><small>${desc}</small></div>${key ? sw(key, title) : ""}</header>
      <div class="card-b" ${key && gate ? `data-gate="${key}"` : ""}>${body}</div>
    </article>`;
  const col = (...c) => `<div class="col">${c.join("")}</div>`;

  // ---------- 3D avatar (CSS 3D, no external assets) ----------
  const cube = (cls, x, y, w, h, d) =>
    `<div class="cube ${cls}" style="left:${x}px;top:${y}px;--w:${w}px;--h:${h}px;--d:${d}px"><b class="f"></b><b class="k"></b><b class="r"></b><b class="l"></b><b class="t"></b><b class="m"></b></div>`;
  const avatar = `
    <div class="stage" id="stage">
      <div class="floor"></div>
      ${badge("Live preview", "tag")}
      <div class="tools"><button type="button" class="btn ghost" id="av-spin" style="height:24px;padding:0 9px">Auto-rotate</button></div>
      <div class="av-wrap"><div class="bob">
        <div class="av"><div class="spin" id="spin">
          ${cube("head", 38, 0, 36, 36, 36)}${cube("body", 28, 38, 56, 56, 28)}
          ${cube("arm", 1, 38, 26, 56, 28)}${cube("arm", 85, 38, 26, 56, 28)}
          ${cube("leg", 29, 96, 27, 54, 28)}${cube("leg", 56, 96, 27, 54, 28)}
        </div></div>
        <div class="esp"><div class="esp-box"></div><div class="esp-name">Player_01<em>82 studs</em></div><div class="esp-life"><i></i></div><div class="esp-trace"></div></div>
        <div class="shadow"></div>
      </div></div>
      <div class="legend"><span data-lg="boxes">Boxes</span><span data-lg="tracers">Tracers</span><span data-lg="chams">Chams</span><span data-lg="life">Life</span></div>
    </div>`;

  // ---------- Sky preview ----------
  const skyPreview = `
    <div class="sky" id="sky" data-time="day" data-view="current" data-custom="none">
      <div class="stars"></div><div class="orb"></div>
      <div class="cloud c1"></div><div class="cloud c2"></div><div class="cloud c3"></div>
      <svg class="hills" viewBox="0 0 400 80" preserveAspectRatio="none"><path d="M0 80V46C40 20 80 30 120 44s70-18 110-14 70 24 110 12c26-8 44-4 60 0V80z"/></svg>
      <div class="sky-layer sky-img" id="sky-img"></div>
      <div class="sky-layer sky-id"><div>Asset ID<b id="sky-id-txt"></b><span style="color:rgba(255,255,255,.6)">Placeholder preview</span></div></div>
      <div class="sky-layer sky-empty"><div>${IC.image}<br>No custom sky selected<br><span style="opacity:.7">Enter an asset ID or upload an image</span></div></div>
    </div>`;

  // ---------- Presets (visual data only) ----------
  const PRESETS = {
    legit: { name: "LEGIT", cls: "legit", desc: "Subtle, human-looking profile with soft values and minimal overlays.",
      v: { "aim.on": true, "aim.smooth": 72, "aim.stick": 35, "aim.mode": "rmb", "aim.wall": true, "aim.predict": false, "trig.on": true, "trig.react": 140, "trig.wall": true, "trig.mode": "rmb",
        "sil.on": false, "sil.showFov": false, "sil.fov": 40, "sil.hit": 60, "dl.on": false, "dl.stick": 30, "dl.react": 200,
        "esp.on": true, "esp.boxes": true, "esp.tracers": false, "esp.chams": false, "esp.life": true, "vis.skin": false } },
    rage: { name: "RAGE", cls: "rage", desc: "Maximum-intensity profile: aggressive values with every overlay enabled.",
      v: { "aim.on": true, "aim.smooth": 8, "aim.stick": 90, "aim.mode": "always", "aim.wall": false, "aim.predict": true, "trig.on": true, "trig.react": 15, "trig.wall": false, "trig.mode": "always",
        "sil.on": true, "sil.showFov": true, "sil.fov": 180, "sil.hit": 100, "dl.on": true, "dl.stick": 85, "dl.react": 20,
        "esp.on": true, "esp.boxes": true, "esp.tracers": true, "esp.chams": true, "esp.life": true, "vis.skin": true } },
  };
  const modeName = (m) => (m === "rmb" ? "Right Mouse" : "Always");
  const groups = (p) => [
    ["Combat", [
      ["Aimbot", p["aim.on"], `Smooth ${p["aim.smooth"]}% · Stick ${p["aim.stick"]}% · ${modeName(p["aim.mode"])}${p["aim.predict"] ? " · Predict" : ""}`],
      ["Triggerbot", p["trig.on"], `${p["trig.react"]} ms · ${modeName(p["trig.mode"])}`],
      ["Silent Aim", p["sil.on"], `FOV ${p["sil.fov"]}° · Hit ${p["sil.hit"]}%`],
      ["Death Lock", p["dl.on"], `Stick ${p["dl.stick"]}% · ${p["dl.react"]} ms`]]],
    ["Players", [["ESP", p["esp.on"], ["boxes", "tracers", "chams", "life"].filter((o) => p["esp." + o]).join(" · ") || "—"]]],
    ["Visuals", [["Skin Changer", p["vis.skin"], ""]]],
  ];

  // ---------- Templates per tab ----------
  const combat = col(
    card({ icon: "aim", title: "Aimbot", desc: "Targeting assist interface", key: "aim.on",
      body: slider("aim.smooth", "Smoothness") + slider("aim.stick", "Stickiness") + seg("aim.mode", "Activation", MODES) + toggleRow("aim.wall", "Wall Check") + toggleRow("aim.predict", "Predict", "Predicts target movement") }),
    card({ icon: "bolt", title: "Triggerbot", desc: "Reaction timing interface", key: "trig.on",
      body: slider("trig.react", "Reaction Time") + toggleRow("trig.wall", "Wall Check") + seg("trig.mode", "Activation", MODES) })
  ) + col(
    card({ icon: "eye", title: "Silent Aim", desc: "Accuracy configuration", key: "sil.on",
      body: toggleRow("sil.showFov", "Show FOV control", "Visibility of the FOV setting") + exp("sil.showFov", slider("sil.fov", "FOV")) + slider("sil.hit", "Hit Chance") }),
    card({ icon: "skull", title: "Death Lock", desc: "Lock behaviour tuning", key: "dl.on",
      body: slider("dl.stick", "Stickiness") + slider("dl.react", "Reaction Time") })
  );

  const players = col(
    card({ icon: "esp", title: "ESP", desc: "Player overlay options", key: "esp.on", gate: false,
      body: exp("esp.on", `<div class="chk-grid">${[["boxes", "Boxes"], ["tracers", "Tracers"], ["chams", "Chams"], ["life", "Life"]]
        .map(([k, l]) => `<button type="button" class="chk" role="checkbox" data-key="esp.${k}">${l}</button>`).join("")}</div>
        <div class="note">Toggle options to see them applied to the preview.</div>`) })
  ) + col(
    `<article class="card grow"><header class="card-h"><span class="ico">${IC.cube}</span><div class="ttl"><span class="ttl-line">Avatar Preview</span><small>Interactive 3D placeholder model</small></div></header>${avatar}</article>`
  );

  const world = col(
    card({ icon: "stretch", title: "Stretch Resolution", desc: "Applies stretched display mode while Roblox is focused", key: "str.on",
      body: `<div class="stretch-demo"><i id="str-demo"></i></div>` + slider("str.amt", "Stretch Amount") }),
    card({ icon: "sky", title: "Custom Sky", desc: "Modifies Roblox PlatformContent skybox textures (with backup)", key: "sky.on",
      body: `<div class="inline"><input class="input" id="sky-id" data-key="sky.id" inputmode="numeric" maxlength="19" placeholder="Asset ID (e.g. 1234567890)" aria-label="Asset ID"><button type="button" class="btn primary" id="sky-apply">Apply</button></div>
        <label class="drop" id="drop" tabindex="0"><span class="thumb" id="up-thumb">${IC.upload}</span>
          <span class="nm" id="up-name">Upload image<small>PNG, JPG or WEBP · or drop a file</small></span>
          <button type="button" class="btn" id="up-clear" hidden>Clear</button>
          <input type="file" id="up-file" accept="image/png,image/jpeg,image/webp" hidden></label>
        <div class="fb" id="sky-fb"></div>` })
  ) + col(
    `<article class="card grow"><header class="card-h"><span class="ico">${IC.sky}</span><div class="ttl"><span class="ttl-line">Sky Preview</span><small>Current and custom sky</small></div></header>
      ${skyPreview}
      <div class="sky-bar"><div class="seg" data-key="sky.view">${[["current", "Current"], ["custom", "Custom"]].map(([v, t]) => `<button type="button" data-v="${v}">${t}</button>`).join("")}</div>
        <div class="seg" data-key="sky.time">${[["day", "Day"], ["dusk", "Dusk"], ["night", "Night"]].map(([v, t]) => `<button type="button" data-v="${v}">${t}</button>`).join("")}</div></div></article>`
  );

  const visuals = `<div class="col span2">${
    card({ icon: "brush", title: "Skin Changer", desc: "Unlocker All · cosmetic unlock module", key: "vis.skin", cls: "beta-card",
      head: badge("Beta", "beta") + `<span class="badge" id="skin-status"></span>`,
      body: `<div class="note" style="padding-top:2px;font-size:11px">This module is still in beta and may change. This switch only changes the interface state.</div>` })
  }</div>`;

  const others = col(
    card({ icon: "bolt", title: "Movement", desc: "Flight & collision controls",
      body: toggleRow("fly.on", "Fly", "WASD + Space/Ctrl flight") + exp("fly.on", slider("fly.speed", "Speed")) + toggleRow("noclip.on", "Noclip", "Pass through parts") })
  ) + col(
    card({ icon: "skull", title: "Rage Bot", desc: "Aggressive movement & spin controls", key: "rage.on", gate: false,
      body: exp("rage.on", slider("rage.speed", "Speed") + toggleRow("rage.tornado", "Tornado", "Spin & orbit around target") + toggleRow("rage.behind", "Behind people", "Stay behind closest person")) })
  );

  const executor = "";

  const config = col(
    card({ icon: "save", title: "Save Your Config", desc: "Saved as a .c3d file in the app config folder",
      body: `<div class="inline"><input class="input" id="cfg-name" maxlength="24" placeholder="Config name" aria-label="Config name"><button type="button" class="btn primary" id="cfg-save">Save</button></div>
        <div class="fb" id="cfg-fb"></div><div class="chips" id="cfg-list"></div>` }),
    card({ icon: "folder", title: "Import Your Config", desc: "Load a .json or .c3d file into the interface",
      body: `<div class="inline"><button type="button" class="btn" id="imp-pick">${IC.upload}Choose file</button><span class="lbl" id="imp-name" style="flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">No file selected</span>
        <button type="button" class="btn primary" id="imp-go">Import</button><input type="file" id="imp-file" accept=".json,.c3d" hidden></div><div class="fb" id="imp-fb"></div>` }),
    card({ icon: "lock", title: "Whitelist", desc: "Select a player to exclude from all features; click again to restore",
      body: `<div class="note" id="wl-hint" style="padding:0 0 8px">Attach to Roblox to see server players.</div><div class="chk-grid" id="wl-list"></div>` })
  ) + `<div class="col"><article class="card grow"><div class="pc" id="pc"></div></article></div>`;

  // ---------- Mount ----------
  const mount = { combat, players, world, visuals, others, executor, config };
  Object.entries(mount).forEach(([k, html]) => { document.getElementById(`panel-${k}`).innerHTML = html; });

  // ---------- Sync state -> DOM ----------
  let skyURL = "", skyFile = "";
  const $ = (s, r = document) => r.querySelector(s);
  function sync() {
    document.querySelectorAll("[data-key]").forEach((el) => {
      const k = el.dataset.key, v = S[k];
      if (el.matches(".sw, .chk")) el.setAttribute("aria-checked", String(!!v));
      else if (el.matches('input[type="range"]')) {
        el.value = v; el.style.setProperty("--p", `${((v - el.min) / (el.max - el.min)) * 100}%`);
        const o = $(`[data-out="${k}"]`); if (o) o.textContent = v + RANGE[k][2];
      } else if (el.matches(".seg, .tiles")) el.querySelectorAll("button").forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.v === v)));
      else if (el.matches("input.input") && el.value !== v) el.value = v;
    });
    document.querySelectorAll("[data-gate]").forEach((el) => {
      const on = S[el.dataset.gate]; el.classList.toggle("dim", !on); el.toggleAttribute("inert", !on);
    });
    document.querySelectorAll("[data-expand]").forEach((el) => {
      const on = S[el.dataset.expand]; el.classList.toggle("open", on); el.toggleAttribute("inert", !on);
    });
    // Avatar / ESP preview
    const stage = $("#stage"), esp = S["esp.on"];
    ["boxes", "tracers", "chams", "life"].forEach((o) => {
      const on = esp && S["esp." + o];
      stage.classList.toggle("on-" + o, on);
      $(`[data-lg="${o}"]`).classList.toggle("on", on);
    });
    $("#spin").classList.toggle("chams", esp && S["esp.chams"]);
    $("#spin").classList.toggle("paused", !S["av.spin"]);
    $("#av-spin").style.opacity = S["av.spin"] ? 1 : .55;
    // World
    $("#str-demo").style.transform = `scaleX(${1 + (S["str.amt"] / 100) * (S["str.on"] ? 1.4 : 0)})`;
    const sky = $("#sky"), hasId = S["sky.id"].length > 0;
    sky.dataset.time = S["sky.time"]; sky.dataset.view = S["sky.view"];
    sky.dataset.custom = skyURL ? "img" : hasId ? "id" : "none";
    $("#sky-id-txt").textContent = S["sky.id"];
    // Visuals
    const st = $("#skin-status"); st.textContent = S["vis.skin"] ? "Enabled" : "Disabled"; st.classList.toggle("on", S["vis.skin"]);
    const osPill = $("#os-mode");
    if (osPill) {
      const mode = S["os.mode"] === "win11" ? "win11" : "win10";
      osPill.querySelectorAll("button").forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.os === mode)));
    }
    renderWhitelist();
    renderPresetCards();
    if (invoke) invoke("sync_settings", { config: S }).catch((err) => console.error("sync_settings failed:", err));
  }
  const set = (k, v) => { S[k] = v; save(); sync(); };

  const osPill = $("#os-mode");
  if (osPill) {
    osPill.addEventListener("click", (e) => {
      const b = e.target.closest("button[data-os]");
      if (b) set("os.mode", b.dataset.os);
    });
  }

  // ---------- Delegated interactions ----------
  document.addEventListener("click", (e) => {
    const t = e.target.closest(".sw[data-key], .chk[data-key]");
    if (t && !t.disabled) return set(t.dataset.key, !S[t.dataset.key]);
    const b = e.target.closest(".seg button, .tiles button");
    if (b) set(b.parentElement.dataset.key, b.dataset.v);
  });
  document.addEventListener("input", (e) => {
    const el = e.target;
    if (el.matches('input[type="range"][data-key]')) { S[el.dataset.key] = Number(el.value); save(); sync(); }
    else if (el.id === "sky-id") { el.value = el.value.replace(/\D/g, ""); set("sky.id", el.value); }
  });
  $("#av-spin").addEventListener("click", () => set("av.spin", !S["av.spin"]));

  // Button feedback helper
  const flash = (btn, text, cls, ms = 1600) => {
    const orig = btn.dataset.orig || btn.innerHTML; btn.dataset.orig = orig;
    btn.innerHTML = text; btn.classList.add(cls);
    clearTimeout(btn._t); btn._t = setTimeout(() => { btn.innerHTML = orig; btn.classList.remove(cls); }, ms);
  };
  const say = (el, text, cls = "") => { el.textContent = text; el.className = `fb ${cls}`; };

  // ---------- Custom sky upload & apply ----------
  const fileIn = $("#up-file"), drop = $("#drop");
  let skyFileBytes = null;
  async function applySkyToRoblox() {
    if (!invoke) return;
    const fb = $("#sky-fb");
    try {
      let msg = "";
      if (!S["sky.on"]) {
        msg = await invoke("restore_custom_sky");
      } else if (skyFileBytes) {
        msg = await invoke("apply_custom_sky_bytes", { bytes: skyFileBytes });
      } else if (S["sky.id"].length > 0) {
        msg = await invoke("apply_custom_sky_id", { assetId: S["sky.id"] });
      } else {
        return say(fb, "Upload an image or enter an Asset ID first.", "err");
      }
      say(fb, msg, "ok");
    } catch (err) {
      say(fb, String(err), "err");
    }
  }
  async function setSkyFile(f) {
    if (!f || !/^image\/(png|jpe?g|webp)$/.test(f.type)) return;
    if (skyURL) URL.revokeObjectURL(skyURL);
    skyURL = URL.createObjectURL(f); skyFile = f.name;
    skyFileBytes = Array.from(new Uint8Array(await f.arrayBuffer()));
    $("#sky-img").style.backgroundImage = `url("${skyURL}")`;
    $("#up-thumb").style.backgroundImage = `url("${skyURL}")`; $("#up-thumb").innerHTML = "";
    $("#up-name").innerHTML = `${f.name.replace(/</g, "&lt;")}<small>${(f.size / 1024).toFixed(0)} KB</small>`;
    $("#up-clear").hidden = false; set("sky.view", "custom");
    if (S["sky.on"]) applySkyToRoblox();
  }
  function clearSky(e) {
    e.preventDefault(); e.stopPropagation();
    if (skyURL) URL.revokeObjectURL(skyURL);
    skyURL = ""; skyFile = ""; skyFileBytes = null; fileIn.value = "";
    $("#sky-img").style.backgroundImage = ""; $("#up-thumb").style.backgroundImage = ""; $("#up-thumb").innerHTML = IC.upload;
    $("#up-name").innerHTML = "Upload image<small>PNG, JPG or WEBP · or drop a file</small>"; $("#up-clear").hidden = true; sync();
    if (invoke) invoke("restore_custom_sky").then((m) => say($("#sky-fb"), m, "ok")).catch(() => {});
  }
  $("#sky-apply").addEventListener("click", () => { if (!S["sky.on"]) set("sky.on", true); applySkyToRoblox(); });
  document.addEventListener("click", (e) => {
    const swBtn = e.target.closest('.sw[data-key="sky.on"]');
    if (swBtn) setTimeout(() => applySkyToRoblox(), 20);
  });
  fileIn.addEventListener("change", () => setSkyFile(fileIn.files[0]));
  $("#up-clear").addEventListener("click", clearSky);
  drop.addEventListener("keydown", (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); fileIn.click(); } });
  ["dragenter", "dragover"].forEach((n) => drop.addEventListener(n, (e) => { e.preventDefault(); drop.classList.add("over"); }));
  ["dragleave", "drop"].forEach((n) => drop.addEventListener(n, (e) => { e.preventDefault(); drop.classList.remove("over"); }));
  drop.addEventListener("drop", (e) => setSkyFile(e.dataTransfer.files[0]));

  // ---------- Whitelist ----------
  let serverPlayers = [];
  let wlAttached = false;
  function renderWhitelist() {
    const listEl = $("#wl-list"), hintEl = $("#wl-hint");
    if (!listEl || !hintEl) return;
    const wl = Array.isArray(S.whitelist) ? S.whitelist : [];
    const seen = new Set();
    const names = [];
    [...serverPlayers, ...wl].forEach((n) => {
      const k = n.toLowerCase();
      if (!seen.has(k)) { seen.add(k); names.push(n); }
    });
    names.sort((a, b) => a.localeCompare(b));
    if (!names.length) {
      hintEl.textContent = wlAttached ? "No other players in server." : "Attach to Roblox to see server players.";
      listEl.innerHTML = "";
      return;
    }
    hintEl.textContent = wl.length ? `Whitelisted (${wl.length}): click to restore.` : "Click a player to whitelist them.";
    listEl.innerHTML = names.map((n) => {
      const on = wl.some((w) => w.toLowerCase() === n.toLowerCase());
      return `<button type="button" class="chk" role="checkbox" aria-checked="${on}" data-wl="${encodeURIComponent(n)}">${n.replace(/</g, "&lt;")}</button>`;
    }).join("");
  }
  window.addEventListener("cryp3d:engine-status", (e) => {
    const eng = e.detail;
    wlAttached = Boolean(eng && eng.attached);
    serverPlayers = eng && Array.isArray(eng.players) ? eng.players : [];
    renderWhitelist();
  });
  $("#wl-list").addEventListener("click", (e) => {
    const b = e.target.closest("[data-wl]");
    if (!b) return;
    const name = decodeURIComponent(b.dataset.wl);
    const wl = Array.isArray(S.whitelist) ? [...S.whitelist] : [];
    const idx = wl.findIndex((w) => w.toLowerCase() === name.toLowerCase());
    if (idx >= 0) wl.splice(idx, 1);
    else wl.push(name);
    set("whitelist", wl);
    renderWhitelist();
  });

  // ---------- Config: save / import ----------
  // Configs are saved as .c3d files in the app config folder (Tauri); in a plain browser they fall back to localStorage.
  const store = {
    async list() { return invoke ? invoke("list_configs") : Object.keys(read(CONFIGS) || {}); },
    async save(n, d) { if (invoke) return invoke("save_config", { name: n, data: JSON.stringify(d) }); const a = read(CONFIGS) || {}; a[n] = d; write(CONFIGS, a); },
    async load(n) { return invoke ? JSON.parse(await invoke("load_config", { name: n })) : (read(CONFIGS) || {})[n]; },
  };
  async function renderSaved() {
    let names = []; try { names = (await store.list()).slice(-6); } catch { /* no saved configs */ }
    $("#cfg-list").innerHTML = names.map((n) => `<button type="button" class="chip" data-load="${encodeURIComponent(n)}">${n.replace(/</g, "&lt;")}</button>`).join("");
  }
  $("#cfg-save").addEventListener("click", async (e) => {
    const btn = e.currentTarget, name = $("#cfg-name").value.trim(), fb = $("#cfg-fb");
    if (!name) return say(fb, "Enter a name for your config.", "err");
    try { await store.save(name, { ...S }); } catch (err) { say(fb, String(err), "err"); return flash(btn, "Error", "err"); }
    say(fb, `“${name}” saved.`, "ok"); flash(btn, "Saved ✓", "ok"); renderSaved();
  });
  $("#cfg-list").addEventListener("click", async (e) => {
    const c = e.target.closest("[data-load]"); if (!c) return;
    const n = decodeURIComponent(c.dataset.load);
    try { apply(await store.load(n)); save(); sync(); say($("#cfg-fb"), `“${n}” loaded.`, "ok"); }
    catch (err) { say($("#cfg-fb"), String(err), "err"); }
  });
  let importFile = null;
  $("#imp-pick").addEventListener("click", () => $("#imp-file").click());
  $("#imp-file").addEventListener("change", (e) => {
    importFile = e.target.files[0] || null;
    $("#imp-name").textContent = importFile ? importFile.name : "No file selected"; say($("#imp-fb"), "");
  });
  $("#imp-go").addEventListener("click", async (e) => {
    const fb = $("#imp-fb"), btn = e.currentTarget;
    if (!importFile) { say(fb, "Select a config file first.", "err"); return flash(btn, "No file", "err"); }
    if (!/\.(json|c3d)$/i.test(importFile.name)) { say(fb, "Unsupported file type. Use .json or .c3d.", "err"); return flash(btn, "Error", "err"); }
    try {
      const data = JSON.parse(await importFile.text());
      if (!data || typeof data !== "object") throw new Error("shape");
      apply(data); save(); sync(); say(fb, `Imported ${importFile.name}.`, "ok"); flash(btn, "Imported ✓", "ok");
    } catch { say(fb, "This file is not a valid Cryp3d config.", "err"); flash(btn, "Invalid", "err"); }
  });

  // ---------- Pre-configurations ----------
  const pc = $("#pc");
  let detail = null, pcSig = "";
  const presetCards = () => `
    <div class="pre-h">PRE-CONFIGURATIONS</div><div class="pre-sub">Choose a profile to preview its settings.</div>
    <div class="pre-list">${Object.entries(PRESETS).map(([id, p]) => `
      <div class="pcard ${S["cfg.preset"] === id ? "sel" : ""}" role="button" tabindex="0" data-open="${id}">
        <h4>${badge(p.name, p.cls)} ${p.name === "LEGIT" ? "Legit" : "Rage"}</h4><p>${p.desc}</p>
        <div class="cats"><span>Combat</span><span>Players</span><span>Visuals</span></div>
        <div class="foot"><span>Click to preview</span><button type="button" class="btn ${S["cfg.preset"] === id ? "ok" : ""}" data-select="${id}">${S["cfg.preset"] === id ? "Selected ✓" : "Select"}</button></div>
      </div>`).join("")}</div>`;
  const presetDetail = (id) => {
    const p = PRESETS[id];
    return `<div class="pre-h"><button type="button" class="btn ghost" data-back aria-label="Back">${IC.back}Back</button>${badge(p.name, p.cls)}<span style="flex:1"></span></div>
      <div class="pre-sub">${p.desc} Preview only.</div>
      <div class="pdetail">${groups(p.v).map(([g, rows]) => `<div class="pgroup"><div class="lbl-sm" style="padding-top:0">${g}</div>${rows.map(([n, on, d]) =>
        `<div class="prow"><span class="n">${n}</span><span class="pill ${on ? "on" : ""}">${on ? "ON" : "OFF"}</span><span class="d">${d}</span></div>`).join("")}</div>`).join("")}</div>
      <div class="pfoot"><div class="fb" id="pre-fb"></div><button type="button" class="btn primary" data-select="${id}">${S["cfg.preset"] === id ? "Selected ✓" : "Select"}</button></div>`;
  };
  function renderPresetCards() {
    const sig = `${detail}|${S["cfg.preset"]}`; if (sig === pcSig) return; pcSig = sig;
    pc.innerHTML = detail ? presetDetail(detail) : presetCards();
  }
  function selectPreset(id) {
    apply(PRESETS[id].v); S["cfg.preset"] = id; save(); sync();
    const fb = $("#pre-fb"); if (fb) say(fb, `${PRESETS[id].name} applied to the interface (visual state only).`, "ok");
  }
  pc.addEventListener("click", (e) => {
    const s = e.target.closest("[data-select]"); if (s) { e.stopPropagation(); return selectPreset(s.dataset.select); }
    if (e.target.closest("[data-back]")) { detail = null; return renderPresetCards(); }
    const o = e.target.closest("[data-open]"); if (o) { detail = o.dataset.open; renderPresetCards(); }
  });
  pc.addEventListener("keydown", (e) => {
    const o = e.target.closest("[data-open]"); if (o && e.key === "Enter") { detail = o.dataset.open; renderPresetCards(); }
  });

  // ---------- Boot ----------
  renderSaved(); sync();
  if (invoke && !S["os.mode"]) {
    invoke("get_windows_mode").then((m) => {
      if (!S["os.mode"] && (m === "win10" || m === "win11")) set("os.mode", m);
    }).catch(() => {});
  }
  const tab = read(TAB); if (typeof tab === "string") $(`.tab[data-tab="${tab}"]`)?.click();
  document.querySelectorAll(".tab").forEach((t) => t.addEventListener("click", () => write(TAB, t.dataset.tab)));
})();
