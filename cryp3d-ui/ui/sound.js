/* Cryp3d UI sounds — synthesized with the Web Audio API (no audio files needed). */
(() => {
  "use strict";
  const KEY = "cryp3d.ui.sound";
  let enabled = true;
  try { enabled = JSON.parse(localStorage.getItem(KEY)) !== false; } catch { /* default on */ }

  let ctx = null;
  const audio = () => {
    if (!ctx) { const AC = window.AudioContext || window.webkitAudioContext; if (!AC) return null; ctx = new AC(); }
    if (ctx.state === "suspended") ctx.resume();
    return ctx;
  };

  // One short synthesized note: frequency (optionally sliding to `to`), duration in s, delay in s.
  function tone(freq, dur, { type = "sine", vol = 0.12, to = null, delay = 0 } = {}) {
    if (!enabled) return;
    const c = audio(); if (!c) return;
    const t = c.currentTime + delay;
    const osc = c.createOscillator(), g = c.createGain();
    osc.type = type;
    osc.frequency.setValueAtTime(freq, t);
    if (to) osc.frequency.exponentialRampToValueAtTime(to, t + dur);
    g.gain.setValueAtTime(0.0001, t);
    g.gain.exponentialRampToValueAtTime(vol, t + 0.008);
    g.gain.exponentialRampToValueAtTime(0.0001, t + dur);
    osc.connect(g).connect(c.destination);
    osc.start(t); osc.stop(t + dur + 0.02);
  }

  // Sampled click (ui/sounds/menu-click.mp3) for tabs, minimize and close.
  let clip = null;
  fetch("sounds/menu-click.mp3")
    .then((r) => r.arrayBuffer())
    .then((buf) => { const c = audio(); return c && c.decodeAudioData(buf); })
    .then((decoded) => { clip = decoded || null; })
    .catch(() => { /* falls back to the synthesized blip */ });
  function playClip(vol = 0.7) {
    if (!enabled) return;
    const c = audio(); if (!c) return;
    if (!clip) return tone(520, 0.07, { type: "triangle", to: 760, vol: 0.14 });
    const src = c.createBufferSource(), g = c.createGain();
    src.buffer = clip; g.gain.value = vol;
    src.connect(g).connect(c.destination); src.start();
  }

  const SFX = {
    tab: () => playClip(),
    window: () => playClip(),
    on: () => { tone(520, 0.07, { vol: 0.13 }); tone(780, 0.1, { vol: 0.13, delay: 0.05 }); },
    off: () => { tone(620, 0.07, { vol: 0.12 }); tone(400, 0.1, { vol: 0.12, delay: 0.05 }); },
    select: () => tone(700, 0.045, { type: "triangle", vol: 0.12 }),
    click: () => tone(460, 0.055, { type: "triangle", to: 360, vol: 0.13 }),
    ok: () => { tone(660, 0.09, { vol: 0.12 }); tone(990, 0.14, { vol: 0.12, delay: 0.08 }); },
    err: () => { tone(260, 0.16, { type: "sawtooth", to: 170, vol: 0.07 }); },
    info: () => tone(740, 0.1, { vol: 0.11 }),
  };
  window.cryp3dSound = SFX;

  // Clicks (registered after ui.js, so toggle state is already updated when this runs)
  document.addEventListener("click", (e) => {
    const t = e.target;
    const tog = t.closest(".sw, .chk");
    if (tog) { if (!tog.disabled) SFX[tog.getAttribute("aria-checked") === "true" ? "on" : "off"](); return; }
    if (t.closest(".tab")) return SFX.tab();
    if (t.closest("#btn-minimize, #btn-close")) return SFX.window();
    if (t.closest(".seg button, .tiles button")) return SFX.select();
    if (t.closest(".btn, .chip, .pcard, .toast .x, .update-btn, .win-btn, .drop")) SFX.click();
  });

  // Slider ticks, pitched by position, throttled
  let last = 0;
  document.addEventListener("input", (e) => {
    const el = e.target;
    if (!el.matches('input[type="range"]')) return;
    const now = performance.now(); if (now - last < 45) return; last = now;
    const pct = (el.value - el.min) / (el.max - el.min);
    tone(280 + pct * 520, 0.03, { vol: 0.09 });
  });

  // Notifications chime when they appear
  const host = document.getElementById("toasts");
  if (host) new MutationObserver((list) => list.forEach((m) => m.addedNodes.forEach((n) => {
    if (n.classList) SFX[n.classList.contains("ok") ? "ok" : n.classList.contains("err") ? "err" : "info"]();
  }))).observe(host, { childList: true });

  // Mute button in the title bar
  const btn = document.getElementById("btn-sound");
  if (btn) {
    const paint = () => { btn.classList.toggle("muted", !enabled); btn.setAttribute("aria-pressed", String(enabled)); btn.title = enabled ? "Sound on" : "Sound off"; };
    btn.addEventListener("click", () => {
      enabled = !enabled;
      try { localStorage.setItem(KEY, JSON.stringify(enabled)); } catch { /* ignore */ }
      paint(); if (enabled) SFX.on();
    });
    paint();
  }
})();
