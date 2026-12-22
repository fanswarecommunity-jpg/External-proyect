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
    #[serde(rename = "aim.predict")]
    pub aim_predict: bool,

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
    #[serde(rename = "esp.boxColor")]
    pub esp_box_color: String,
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

    #[serde(rename = "fly.on")]
    pub fly_on: bool,
    #[serde(rename = "fly.speed")]
    pub fly_speed: u8,
    #[serde(rename = "noclip.on")]
    pub noclip_on: bool,

    #[serde(rename = "rage.on")]
    pub rage_on: bool,
    #[serde(rename = "rage.speed")]
    pub rage_speed: u8,
    #[serde(rename = "rage.tornado")]
    pub rage_tornado: bool,
    #[serde(rename = "rage.behind")]
    pub rage_behind: bool,

    #[serde(default)]
    pub whitelist: Vec<String>,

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
    pub players: Vec<String>,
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
            players: Vec::new(),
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
                players: Vec::new(),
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
            st.players.clear();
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
    use crate::math::{
        aim_delta_accum, has_line_of_sight, look_at_mat3, parse_hex_color, predict_target_pos,
        project_obb_hull, world_to_screen, Mat3, Vec2, Vec3, WorldObstacle,
    };
    use crate::memory::ProcessHandle;
    use crate::overlay::{find_target_window, EspBox, OverlayFrame, OverlayWindow};
    use crate::roblox::read_frame_snapshot;
    use std::collections::HashMap;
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

    struct VelocitySample {
        last_pos: Vec3,
        vel: Vec3,
        last_time: Instant,
    }

    fn is_key_down(vk: i32) -> bool {
        unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 }
    }

    fn is_mode_active(mode: &str) -> bool {
        if mode == "always" {
            return true;
        }
        is_key_down(VK_RBUTTON as i32)
    }

    fn is_lbutton_down() -> bool {
        is_key_down(VK_LBUTTON as i32)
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

    fn send_left_button(down: bool) {
        unsafe {
            let mut input: INPUT = zeroed();
            input.r#type = INPUT_MOUSE;
            input.Anonymous.mi.dwFlags = if down {
                MOUSEEVENTF_LEFTDOWN
            } else {
                MOUSEEVENTF_LEFTUP
            };
            SendInput(1, &input, size_of::<INPUT>() as i32);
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
        let mut trigger_acquired_at: Option<Instant> = None;
        let mut trigger_release_at: Option<Instant> = None;
        let mut was_lbutton = false;
        let mut prng_state: u32 = 0x9E37_79B9;
        let mut stretch_guard = DisplayStretchGuard::new();
        let mut cached_obstacles: Vec<WorldObstacle> = Vec::new();
        let mut last_obs_scan = Instant::now() - Duration::from_secs(10);
        let mut last_place_id: u64 = 0;
        let mut vel_map: HashMap<usize, VelocitySample> = HashMap::new();
        let mut locked_target: Option<usize> = None;
        let mut aim_rem_x: f32 = 0.0;
        let mut aim_rem_y: f32 = 0.0;
        let mut fly_pos: Option<Vec3> = None;
        let mut was_fly = false;
        let mut was_noclip = false;
        let mut was_rage = false;
        let mut tornado_angle: f32 = 0.0;
        let mut last_frame_time = Instant::now();
        let mut sil_restore_rot: Option<(usize, Mat3, Instant)> = None;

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
            let collect_chams = cfg.esp_on && cfg.esp_chams;

            match read_frame_snapshot(&proc, &offsets, scan_obstacles_now, collect_chams) {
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
                        st.players = snap.player_names.clone();
                        if overlay.is_some() {
                            st.last_error = None;
                        }
                        st.debug_summary = format!(
                            "os={} players={} chars={} entities={} obs={} focused={} rw={} esp={} aim={} sil={} trig={} fly={} rage={} wl={} ov={}",
                            if win11_mode { "win11" } else { "win10" },
                            snap.player_count,
                            snap.char_count,
                            snap.entities.len(),
                            cached_obstacles.len(),
                            focused,
                            proc.can_write,
                            cfg.esp_on,
                            cfg.aim_on,
                            cfg.sil_on,
                            cfg.trig_on,
                            cfg.fly_on,
                            cfg.rage_on,
                            cfg.whitelist.len(),
                            overlay.is_some()
                        );
                    }

                    let now = Instant::now();
                    let frame_dt = now.duration_since(last_frame_time).as_secs_f32().clamp(0.001, 0.1);
                    last_frame_time = now;
                    vel_map.retain(|_, v| now.duration_since(v.last_time) < Duration::from_secs(2));

                    let fov_deg = if cfg.sil_fov > 1.0 { cfg.sil_fov } else { 90.0 };
                    let max_screen_r = vw.hypot(vh);
                    let computed_fov_px_f = if fov_deg >= 175.0 {
                        max_screen_r
                    } else {
                        let half_vfov = (snap.fov_deg.clamp(10.0, 170.0) * 0.5).to_radians().tan();
                        let half_aim = (fov_deg.clamp(5.0, 174.0) * 0.5).to_radians().tan();
                        ((half_aim / half_vfov.max(0.01)) * (vh * 0.5)).min(max_screen_r * 2.0)
                    };
                    let computed_fov_px = computed_fov_px_f.round() as i32;
                    let draw_fov_px = if cfg.sil_show_fov && fov_deg < 175.0 {
                        Some(computed_fov_px)
                    } else {
                        None
                    };

                    let half_tan_v = (snap.fov_deg.clamp(10.0, 170.0) * 0.5).to_radians().tan().max(1e-5);
                    let mut boxes = Vec::new();
                    let center = Vec2 {
                        x: vw * 0.5,
                        y: vh * 0.5,
                    };

                    let mut best_sil: Option<(f32, Vec2, Vec3)> = None;
                    let mut best_aim_closest: Option<(usize, f32, Vec2)> = None;
                    let mut locked_aim_candidate: Option<(usize, f32, Vec2)> = None;
                    let mut closest_enemy: Option<(f32, Vec3, Vec3, Option<Mat3>)> = None;
                    let mut trigger_hit = false;
                    let local_origin = snap.local_char.root_pos.unwrap_or(snap.cam_pos);

                    for ent in &snap.entities {
                        // Whitelist check: nothing works onto whitelisted players.
                        if cfg.whitelist.iter().any(|w| w.eq_ignore_ascii_case(&ent.name)) {
                            continue;
                        }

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
                        let dist_3d = local_origin.dist(root_w);
                        // RageBot only targets actual Players (never Dummies/NPCs).
                        if ent.is_player
                            && closest_enemy.map_or(true, |(best_d, _, _, _)| dist_3d < best_d)
                        {
                            closest_enemy = Some((dist_3d, root_w, head_w, ent.root_rot));
                        }

                        // Update smoothed 3D velocity for Predict
                        let mut vel = Vec3::default();
                        if let Some(prev) = vel_map.get_mut(&ent.instance_addr) {
                            let dt = now.duration_since(prev.last_time).as_secs_f32();
                            if dt > 0.001 && dt < 0.25 {
                                let inst_vel = head_w.sub(prev.last_pos).scale(1.0 / dt);
                                if inst_vel.is_finite() && inst_vel.length() <= 250.0 {
                                    vel = prev.vel.scale(0.65).add(inst_vel.scale(0.35));
                                }
                            }
                            prev.last_pos = head_w;
                            prev.vel = vel;
                            prev.last_time = now;
                        } else {
                            vel_map.insert(
                                ent.instance_addr,
                                VelocitySample {
                                    last_pos: head_w,
                                    vel: Vec3::default(),
                                    last_time: now,
                                },
                            );
                        }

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
                        let by = top_s.pos.y.min(bot_s.pos.y);

                        let head_s = world_to_screen(head_w, snap.cam_pos, &snap.cam_rot, snap.fov_deg, vw, vh);
                        let root_s = world_to_screen(root_w, snap.cam_pos, &snap.cam_rot, snap.fov_deg, vw, vh);

                        let studs_to_head = snap.cam_pos.dist(head_w);
                        let aim_los = studs_to_head <= 450.0
                            && (!cfg.aim_wall
                                || has_line_of_sight(snap.cam_pos, head_w, &cached_obstacles));
                        if aim_los {
                            if let Some(hs) = head_s {
                                let sil_dist = hs.pos.dist(center);
                                if sil_dist <= computed_fov_px_f
                                    && best_sil.map_or(true, |(best_d, _, _)| sil_dist < best_d)
                                {
                                    best_sil = Some((sil_dist, hs.pos, head_w));
                                }

                                let aim_world = if cfg.aim_predict {
                                    predict_target_pos(head_w, vel, studs_to_head)
                                } else {
                                    head_w
                                };
                                let aim_pos = world_to_screen(
                                    aim_world,
                                    snap.cam_pos,
                                    &snap.cam_rot,
                                    snap.fov_deg,
                                    vw,
                                    vh,
                                )
                                .map(|sp| sp.pos)
                                .unwrap_or(hs.pos);

                                let dist2d = aim_pos.dist(center);
                                if dist2d <= computed_fov_px_f {
                                    if locked_target == Some(ent.instance_addr) {
                                        locked_aim_candidate = Some((ent.instance_addr, dist2d, aim_pos));
                                    }
                                    if best_aim_closest.map_or(true, |(_, best_d, _)| dist2d < best_d) {
                                        best_aim_closest = Some((ent.instance_addr, dist2d, aim_pos));
                                    }
                                }
                            }
                        }

                        // Triggerbot: only fires when the screen center (crosshair) is actually on the rival's head or body.
                        let on_head = head_s.map_or(false, |hs| {
                            let px_per_stud = (vh * 0.5) / (hs.depth * half_tan_v).max(1e-3);
                            let head_rad = (0.68 * px_per_stud).clamp(3.0, 120.0);
                            center.dist(hs.pos) <= head_rad
                        });
                        let on_body = root_s.map_or(false, |rs| {
                            let px_per_stud = (vh * 0.5) / (rs.depth * half_tan_v).max(1e-3);
                            let body_half_w = (0.95 * px_per_stud).clamp(3.0, 140.0);
                            let body_top = head_s.map_or(rs.pos.y - 2.2 * px_per_stud, |hs| hs.pos.y - 0.3 * px_per_stud);
                            let body_bot = rs.pos.y + 2.6 * px_per_stud;
                            let y_min = body_top.min(body_bot);
                            let y_max = body_top.max(body_bot);
                            (center.x - rs.pos.x).abs() <= body_half_w && center.y >= y_min && center.y <= y_max
                        });
                        if on_head || on_body {
                            let trig_los = !cfg.trig_wall
                                || has_line_of_sight(snap.cam_pos, root_w, &cached_obstacles)
                                || has_line_of_sight(snap.cam_pos, head_w, &cached_obstacles);
                            if trig_los {
                                trigger_hit = true;
                            }
                        }

                        if cfg.esp_on {
                            let studs = studs_to_head.round() as i32;
                            let chams_polys = if cfg.esp_chams {
                                ent.chams_parts
                                    .iter()
                                    .filter_map(|p| {
                                        project_obb_hull(
                                            p.pos,
                                            &p.rot,
                                            p.size,
                                            snap.cam_pos,
                                            &snap.cam_rot,
                                            snap.fov_deg,
                                            vw,
                                            vh,
                                        )
                                    })
                                    .collect()
                            } else {
                                Vec::new()
                            };
                            boxes.push(EspBox {
                                x: bx.round() as i32,
                                y: by.round() as i32,
                                w: box_w.round() as i32,
                                h: box_h.round() as i32,
                                health_ratio: (ent.health / ent.max_health.max(1.0)).clamp(0.0, 1.0),
                                name: format!("{} [{}m]", ent.name, studs),
                                foot: bot_s.pos,
                                chams_polys,
                            });
                        }
                    }

                    let lbutton_now = is_lbutton_down();
                    let lbutton_pressed = lbutton_now && !was_lbutton;
                    was_lbutton = lbutton_now;

                    if let Some(rel_at) = trigger_release_at {
                        if Instant::now() >= rel_at {
                            send_left_button(false);
                            trigger_release_at = None;
                        }
                    }

                    if focused {
                        if let Some((cam_addr, orig_rot, restore_at)) = sil_restore_rot {
                            if !lbutton_now && Instant::now() >= restore_at {
                                if proc.can_write {
                                    proc.write(cam_addr + offsets.camera_rotation, &orig_rot);
                                }
                                sil_restore_rot = None;
                            }
                        }

                        if let Some(ref mut ov) = overlay {
                            if cfg.esp_on || draw_fov_px.is_some() {
                                let frame = OverlayFrame {
                                    boxes,
                                    draw_boxes: cfg.esp_on && cfg.esp_boxes,
                                    draw_tracers: cfg.esp_on && cfg.esp_tracers,
                                    draw_chams: cfg.esp_on && cfg.esp_chams,
                                    draw_life: cfg.esp_on && cfg.esp_life,
                                    box_color: parse_hex_color(&cfg.esp_box_color),
                                    fov_radius_px: draw_fov_px,
                                };
                                ov.render(rect, &frame);
                            } else {
                                ov.hide();
                            }
                        }

                        if cfg.sil_on && lbutton_pressed {
                            if let Some((_, target_pos, head_w)) = best_sil {
                                prng_state ^= prng_state << 13;
                                prng_state ^= prng_state >> 17;
                                prng_state ^= prng_state << 5;
                                let roll = (prng_state % 100) as u8;
                                if roll < cfg.sil_hit.min(100) {
                                    if proc.can_write {
                                        if let Some(rot) = look_at_mat3(snap.cam_pos, head_w) {
                                            sil_restore_rot = Some((
                                                snap.cam_ptr,
                                                snap.cam_rot,
                                                Instant::now() + Duration::from_millis(24),
                                            ));
                                            proc.write(snap.cam_ptr + offsets.camera_rotation, &rot);
                                        }
                                    } else {
                                        let dx = (target_pos.x - center.x).round() as i32;
                                        let dy = (target_pos.y - center.y).round() as i32;
                                        send_mouse_move(dx, dy);
                                    }
                                }
                            }
                        }

                        let aim_active = (cfg.aim_on && is_mode_active(&cfg.aim_mode)) || cfg.dl_on;
                        if aim_active {
                            let chosen = locked_aim_candidate.or(best_aim_closest);
                            if let Some((addr, _, target_pos)) = chosen {
                                locked_target = Some(addr);
                                let smooth = if cfg.dl_on { 10 } else { cfg.aim_smooth.max(1) };
                                let stick = if cfg.dl_on { cfg.dl_stick.max(1) } else { cfg.aim_stick.max(1) };
                                let (dx, dy) = aim_delta_accum(
                                    target_pos,
                                    center,
                                    smooth,
                                    stick,
                                    &mut aim_rem_x,
                                    &mut aim_rem_y,
                                );
                                send_mouse_move(dx, dy);
                            } else {
                                locked_target = None;
                                aim_rem_x = 0.0;
                                aim_rem_y = 0.0;
                            }
                        } else {
                            locked_target = None;
                            aim_rem_x = 0.0;
                            aim_rem_y = 0.0;
                        }

                        if cfg.trig_on && trigger_hit && is_mode_active(&cfg.trig_mode) {
                            let acquired = trigger_acquired_at.get_or_insert_with(Instant::now);
                            let react_delay = Duration::from_millis(cfg.trig_react as u64);
                            let click_cooldown = Duration::from_millis((cfg.trig_react as u64).max(35));
                            if trigger_release_at.is_none()
                                && acquired.elapsed() >= react_delay
                                && last_trigger.elapsed() >= click_cooldown
                            {
                                send_left_button(true);
                                trigger_release_at = Some(Instant::now() + Duration::from_millis(14));
                                last_trigger = Instant::now();
                            }
                        } else {
                            trigger_acquired_at = None;
                        }

                        // ---------- Others: Fly ----------
                        if cfg.fly_on {
                            if let Some(hum) = snap.local_char.humanoid {
                                proc.write(hum + offsets.humanoid_platform_stand, &1u8);
                            }
                            if let Some(root_prim) = snap.local_char.root_prim {
                                let mut pos = fly_pos.or(snap.local_char.root_pos).unwrap_or_default();
                                let mut move_dir = Vec3::default();
                                let look = snap.cam_rot.look();
                                let right = snap.cam_rot.right();
                                if is_key_down(0x57) {
                                    // W
                                    move_dir = move_dir.add(look);
                                }
                                if is_key_down(0x53) {
                                    // S
                                    move_dir = move_dir.sub(look);
                                }
                                if is_key_down(0x44) {
                                    // D
                                    move_dir = move_dir.add(right);
                                }
                                if is_key_down(0x41) {
                                    // A
                                    move_dir = move_dir.sub(right);
                                }
                                if is_key_down(0x20) {
                                    // Space
                                    move_dir.y += 1.0;
                                }
                                if is_key_down(0xA2) || is_key_down(0xA0) {
                                    // Left Ctrl / Left Shift
                                    move_dir.y -= 1.0;
                                }
                                let len = move_dir.length();
                                if len > 1e-4 {
                                    let speed = 15.0 + (cfg.fly_speed.clamp(1, 100) as f32) * 2.5;
                                    pos = pos.add(move_dir.scale((speed * frame_dt) / len));
                                }
                                if pos.is_finite() {
                                    proc.write(root_prim + offsets.primitive_position, &pos);
                                    fly_pos = Some(pos);
                                }
                            }
                            was_fly = true;
                        } else if was_fly {
                            if let Some(hum) = snap.local_char.humanoid {
                                proc.write(hum + offsets.humanoid_platform_stand, &0u8);
                            }
                            fly_pos = None;
                            was_fly = false;
                        }

                        // ---------- Others: Noclip ----------
                        if cfg.noclip_on {
                            if let Some(cc_off) = offsets.basepart_can_collide {
                                for &part in &snap.local_char.parts {
                                    proc.write(part + cc_off, &0u8);
                                }
                            }
                            was_noclip = true;
                        } else if was_noclip {
                            if let Some(cc_off) = offsets.basepart_can_collide {
                                for &part in &snap.local_char.parts {
                                    proc.write(part + cc_off, &1u8);
                                }
                            }
                            was_noclip = false;
                        }

                        // ---------- Others: Rage bot (Players only, never Dummies) ----------
                        if cfg.rage_on {
                            if let Some(hum) = snap.local_char.humanoid {
                                let walk_speed = 16.0 + (cfg.rage_speed.clamp(1, 100) as f32 / 100.0) * 104.0;
                                proc.write(hum + offsets.humanoid_walk_speed, &walk_speed);
                                if cfg.rage_behind || cfg.rage_tornado {
                                    proc.write(hum + offsets.humanoid_platform_stand, &1u8);
                                }
                            }
                            if let Some(root_prim) = snap.local_char.root_prim {
                                if cfg.rage_behind {
                                    if let Some((_, enemy_pos, _, enemy_rot)) = closest_enemy {
                                        let mut back = enemy_rot.map_or(
                                            Vec3 { x: 0.0, y: 0.0, z: 1.0 },
                                            |r| Vec3 { x: r.m[2], y: 0.0, z: r.m[8] },
                                        );
                                        let blen = back.length();
                                        if blen > 1e-4 {
                                            back = back.scale(1.0 / blen);
                                        } else {
                                            back = Vec3 { x: 0.0, y: 0.0, z: 1.0 };
                                        }
                                        let target_pos = enemy_pos.add(back.scale(4.0));
                                        if target_pos.is_finite() {
                                            proc.write(root_prim + offsets.primitive_position, &target_pos);
                                            if cfg.fly_on {
                                                fly_pos = Some(target_pos);
                                            }
                                        }
                                    }
                                }
                                if cfg.rage_tornado {
                                    let spin_rate = 4.0 + (cfg.rage_speed.clamp(1, 100) as f32 / 100.0) * 28.0;
                                    tornado_angle = (tornado_angle + spin_rate * frame_dt) % std::f32::consts::TAU;
                                    let (s, c) = tornado_angle.sin_cos();
                                    let spin_rot = Mat3 {
                                        m: [c, 0.0, s, 0.0, 1.0, 0.0, -s, 0.0, c],
                                    };
                                    proc.write(root_prim + offsets.primitive_rotation, &spin_rot);
                                    if !cfg.rage_behind {
                                        if let Some((_, enemy_pos, _, _)) = closest_enemy {
                                            let orbit_pos = Vec3 {
                                                x: enemy_pos.x + c * 5.0,
                                                y: enemy_pos.y,
                                                z: enemy_pos.z + s * 5.0,
                                            };
                                            if orbit_pos.is_finite() {
                                                proc.write(root_prim + offsets.primitive_position, &orbit_pos);
                                                if cfg.fly_on {
                                                    fly_pos = Some(orbit_pos);
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            if let Some((dist_3d, _, enemy_head, _)) = closest_enemy {
                                let mut aimed = false;
                                if proc.can_write {
                                    if let Some(rot) = look_at_mat3(snap.cam_pos, enemy_head) {
                                        proc.write(snap.cam_ptr + offsets.camera_rotation, &rot);
                                        aimed = true;
                                    }
                                } else if let Some(hs) = world_to_screen(
                                    enemy_head,
                                    snap.cam_pos,
                                    &snap.cam_rot,
                                    snap.fov_deg,
                                    vw,
                                    vh,
                                ) {
                                    let dx = (hs.pos.x - center.x).round() as i32;
                                    let dy = (hs.pos.y - center.y).round() as i32;
                                    send_mouse_move(dx, dy);
                                    aimed = true;
                                }
                                if aimed
                                    && (cfg.rage_behind || cfg.rage_tornado || dist_3d <= 35.0)
                                    && trigger_release_at.is_none()
                                    && last_trigger.elapsed() >= Duration::from_millis(60)
                                {
                                    send_left_button(true);
                                    trigger_release_at = Some(Instant::now() + Duration::from_millis(16));
                                    last_trigger = Instant::now();
                                }
                            }
                            was_rage = true;
                        } else if was_rage {
                            if let Some(hum) = snap.local_char.humanoid {
                                proc.write(hum + offsets.humanoid_walk_speed, &16.0_f32);
                                if !cfg.fly_on {
                                    proc.write(hum + offsets.humanoid_platform_stand, &0u8);
                                }
                            }
                            was_rage = false;
                        }
                    } else {
                        sil_restore_rot = None;
                        locked_target = None;
                        trigger_acquired_at = None;
                        aim_rem_x = 0.0;
                        aim_rem_y = 0.0;
                        fly_pos = None;
                        if trigger_release_at.take().is_some() {
                            send_left_button(false);
                        }
                        if let Some(ref mut ov) = overlay {
                            ov.hide();
                        }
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

        if trigger_release_at.take().is_some() {
            send_left_button(false);
        }
        stretch_guard.restore();
        if let Some(ref mut ov) = overlay {
            ov.hide();
        }
    }
}
