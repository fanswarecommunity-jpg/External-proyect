/// Pure 3D/2D math for Roblox camera projection and aim smoothing.
///
/// Coordinate system (Roblox):
/// - Right-handed, Y-up, -Z forward in camera local space.
/// - `Camera.Rotation` is a 3x3 row-major matrix `[r00, r01, r02, r10, r11, r12, r20, r21, r22]`:
///   - `right = (r00, r10, r20)`
///   - `up    = (r01, r11, r21)`
///   - `back  = (r02, r12, r22)` -> `look = -back`

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub fn dist(self, other: Self) -> f32 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        (dx * dx + dy * dy).sqrt()
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }

    pub fn add(self, other: Self) -> Self {
        Self {
            x: self.x + other.x,
            y: self.y + other.y,
            z: self.z + other.z,
        }
    }

    pub fn sub(self, other: Self) -> Self {
        Self {
            x: self.x - other.x,
            y: self.y - other.y,
            z: self.z - other.z,
        }
    }

    pub fn scale(self, s: f32) -> Self {
        Self {
            x: self.x * s,
            y: self.y * s,
            z: self.z * s,
        }
    }

    pub fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    pub fn dist(self, other: Self) -> f32 {
        self.sub(other).length()
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Mat3 {
    pub m: [f32; 9],
}

impl Mat3 {
    pub fn is_finite(&self) -> bool {
        self.m.iter().all(|v| v.is_finite())
    }

    pub fn right(&self) -> Vec3 {
        Vec3 {
            x: self.m[0],
            y: self.m[3],
            z: self.m[6],
        }
    }

    pub fn up(&self) -> Vec3 {
        Vec3 {
            x: self.m[1],
            y: self.m[4],
            z: self.m[7],
        }
    }

    pub fn look(&self) -> Vec3 {
        Vec3 {
            x: -self.m[2],
            y: -self.m[5],
            z: -self.m[8],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenPoint {
    pub pos: Vec2,
    pub depth: f32,
}

/// Projects a 3D world position onto 2D screen coordinates (top-left origin, pixels).
/// Returns `None` if inputs are non-finite, viewport is invalid, or the point is behind the camera.
pub fn world_to_screen(
    world: Vec3,
    cam_pos: Vec3,
    cam_rot: &Mat3,
    vfov_deg: f32,
    viewport_w: f32,
    viewport_h: f32,
) -> Option<ScreenPoint> {
    if !world.is_finite()
        || !cam_pos.is_finite()
        || !cam_rot.is_finite()
        || !vfov_deg.is_finite()
        || !viewport_w.is_finite()
        || !viewport_h.is_finite()
        || viewport_w <= 1.0
        || viewport_h <= 1.0
    {
        return None;
    }

    let clamped_fov = vfov_deg.clamp(10.0, 170.0);
    let delta = world.sub(cam_pos);

    let x_cam = delta.dot(cam_rot.right());
    let y_cam = delta.dot(cam_rot.up());
    let z_cam = delta.dot(cam_rot.look());

    if z_cam <= 0.1 {
        return None;
    }

    let half_vfov = (clamped_fov * 0.5).to_radians();
    let tan_v = half_vfov.tan();
    if tan_v <= 1e-5 {
        return None;
    }
    let aspect = viewport_w / viewport_h;
    let tan_h = tan_v * aspect;

    let ndc_x = x_cam / (z_cam * tan_h);
    let ndc_y = y_cam / (z_cam * tan_v);

    let sx = (viewport_w * 0.5) * (1.0 + ndc_x);
    let sy = (viewport_h * 0.5) * (1.0 - ndc_y);

    if !sx.is_finite() || !sy.is_finite() {
        return None;
    }

    Some(ScreenPoint {
        pos: Vec2 { x: sx, y: sy },
        depth: z_cam,
    })
}

/// Computes integer relative mouse movement toward `target` from `center` using a
/// persistent sub-pixel remainder `(rem_x, rem_y)` so high smoothness never stalls
/// on small deltas and high stickiness holds the target without ±1px jitter.
/// `smooth_pct` (1..=100): higher = slower/smoother; lower = snappier.
/// `stick_pct` (1..=100): scales tracking strength and close-range magnetic stickiness.
pub fn aim_delta_accum(
    target: Vec2,
    center: Vec2,
    smooth_pct: u8,
    stick_pct: u8,
    rem_x: &mut f32,
    rem_y: &mut f32,
) -> (i32, i32) {
    if !target.x.is_finite()
        || !target.y.is_finite()
        || !center.x.is_finite()
        || !center.y.is_finite()
    {
        *rem_x = 0.0;
        *rem_y = 0.0;
        return (0, 0);
    }

    let dx = target.x - center.x;
    let dy = target.y - center.y;
    let dist = (dx * dx + dy * dy).sqrt();

    let s = smooth_pct.clamp(1, 100) as f32;
    let k = stick_pct.clamp(1, 100) as f32;

    // Smoothness curve: 1% -> 1.0 (instant), 50% -> ~10.2, 100% -> 27.0 (silky smooth)
    let smooth_norm = (s - 1.0) / 99.0;
    let smooth_div = 1.0 + smooth_norm.powf(1.55) * 26.0;

    // Stickiness gain: 1% -> 0.65, 100% -> 2.40
    let stick_norm = (k - 1.0) / 99.0;
    let mut gain = 0.65 + stick_norm * 1.75;

    // Close-range magnetic stickiness: boosts lock-on within 28px of crosshair
    if dist < 28.0 && stick_pct >= 20 {
        let proximity = 1.0 - (dist / 28.0);
        gain *= 1.0 + proximity * (0.35 + stick_norm * 0.75);
    }

    // Never overshoot the target in a single frame
    let factor = (gain / smooth_div).clamp(0.01, 1.0);
    let step_x = dx * factor;
    let step_y = dy * factor;

    if !rem_x.is_finite() {
        *rem_x = 0.0;
    }
    if !rem_y.is_finite() {
        *rem_y = 0.0;
    }

    // Reset remainder if direction reversed so we don't lag behind
    if (*rem_x > 0.0 && step_x < 0.0) || (*rem_x < 0.0 && step_x > 0.0) {
        *rem_x = 0.0;
    }
    if (*rem_y > 0.0 && step_y < 0.0) || (*rem_y < 0.0 && step_y > 0.0) {
        *rem_y = 0.0;
    }

    *rem_x += step_x;
    *rem_y += step_y;

    let ix = rem_x.trunc().clamp(-140.0, 140.0) as i32;
    let iy = rem_y.trunc().clamp(-140.0, 140.0) as i32;
    *rem_x -= ix as f32;
    *rem_y -= iy as f32;

    (ix, iy)
}

#[allow(dead_code)]
pub fn aim_delta(target: Vec2, center: Vec2, smooth_pct: u8, stick_pct: u8) -> (i32, i32) {
    let mut rx = 0.0;
    let mut ry = 0.0;
    aim_delta_accum(target, center, smooth_pct, stick_pct, &mut rx, &mut ry)
}

/// Predicts future 3D world position from current position and smoothed velocity (studs/s).
pub fn predict_target_pos(pos: Vec3, vel: Vec3, dist_studs: f32) -> Vec3 {
    if !pos.is_finite() || !vel.is_finite() || !dist_studs.is_finite() {
        return pos;
    }
    let lead_s = (0.065 + (dist_studs.max(0.0) / 900.0)).clamp(0.05, 0.18);
    let pred = pos.add(vel.scale(lead_s));
    if pred.is_finite() {
        pred
    } else {
        pos
    }
}

#[derive(Debug, Clone, Copy)]
pub struct WorldObstacle {
    pub pos: Vec3,
    pub rot: Mat3,
    pub size: Vec3,
}

/// Tests whether a finite segment from `origin` along `dir` (unit vector) of length `max_dist`
/// intersects an oriented bounding box (`center`, `rot` columns = local axes, full `size`).
pub fn ray_intersects_obb(
    origin: Vec3,
    dir: Vec3,
    max_dist: f32,
    box_center: Vec3,
    box_rot: &Mat3,
    box_size: Vec3,
) -> bool {
    if !origin.is_finite()
        || !dir.is_finite()
        || !max_dist.is_finite()
        || max_dist <= 0.05
        || !box_center.is_finite()
        || !box_rot.is_finite()
        || !box_size.is_finite()
    {
        return false;
    }

    let delta = origin.sub(box_center);
    // Transform origin and direction into the OBB's local space using its orthonormal columns.
    let ax_x = box_rot.right();
    let ax_y = box_rot.up();
    let ax_z = Vec3 {
        x: box_rot.m[2],
        y: box_rot.m[5],
        z: box_rot.m[8],
    };

    let orig_local = [delta.dot(ax_x), delta.dot(ax_y), delta.dot(ax_z)];
    let dir_local = [dir.dot(ax_x), dir.dot(ax_y), dir.dot(ax_z)];
    let half = [
        box_size.x.abs() * 0.5,
        box_size.y.abs() * 0.5,
        box_size.z.abs() * 0.5,
    ];

    let mut t_min = 0.05_f32;
    let mut t_max = max_dist - 0.5;
    if t_max <= t_min {
        return false;
    }

    for i in 0..3 {
        let o = orig_local[i];
        let d = dir_local[i];
        let h = half[i];
        if d.abs() < 1e-6 {
            if o < -h || o > h {
                return false;
            }
        } else {
            let inv_d = 1.0 / d;
            let mut t1 = (-h - o) * inv_d;
            let mut t2 = (h - o) * inv_d;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            t_min = t_min.max(t1);
            t_max = t_max.min(t2);
            if t_min > t_max {
                return false;
            }
        }
    }

    true
}

/// Returns `true` if no obstacle blocks the segment between `cam_pos` and `target_pos`.
pub fn has_line_of_sight(cam_pos: Vec3, target_pos: Vec3, obstacles: &[WorldObstacle]) -> bool {
    let diff = target_pos.sub(cam_pos);
    let dist = diff.dot(diff).sqrt();
    if !dist.is_finite() || dist <= 0.5 {
        return true;
    }
    let dir = Vec3 {
        x: diff.x / dist,
        y: diff.y / dist,
        z: diff.z / dist,
    };
    for obs in obstacles {
        if ray_intersects_obb(cam_pos, dir, dist, obs.pos, &obs.rot, obs.size) {
            return false;
        }
    }
    true
}

/// Builds a Roblox `Camera.Rotation` (`Mat3`, right-handed Y-up, -Z forward) looking from `cam_pos` at `target_pos`.
pub fn look_at_mat3(cam_pos: Vec3, target_pos: Vec3) -> Option<Mat3> {
    if !cam_pos.is_finite() || !target_pos.is_finite() {
        return None;
    }
    let diff = target_pos.sub(cam_pos);
    let dist = diff.length();
    if !dist.is_finite() || dist < 1e-4 {
        return None;
    }
    let look = diff.scale(1.0 / dist);
    let back = Vec3 {
        x: -look.x,
        y: -look.y,
        z: -look.z,
    };
    let ref_up = if back.y.abs() > 0.995 {
        Vec3 { x: 0.0, y: 0.0, z: 1.0 }
    } else {
        Vec3 { x: 0.0, y: 1.0, z: 0.0 }
    };
    // right = normalize(cross(ref_up, back))
    let rx = ref_up.y * back.z - ref_up.z * back.y;
    let ry = ref_up.z * back.x - ref_up.x * back.z;
    let rz = ref_up.x * back.y - ref_up.y * back.x;
    let rlen = (rx * rx + ry * ry + rz * rz).sqrt();
    if !rlen.is_finite() || rlen < 1e-5 {
        return None;
    }
    let right = Vec3 {
        x: rx / rlen,
        y: ry / rlen,
        z: rz / rlen,
    };
    // up = cross(back, right)
    let up = Vec3 {
        x: back.y * right.z - back.z * right.y,
        y: back.z * right.x - back.x * right.z,
        z: back.x * right.y - back.y * right.x,
    };
    let mat = Mat3 {
        m: [
            right.x, up.x, back.x, right.y, up.y, back.y, right.z, up.z, back.z,
        ],
    };
    if mat.is_finite() {
        Some(mat)
    } else {
        None
    }
}

/// Projects a 3D oriented bounding box into a 2D convex hull polygon (screen pixel coordinates) for Chams rendering.
pub fn project_obb_hull(
    pos: Vec3,
    rot: &Mat3,
    size: Vec3,
    cam_pos: Vec3,
    cam_rot: &Mat3,
    vfov_deg: f32,
    viewport_w: f32,
    viewport_h: f32,
) -> Option<Vec<(i32, i32)>> {
    if !pos.is_finite() || !rot.is_finite() || !size.is_finite() {
        return None;
    }
    let hx = rot.right().scale(size.x * 0.5);
    let hy = rot.up().scale(size.y * 0.5);
    let hz = Vec3 {
        x: rot.m[2],
        y: rot.m[5],
        z: rot.m[8],
    }
    .scale(size.z * 0.5);

    let mut pts: Vec<Vec2> = Vec::with_capacity(8);
    for sx in [-1.0_f32, 1.0] {
        for sy in [-1.0_f32, 1.0] {
            for sz in [-1.0_f32, 1.0] {
                let corner = pos
                    .add(hx.scale(sx))
                    .add(hy.scale(sy))
                    .add(hz.scale(sz));
                if let Some(sp) =
                    world_to_screen(corner, cam_pos, cam_rot, vfov_deg, viewport_w, viewport_h)
                {
                    pts.push(sp.pos);
                }
            }
        }
    }

    if pts.len() < 3 {
        return None;
    }

    // Andrew's monotone chain convex hull
    pts.sort_by(|a, b| {
        a.x.partial_cmp(&b.x)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.y.partial_cmp(&b.y).unwrap_or(std::cmp::Ordering::Equal))
    });

    let cross = |o: Vec2, a: Vec2, b: Vec2| -> f32 {
        (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x)
    };

    let mut hull: Vec<Vec2> = Vec::with_capacity(pts.len() + 1);
    for &p in &pts {
        while hull.len() >= 2 && cross(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0 {
            hull.pop();
        }
        hull.push(p);
    }
    let lower_len = hull.len() + 1;
    for &p in pts.iter().rev().skip(1) {
        while hull.len() >= lower_len && cross(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0
        {
            hull.pop();
        }
        hull.push(p);
    }
    if hull.len() > 1 {
        hull.pop();
    }
    if hull.len() < 3 {
        return None;
    }

    Some(
        hull.into_iter()
            .map(|p| (p.x.round() as i32, p.y.round() as i32))
            .collect(),
    )
}

/// Parses a `#RRGGBB` hex color string into `(r, g, b)`, defaulting to white `(255, 255, 255)`.
pub fn parse_hex_color(hex: &str) -> (u8, u8, u8) {
    let s = hex.trim().trim_start_matches('#');
    if s.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&s[0..2], 16),
            u8::from_str_radix(&s[2..4], 16),
            u8::from_str_radix(&s[4..6], 16),
        ) {
            return (r, g, b);
        }
    }
    (255, 255, 255)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity_rot() -> Mat3 {
        // Identity CFrame: right=(1,0,0), up=(0,1,0), back=(0,0,1) => look=(0,0,-1)
        Mat3 {
            m: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
        }
    }

    #[test]
    fn projects_point_straight_ahead_to_center() {
        let cam_pos = Vec3 { x: 0.0, y: 5.0, z: 0.0 };
        let world = Vec3 { x: 0.0, y: 5.0, z: -20.0 };
        let pt = world_to_screen(world, cam_pos, &identity_rot(), 70.0, 1920.0, 1080.0)
            .expect("point ahead should project");
        assert!((pt.pos.x - 960.0).abs() < 1e-3);
        assert!((pt.pos.y - 540.0).abs() < 1e-3);
        assert!((pt.depth - 20.0).abs() < 1e-3);
    }

    #[test]
    fn rejects_point_behind_camera() {
        let cam_pos = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        let world = Vec3 { x: 0.0, y: 0.0, z: 10.0 };
        assert!(world_to_screen(world, cam_pos, &identity_rot(), 70.0, 1920.0, 1080.0).is_none());
    }

    #[test]
    fn rejects_non_finite_inputs() {
        let cam_pos = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        let world = Vec3 { x: f32::NAN, y: 0.0, z: -10.0 };
        assert!(world_to_screen(world, cam_pos, &identity_rot(), 70.0, 1920.0, 1080.0).is_none());
    }

    #[test]
    fn aim_delta_moves_toward_target_and_clamps() {
        let (dx, dy) = aim_delta(
            Vec2 { x: 1060.0, y: 490.0 },
            Vec2 { x: 960.0, y: 540.0 },
            50,
            50,
        );
        assert!(dx > 0);
        assert!(dy < 0);
    }

    #[test]
    fn wallcheck_blocks_when_wall_is_between_camera_and_target() {
        let cam = Vec3 { x: 0.0, y: 5.0, z: 0.0 };
        let target = Vec3 { x: 0.0, y: 5.0, z: -30.0 };
        let wall = WorldObstacle {
            pos: Vec3 { x: 0.0, y: 5.0, z: -15.0 },
            rot: identity_rot(),
            size: Vec3 { x: 10.0, y: 10.0, z: 2.0 },
        };
        assert!(!has_line_of_sight(cam, target, &[wall]));
    }

    #[test]
    fn wallcheck_allows_when_wall_is_beside_ray() {
        let cam = Vec3 { x: 0.0, y: 5.0, z: 0.0 };
        let target = Vec3 { x: 0.0, y: 5.0, z: -30.0 };
        let side_wall = WorldObstacle {
            pos: Vec3 { x: 12.0, y: 5.0, z: -15.0 },
            rot: identity_rot(),
            size: Vec3 { x: 4.0, y: 10.0, z: 2.0 },
        };
        assert!(has_line_of_sight(cam, target, &[side_wall]));
    }

    #[test]
    fn aim_delta_accumulates_subpixel_steps() {
        let target = Vec2 { x: 963.0, y: 540.0 };
        let center = Vec2 { x: 960.0, y: 540.0 };
        let mut rx = 0.0;
        let mut ry = 0.0;
        let mut total_x = 0;
        for _ in 0..30 {
            let (dx, dy) = aim_delta_accum(target, center, 90, 50, &mut rx, &mut ry);
            total_x += dx;
            assert_eq!(dy, 0);
        }
        assert!(total_x > 0, "sub-pixel steps should accumulate into real movement");
    }

    #[test]
    fn aim_delta_respects_smoothness_and_stickiness() {
        let target = Vec2 { x: 1060.0, y: 540.0 };
        let center = Vec2 { x: 960.0, y: 540.0 };
        let (fast_dx, _) = aim_delta(target, center, 10, 50);
        let (smooth_dx, _) = aim_delta(target, center, 90, 50);
        assert!(fast_dx > smooth_dx);

        let (low_stick, _) = aim_delta(target, center, 50, 10);
        let (high_stick, _) = aim_delta(target, center, 50, 95);
        assert!(high_stick > low_stick);
    }

    #[test]
    fn predict_target_pos_leads_along_velocity() {
        let pos = Vec3 { x: 10.0, y: 5.0, z: -20.0 };
        let vel = Vec3 { x: 16.0, y: 0.0, z: 0.0 };
        let pred = predict_target_pos(pos, vel, 45.0);
        assert!(pred.x > pos.x);
        assert!((pred.y - pos.y).abs() < 1e-6);
        assert!((pred.z - pos.z).abs() < 1e-6);
    }

    #[test]
    fn look_at_mat3_centers_target_on_screen() {
        let cam_pos = Vec3 { x: 10.0, y: 5.0, z: 20.0 };
        let target = Vec3 { x: -15.0, y: 12.0, z: -30.0 };
        let rot = look_at_mat3(cam_pos, target).expect("look_at should succeed");
        let sp = world_to_screen(target, cam_pos, &rot, 70.0, 1920.0, 1080.0)
            .expect("target should project in front");
        assert!((sp.pos.x - 960.0).abs() < 1e-2);
        assert!((sp.pos.y - 540.0).abs() < 1e-2);
    }

    #[test]
    fn project_obb_hull_produces_valid_polygon() {
        let cam_pos = Vec3 { x: 0.0, y: 5.0, z: 0.0 };
        let hull = project_obb_hull(
            Vec3 { x: 0.0, y: 5.0, z: -20.0 },
            &identity_rot(),
            Vec3 { x: 2.0, y: 2.0, z: 1.0 },
            cam_pos,
            &identity_rot(),
            70.0,
            1920.0,
            1080.0,
        )
        .expect("OBB ahead of camera should project to convex hull");
        assert!(hull.len() >= 4);
    }

    #[test]
    fn parse_hex_color_handles_valid_and_invalid() {
        assert_eq!(parse_hex_color("#ff3b30"), (255, 59, 48));
        assert_eq!(parse_hex_color("5eead4"), (94, 234, 212));
        assert_eq!(parse_hex_color("bad"), (255, 255, 255));
    }
}
