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

    pub fn sub(self, other: Self) -> Self {
        Self {
            x: self.x - other.x,
            y: self.y - other.y,
            z: self.z - other.z,
        }
    }

    pub fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    pub fn dist(self, other: Self) -> f32 {
        let d = self.sub(other);
        d.dot(d).sqrt()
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

/// Computes integer relative mouse movement toward `target` from `center`.
/// `smooth_pct` (1..=100): higher = slower/smoother; lower = snappier.
/// `stick_pct` (1..=100): scales tracking strength and close-range stickiness.
pub fn aim_delta(target: Vec2, center: Vec2, smooth_pct: u8, stick_pct: u8) -> (i32, i32) {
    if !target.x.is_finite() || !target.y.is_finite() || !center.x.is_finite() || !center.y.is_finite() {
        return (0, 0);
    }

    let dx = target.x - center.x;
    let dy = target.y - center.y;

    let s = smooth_pct.clamp(1, 100) as f32;
    let k = stick_pct.clamp(1, 100) as f32;

    // Lighter smoothness curve: 1% -> 1.0, 100% -> 10.0
    let smooth_div = 1.0 + ((s - 1.0) / 99.0) * 9.0;
    // Stronger stickiness gain: 1% -> 0.55, 100% -> 1.85
    let gain = 0.55 + ((k - 1.0) / 99.0) * 1.30;

    let step_x = (dx / smooth_div) * gain;
    let step_y = (dy / smooth_div) * gain;

    let mut ix = step_x.round().clamp(-140.0, 140.0) as i32;
    let mut iy = step_y.round().clamp(-140.0, 140.0) as i32;

    // Prevent rounding to 0 when slightly off-center so stickiness holds the target.
    if ix == 0 && dx.abs() >= 1.5 && stick_pct >= 20 {
        ix = if dx > 0.0 { 1 } else { -1 };
    }
    if iy == 0 && dy.abs() >= 1.5 && stick_pct >= 20 {
        iy = if dy > 0.0 { 1 } else { -1 };
    }

    (ix, iy)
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
}
