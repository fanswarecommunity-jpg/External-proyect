use crate::offsets::{OffsetMetadata, RobloxOffsets};
use serde::{Deserialize, Serialize};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, RwLock,
};

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct EngineConfig {
    #[serde(rename = "aim.on")]
    pub aim_on: bool,
    #[serde(rename = "aim.smooth")]
    pub aim_smooth: u8,
    #[serde(rename = "aim.stick")]
    pub aim_stick: u8,
    #[serde(rename = "aim.mode")]
    pub aim_mode: String,
    #[serde(rename = "aim.wall")]
    pub aim_wall: bool,

    #[serde(rename = "trig.on")]
    pub trig_on: bool,
    #[serde(rename = "trig.react")]
    pub trig_react: u32,
    #[serde(rename = "trig.wall")]
    pub trig_wall: bool,
    #[serde(rename = "trig.mode")]
    pub trig_mode: String,

    #[serde(rename = "sil.on")]
    pub sil_on: bool,
    #[serde(rename = "sil.showFov")]
    pub sil_show_fov: bool,
    #[serde(rename = "sil.fov")]
    pub sil_fov: f32,
    #[serde(rename = "sil.hit")]
    pub sil_hit: u8,

    #[serde(rename = "dl.on")]
    pub dl_on: bool,
    #[serde(rename = "dl.stick")]
    pub dl_stick: u8,
    #[serde(rename = "dl.react")]
    pub dl_react: u32,

    #[serde(rename = "esp.on")]
    pub esp_on: bool,
    #[serde(rename = "esp.boxes")]
    pub esp_boxes: bool,
    #[serde(rename = "esp.tracers")]
    pub esp_tracers: bool,
    #[serde(rename = "esp.chams")]
    pub esp_chams: bool,
    #[serde(rename = "esp.life")]
    pub esp_life: bool,

    #[serde(rename = "str.on")]
    pub str_on: bool,
    #[serde(rename = "str.amt")]
    pub str_amt: u8,

    #[serde(rename = "sky.on")]
    pub sky_on: bool,
    #[serde(rename = "sky.id")]
    pub sky_id: String,
    #[serde(rename = "sky.view")]
    pub sky_view: String,
    #[serde(rename = "sky.time")]
    pub sky_time: String,

    #[serde(rename = "os.mode")]
    pub os_mode: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct EngineStatus {
    pub supported: bool,
    pub attached: bool,
    pub pid: Option<u32>,
    pub place_id: u64,
    pub entity_count: usize,
    pub offsets_meta: OffsetMetadata,
    pub last_error: Option<String>,
    pub debug_summary: String,
}

pub struct EngineState {
    pub config: Arc<RwLock<EngineConfig>>,
    pub offsets: Arc<RobloxOffsets>,
    pub running: Arc<AtomicBool>,
    pub status: Arc<RwLock<EngineStatus>>,
}

impl EngineState {
    pub fn new() -> Result<Self, String> {
        let offsets = Arc::new(RobloxOffsets::from_embedded()?);
        let status = EngineStatus {
            supported: cfg!(target_os = "windows"),
            attached: false,
            pid: None,
            place_id: 0,
            entity_count: 0,
            offsets_meta: offsets.meta.clone(),
            last_error: None,
            debug_summary: String::new(),
        };
        Ok(Self {
            config: Arc::new(RwLock::new(EngineConfig::default())),
            offsets,
            running: Arc::new(AtomicBool::new(false)),
            status: Arc::new(RwLock::new(status)),
        })
    }

    pub fn update_config(&self, cfg: EngineConfig) {
        if let Ok(mut guard) = self.config.write() {
            *guard = cfg;
        }
    }

    pub fn get_status(&self) -> EngineStatus {
        self.status
            .read()
            .map(|s| s.clone())
            .unwrap_or_else(|_| EngineStatus {
                supported: cfg!(target_os = "windows"),
                attached: false,
                pid: None,
                place_id: 0,
                entity_count: 0,
                offsets_meta: self.offsets.meta.clone(),
                last_error: Some("Status lock poisoned.".into()),
                debug_summary: String::new(),
            })
    }

    pub fn detach(&self) {
        self.running.store(false, Ordering::SeqCst);
        if let Ok(mut st) = self.status.write() {
            st.attached = false;
            st.pid = None;
            st.place_id = 0;
            st.entity_count = 0;
            st.debug_summary.clear();
        }
    }

    #[cfg(not(target_os = "windows"))]
    pub fn attach(&self) -> Result<EngineStatus, String> {
        Err("External attachment is supported on Windows only.".into())
    }

    #[cfg(target_os = "windows")]
    pub fn attach(&self) -> Result<EngineStatus, String> {
        if self.running.load(Ordering::SeqCst) {
            return Ok(self.get_status());
        }

        let win11_mode = self
            .config
            .read()
            .map(|c| c.os_mode == "win11")
            .unwrap_or(false);

        let proc = crate::memory::ProcessHandle::attach_with_mode("RobloxPlayerBeta.exe", win11_mode)?;
        let pid = proc.pid;

        self.running.store(true, Ordering::SeqCst);
        if let Ok(mut st) = self.status.write() {
            st.attached = true;
            st.pid = Some(pid);
            st.last_error = None;
        }

        let config = Arc::clone(&self.config);
        let offsets = Arc::clone(&self.offsets);
        let running = Arc::clone(&self.running);
        let status = Arc::clone(&self.status);

        std::thread::Builder::new()
            .name("cryp3d-engine".into())
            .spawn(move || {
                win32_worker::run_loop(proc, config, offsets, running, status, win11_mode);
            })
            .map_err(|e| format!("Failed to spawn engine thread: {e}"))?;

        Ok(self.get_status())
    }
}

#[cfg(target_os = "windows")]
mod win32_worker {
    use super::*;
    use crate::math::{aim_delta, has_line_of_sight, world_to_screen, Vec2, Vec3, WorldObstacle};
    use crate::memory::ProcessHandle;
    use crate::overlay::{find_target_window, EspBox, OverlayFrame, OverlayWindow};
    use crate::roblox::read_frame_snapshot;
    use std::mem::{size_of, zeroed};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Graphics::Gdi::{
        ChangeDisplaySettingsW, EnumDisplaySettingsW, CDS_FULLSCREEN, DEVMODEW,
        ENUM_CURRENT_SETTINGS,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN,
        MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, MOUSEINPUT, VK_LBUTTON, VK_RBUTTON,
    };

    fn is_mode_active(mode: &str) -> bool {
        if mode == "always" {
            return true;
        }
        unsafe { (GetAsyncKeyState(VK_RBUTTON as i32) as u16 & 0x8000) != 0 }
    }

    fn is_lbutton_down() -> bool {
        unsafe { (GetAsyncKeyState(VK_LBUTTON as i32) as u16 & 0x8000) != 0 }
    }

    fn send_mouse_move(dx: i32, dy: i32) {
        if dx == 0 && dy == 0 {
            return;
        }
        unsafe {
            let input = INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx,
                        dy,
                        mouseData: 0,
                        dwFlags: MOUSEEVENTF_MOVE,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            };
            SendInput(1, &input, size_of::<INPUT>() as i32);
        }
    }

    fn send_left_click() {
        unsafe {
            let mut inputs: [INPUT; 2] = [zeroed(), zeroed()];
            inputs[0].r#type = INPUT_MOUSE;
            inputs[0].Anonymous.mi.dwFlags = MOUSEEVENTF_LEFTDOWN;
            inputs[1].r#type = INPUT_MOUSE;
            inputs[1].Anonymous.mi.dwFlags = MOUSEEVENTF_LEFTUP;
            SendInput(2, inputs.as_ptr(), size_of::<INPUT>() as i32);
        }
    }

    struct DisplayStretchGuard {
        active: bool,
        applied_amt: u8,
        orig_w: u32,
        orig_h: u32,
    }

    impl DisplayStretchGuard {
        fn new() -> Self {
            Self {
                active: false,
                applied_amt: 0,
                orig_w: 0,
                orig_h: 0,
            }
        }

        fn update(&mut self, enable: bool, amt: u8) {
            if !enable || amt == 0 {
                self.restore();
                return;
            }
            if self.active && self.applied_amt == amt {
                return;
            }
            unsafe {
                let mut cur: DEVMODEW = zeroed();
                cur.dmSize = size_of::<DEVMODEW>() as u16;
                if EnumDisplaySettingsW(std::ptr::null(), ENUM_CURRENT_SETTINGS, &mut cur) == 0 {
                    return;
                }
                if !self.active {
                    self.orig_w = cur.dmPelsWidth;
                    self.orig_h = cur.dmPelsHeight;
                }
                if self.orig_w == 0 || self.orig_h == 0 {
                    return;
                }
                let scale = 1.0 - (amt.min(100) as f32 / 100.0) * 0.25;
                let target_w = ((self.orig_w as f32) * scale).round() as u32;

                let mut best: Option<DEVMODEW> = None;
                let mut best_diff = u32::MAX;
                let mut idx = 0u32;
                let mut mode: DEVMODEW = zeroed();
                mode.dmSize = size_of::<DEVMODEW>() as u16;
                while EnumDisplaySettingsW(std::ptr::null(), idx, &mut mode) != 0 {
                    idx += 1;
                    if mode.dmPelsHeight == self.orig_h
                        && mode.dmBitsPerPel == cur.dmBitsPerPel
                        && mode.dmDisplayFrequency == cur.dmDisplayFrequency
                    {
                        let diff = mode.dmPelsWidth.abs_diff(target_w);
                        if diff < best_diff {
                            best_diff = diff;
                            best = Some(mode);
                        }
                    }
                    mode.dmSize = size_of::<DEVMODEW>() as u16;
                }

                if let Some(m) = best {
                    if m.dmPelsWidth != cur.dmPelsWidth {
                        if ChangeDisplaySettingsW(&m, CDS_FULLSCREEN) == 0 {
                            self.active = true;
                            self.applied_amt = amt;
                        }
                    } else {
                        self.active = true;
                        self.applied_amt = amt;
                    }
                }
            }
        }

        fn restore(&mut self) {
            if !self.active {
                return;
            }
            unsafe {
                ChangeDisplaySettingsW(std::ptr::null(), 0);
            }
            self.active = false;
            self.applied_amt = 0;
        }
    }

    impl Drop for DisplayStretchGuard {
        fn drop(&mut self) {
            self.restore();
        }
    }

    pub fn run_loop(
        proc: ProcessHandle,
        config: Arc<RwLock<EngineConfig>>,
        offsets: Arc<RobloxOffsets>,
        running: Arc<AtomicBool>,
        status: Arc<RwLock<EngineStatus>>,
        win11_mode: bool,
    ) {
        let mut overlay = match OverlayWindow::new_with_mode(win11_mode) {
            Ok(ov) => Some(ov),
            Err(err) => {
                if let Ok(mut st) = status.write() {
                    st.last_error = Some(err);
                }
                None
            }
        };
        let mut last_trigger = Instant::now() - Duration::from_secs(10);
        let mut was_lbutton = false;
        let mut prng_state: u32 = 0x9E37_79B9;
        let mut stretch_guard = DisplayStretchGuard::new();
        let mut cached_obstacles: Vec<WorldObstacle> = Vec::new();
        let mut last_obs_scan = Instant::now() - Duration::from_secs(10);
        let mut last_place_id: u64 = 0;

        while running.load(Ordering::SeqCst) {
            if !proc.is_alive() {
                if let Ok(mut st) = status.write() {
                    st.attached = false;
                    st.pid = None;
                    st.last_error = Some("RobloxPlayerBeta.exe exited.".into());
                }
                running.store(false, Ordering::SeqCst);
                break;
            }

            if let Some(ref ov) = overlay {
                ov.pump_messages();
            }

            let cfg = config.read().map(|c| c.clone()).unwrap_or_default();
            let win_info = find_target_window(proc.pid);

            let Some((_, rect, focused)) = win_info else {
                stretch_guard.restore();
                if let Some(ref mut ov) = overlay {
                    ov.hide();
                }
                std::thread::sleep(Duration::from_millis(50));
                continue;
            };

            stretch_guard.update(cfg.str_on && focused, cfg.str_amt);

            let vw = (rect.right - rect.left) as f32;
            let vh = (rect.bottom - rect.top) as f32;
            let need_wallcheck = cfg.aim_wall || cfg.trig_wall;
            let scan_obstacles_now = need_wallcheck
                && (last_obs_scan.elapsed() >= Duration::from_millis(250) || cached_obstacles.is_empty());

            match read_frame_snapshot(&proc, &offsets, scan_obstacles_now) {
                Ok(snap) => {
                    if scan_obstacles_now || snap.place_id != last_place_id {
                        if scan_obstacles_now {
                            cached_obstacles = snap.obstacles;
                            last_obs_scan = Instant::now();
                        } else {
                            cached_obstacles.clear();
                        }
                        last_place_id = snap.place_id;
                    }
                    if !need_wallcheck && !cached_obstacles.is_empty() {
                        cached_obstacles.clear();
                    }

                    if let Ok(mut st) = status.write() {
                        st.place_id = snap.place_id;
                        st.entity_count = snap.entities.len();
                        if overlay.is_some() {
                            st.last_error = None;
                        }
                        st.debug_summary = format!(
                            "os={} players={} chars={} entities={} obs={} focused={} esp={} aim={} sil={} trig={} str={} sky={} ov={}",
                            if win11_mode { "win11" } else { "win10" },
                            snap.player_count,
                            snap.char_count,
                            snap.entities.len(),
                            cached_obstacles.len(),
                            focused,
                            cfg.esp_on,
                            cfg.aim_on,
                            cfg.sil_on,
                            cfg.trig_on,
                            cfg.str_on,
                            cfg.sky_on,
                            overlay.is_some()
                        );
                    }

                    let mut boxes = Vec::new();
                    let center = Vec2 {
                        x: vw * 0.5,
                        y: vh * 0.5,
                    };

                    let mut best_aim: Option<(f32, Vec2)> = None;
                    let mut trigger_hit = false;

                    for ent in &snap.entities {
                        // Team check when neither player is neutral and team color is non-default (194 = Medium stone grey).
                        if !snap.local_neutral
                            && snap.local_team_color > 0
                            && snap.local_team_color != 194
                            && ent.team_color == snap.local_team_color
                        {
                            continue;
                        }

                        let head_w = ent.head_pos.or(ent.root_pos).unwrap_or_default();
                        let root_w = ent.root_pos.or(ent.head_pos).unwrap_or_default();

                        let top_w = Vec3 {
                            x: head_w.x,
                            y: head_w.y + 0.8,
                            z: head_w.z,
                        };
                        let bot_w = Vec3 {
                            x: root_w.x,
                            y: root_w.y - 3.0,
                            z: root_w.z,
                        };

                        let Some(top_s) = world_to_screen(top_w, snap.cam_pos, &snap.cam_rot, snap.fov_deg, vw, vh) else {
                            continue;
                        };
                        let Some(bot_s) = world_to_screen(bot_w, snap.cam_pos, &snap.cam_rot, snap.fov_deg, vw, vh) else {
                            continue;
                        };

                        let box_h = (bot_s.pos.y - top_s.pos.y).abs().clamp(12.0, vh);
                        let box_w = box_h * 0.55;
                        let bx = top_s.pos.x - box_w * 0.5;
                        let by = top_s.pos.y;

                        let studs_to_head = snap.cam_pos.dist(head_w);
                        let aim_los = studs_to_head <= 450.0
                            && (!cfg.aim_wall
                                || has_line_of_sight(snap.cam_pos, head_w, &cached_obstacles));
                        if aim_los {
                            if let Some(head_s) = world_to_screen(head_w, snap.cam_pos, &snap.cam_rot, snap.fov_deg, vw, vh) {
                                let dx = head_s.pos.x - center.x;
                                let dy = head_s.pos.y - center.y;
                                let dist2d = (dx * dx + dy * dy).sqrt();
                                if best_aim.map_or(true, |(best_d, _)| dist2d < best_d) {
                                    best_aim = Some((dist2d, head_s.pos));
                                }
                            }
                        }

                        if center.x >= bx && center.x <= bx + box_w && center.y >= by && center.y <= by + box_h {
                            let trig_los = !cfg.trig_wall
                                || has_line_of_sight(snap.cam_pos, root_w, &cached_obstacles)
                                || has_line_of_sight(snap.cam_pos, head_w, &cached_obstacles);
                            if trig_los {
                                trigger_hit = true;
                            }
                        }

                        if cfg.esp_on {
                            let studs = studs_to_head.round() as i32;
                            boxes.push(EspBox {
                                x: bx.round() as i32,
                                y: by.round() as i32,
                                w: box_w.round() as i32,
                                h: box_h.round() as i32,
                                health_ratio: (ent.health / ent.max_health.max(1.0)).clamp(0.0, 1.0),
                                name: format!("{} [{}m]", ent.name, studs),
                                foot: bot_s.pos,
                            });
                        }
                    }

                    let fov_deg = if cfg.sil_fov > 1.0 { cfg.sil_fov } else { 90.0 };
                    let computed_fov_px = {
                        let half_vfov = (snap.fov_deg * 0.5).to_radians().tan();
                        let half_aim = (fov_deg.clamp(5.0, 180.0) * 0.5).to_radians().tan();
                        ((half_aim / half_vfov.max(0.01)) * (vh * 0.5)).round() as i32
                    };
                    let draw_fov_px = if cfg.sil_show_fov { Some(computed_fov_px) } else { None };

                    let lbutton_now = is_lbutton_down();
                    let lbutton_pressed = lbutton_now && !was_lbutton;
                    was_lbutton = lbutton_now;

                    if focused {
                        if let Some(ref mut ov) = overlay {
                            if cfg.esp_on || cfg.sil_show_fov {
                                let frame = OverlayFrame {
                                    boxes,
                                    draw_boxes: cfg.esp_on && cfg.esp_boxes,
                                    draw_tracers: cfg.esp_on && cfg.esp_tracers,
                                    draw_life: cfg.esp_on && cfg.esp_life,
                                    fov_radius_px: draw_fov_px,
                                };
                                ov.render(rect, &frame);
                            } else {
                                ov.hide();
                            }
                        }

                        if cfg.sil_on && lbutton_pressed {
                            if let Some((dist2d, target_pos)) = best_aim {
                                if dist2d <= computed_fov_px as f32 {
                                    prng_state ^= prng_state << 13;
                                    prng_state ^= prng_state >> 17;
                                    prng_state ^= prng_state << 5;
                                    let roll = (prng_state % 100) as u8;
                                    if roll < cfg.sil_hit.min(100) {
                                        let (dx, dy) = aim_delta(target_pos, center, 1, 100);
                                        send_mouse_move(dx, dy);
                                    }
                                }
                            }
                        }

                        if (cfg.aim_on && is_mode_active(&cfg.aim_mode)) || cfg.dl_on {
                            if let Some((dist2d, target_pos)) = best_aim {
                                if dist2d <= computed_fov_px as f32 {
                                    let smooth = if cfg.dl_on { 10 } else { cfg.aim_smooth.max(1) };
                                    let stick = if cfg.dl_on { cfg.dl_stick.max(1) } else { cfg.aim_stick.max(1) };
                                    let (dx, dy) = aim_delta(target_pos, center, smooth, stick);
                                    send_mouse_move(dx, dy);
                                }
                            }
                        }

                        if cfg.trig_on && trigger_hit && is_mode_active(&cfg.trig_mode) {
                            let delay = Duration::from_millis(cfg.trig_react as u64);
                            if last_trigger.elapsed() >= delay {
                                send_left_click();
                                last_trigger = Instant::now();
                            }
                        }
                    } else if let Some(ref mut ov) = overlay {
                        ov.hide();
                    }
                }
                Err(err) => {
                    if let Ok(mut st) = status.write() {
                        st.last_error = Some(err);
                    }
                    if let Some(ref mut ov) = overlay {
                        ov.hide();
                    }
                }
            }

            std::thread::sleep(Duration::from_millis(8));
        }

        stretch_guard.restore();
        if let Some(ref mut ov) = overlay {
            ov.hide();
        }
    }
}
