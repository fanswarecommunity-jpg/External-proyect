use crate::math::{Mat3, Vec3, WorldObstacle};

#[derive(Debug, Clone)]
pub struct EntitySnapshot {
    pub instance_addr: usize,
    pub name: String,
    pub is_player: bool,
    pub team_color: i32,
    pub health: f32,
    pub max_health: f32,
    pub head_pos: Option<Vec3>,
    pub root_pos: Option<Vec3>,
    pub root_rot: Option<Mat3>,
    pub chams_parts: Vec<WorldObstacle>,
}

#[derive(Debug, Clone, Default)]
pub struct LocalCharacterSnapshot {
    pub humanoid: Option<usize>,
    pub root_prim: Option<usize>,
    pub root_pos: Option<Vec3>,
    pub parts: Vec<usize>,
}

#[derive(Debug, Clone)]
pub struct FrameSnapshot {
    pub place_id: u64,
    pub cam_ptr: usize,
    pub cam_pos: Vec3,
    pub cam_rot: Mat3,
    pub fov_deg: f32,
    pub local_team_color: i32,
    pub local_neutral: bool,
    pub player_count: usize,
    pub char_count: usize,
    pub player_names: Vec<String>,
    pub local_char: LocalCharacterSnapshot,
    pub entities: Vec<EntitySnapshot>,
    pub obstacles: Vec<WorldObstacle>,
}

#[cfg(target_os = "windows")]
mod reader {
    use super::*;
    use crate::memory::{is_valid_user_ptr, ProcessHandle};
    use crate::offsets::RobloxOffsets;
    use std::collections::{HashMap, VecDeque};

    const MAX_CHILDREN: usize = 4096;
    const MAX_WORKSPACE_NODES: usize = 12_000;
    const MAX_PLAYERS: usize = 128;
    const MAX_WORLD_PARTS: usize = 2048;
    const MAX_TRAVERSE_DEPTH: u8 = 5;
    const MAX_COORD: f32 = 1_000_000.0;

    fn plausible_pos(p: Vec3) -> bool {
        p.is_finite() && p.x.abs() < MAX_COORD && p.y.abs() < MAX_COORD && p.z.abs() < MAX_COORD
    }

    pub fn read_instance_name(proc: &ProcessHandle, offs: &RobloxOffsets, inst: usize) -> Option<String> {
        let container: usize = proc.read(inst + offs.instance_name_container)?;
        if !is_valid_user_ptr(container) {
            return None;
        }
        let addr = container + offs.instance_name;
        proc.read_msvc_string(addr)
            .or_else(|| proc.read_c_string(addr, 64))
    }

    pub fn read_class_name(proc: &ProcessHandle, offs: &RobloxOffsets, inst: usize) -> Option<String> {
        let desc: usize = proc.read(inst + offs.instance_class_descriptor)?;
        if !is_valid_user_ptr(desc) {
            return None;
        }
        let cname_ptr: usize = proc.read(desc + offs.instance_class_name)?;
        if !is_valid_user_ptr(cname_ptr) {
            return None;
        }
        proc.read_msvc_string(cname_ptr)
            .or_else(|| proc.read_c_string(cname_ptr, 64))
    }

    pub fn read_children(proc: &ProcessHandle, offs: &RobloxOffsets, inst: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let container: usize = if offs.instance_children_layout != 0 {
            match proc.read(inst + offs.instance_children_start) {
                Some(c) if is_valid_user_ptr(c) => c,
                _ => return out,
            }
        } else {
            inst + offs.instance_children_start
        };

        let begin: usize = match proc.read(container) {
            Some(b) if is_valid_user_ptr(b) => b,
            _ => return out,
        };
        let end: usize = match proc.read(container + offs.instance_children_end) {
            Some(e) if is_valid_user_ptr(e) && e >= begin => e,
            _ => return out,
        };

        let count = ((end - begin) / 16).min(MAX_CHILDREN);
        out.reserve(count);
        for i in 0..count {
            if let Some(child) = proc.read::<usize>(begin + i * 16) {
                if is_valid_user_ptr(child) {
                    out.push(child);
                }
            }
        }
        out
    }

    fn find_child_by_class(
        proc: &ProcessHandle,
        offs: &RobloxOffsets,
        parent: usize,
        target_class: &str,
    ) -> Result<usize, usize> {
        let children = read_children(proc, offs, parent);
        let count = children.len();
        for child in children {
            if read_class_name(proc, offs, child).as_deref() == Some(target_class) {
                return Ok(child);
            }
        }
        Err(count)
    }

    fn read_part_pos(
        proc: &ProcessHandle,
        offs: &RobloxOffsets,
        part: usize,
    ) -> Option<Vec3> {
        let prim: usize = proc.read(part + offs.basepart_primitive)?;
        if !is_valid_user_ptr(prim) {
            return None;
        }
        let pos: Vec3 = proc.read(prim + offs.primitive_position)?;
        if !plausible_pos(pos) {
            return None;
        }
        Some(pos)
    }

    fn read_part_prim_pos_rot(
        proc: &ProcessHandle,
        offs: &RobloxOffsets,
        part: usize,
    ) -> Option<(usize, Vec3, Option<Mat3>)> {
        let prim: usize = proc.read(part + offs.basepart_primitive)?;
        if !is_valid_user_ptr(prim) {
            return None;
        }
        let pos: Vec3 = proc.read(prim + offs.primitive_position)?;
        if !plausible_pos(pos) {
            return None;
        }
        let rot = proc
            .read::<Mat3>(prim + offs.primitive_rotation)
            .filter(|r| r.is_finite());
        Some((prim, pos, rot))
    }

    fn read_part_obstacle(
        proc: &ProcessHandle,
        offs: &RobloxOffsets,
        part: usize,
    ) -> Option<WorldObstacle> {
        let transparency: f32 = proc.read(part + offs.basepart_transparency).unwrap_or(0.0);
        if transparency.is_finite() && transparency >= 0.95 {
            return None;
        }
        let prim: usize = proc.read(part + offs.basepart_primitive)?;
        if !is_valid_user_ptr(prim) {
            return None;
        }
        let pos: Vec3 = proc.read(prim + offs.primitive_position)?;
        let rot: Mat3 = proc.read(prim + offs.primitive_rotation)?;
        let size: Vec3 = proc.read(prim + offs.primitive_size)?;
        if !plausible_pos(pos)
            || !rot.is_finite()
            || !size.is_finite()
            || size.x.abs() < 0.2
            || size.y.abs() < 0.2
            || size.z.abs() < 0.2
            || size.x.abs() > 10_000.0
            || size.y.abs() > 10_000.0
            || size.z.abs() > 10_000.0
        {
            return None;
        }
        Some(WorldObstacle { pos, rot, size })
    }

    pub fn read_frame_snapshot(
        proc: &ProcessHandle,
        offs: &RobloxOffsets,
        collect_obstacles: bool,
        collect_chams: bool,
    ) -> Result<FrameSnapshot, String> {
        if offs.fake_datamodel_pointer >= proc.module_size as usize {
            return Err("FakeDataModel RVA exceeds RobloxPlayerBeta.exe module size (build mismatch).".into());
        }

        let fake_dm: usize = proc
            .read(proc.base_addr + offs.fake_datamodel_pointer)
            .filter(|&p| is_valid_user_ptr(p))
            .ok_or_else(|| "FakeDataModel pointer not readable (build mismatch or loading).".to_string())?;

        let dm: usize = proc
            .read(fake_dm + offs.fake_datamodel_real_datamodel)
            .filter(|&p| is_valid_user_ptr(p))
            .ok_or_else(|| format!("RealDataModel pointer not readable (fake_dm=0x{fake_dm:X})."))?;

        let place_id: u64 = proc.read(dm + offs.datamodel_place_id).unwrap_or(0);

        let workspace = find_child_by_class(proc, offs, dm, "Workspace")
            .map_err(|n| format!("Workspace not found under DataModel (dm=0x{dm:X}, children={n})."))?;
        let players_svc = find_child_by_class(proc, offs, dm, "Players")
            .map_err(|n| format!("Players service not found under DataModel (dm=0x{dm:X}, children={n})."))?;

        let cam_ptr: usize = proc
            .read(workspace + offs.workspace_current_camera)
            .filter(|&p| is_valid_user_ptr(p))
            .ok_or_else(|| "Workspace.CurrentCamera not readable.".to_string())?;

        let cam_rot: Mat3 = proc
            .read(cam_ptr + offs.camera_rotation)
            .filter(|r: &Mat3| r.is_finite())
            .ok_or_else(|| "Camera.Rotation not readable.".to_string())?;
        let cam_pos: Vec3 = proc
            .read(cam_ptr + offs.camera_position)
            .filter(|&p| plausible_pos(p))
            .ok_or_else(|| "Camera.Position not readable.".to_string())?;

        let local_player: usize = proc
            .read(players_svc + offs.player_local_player)
            .filter(|&p| is_valid_user_ptr(p))
            .unwrap_or(0);

        let local_team_color: i32 = if local_player != 0 {
            proc.read(local_player + offs.player_team_color).unwrap_or(-1)
        } else {
            -1
        };
        let local_neutral: bool = if local_player != 0 {
            proc.read::<u8>(local_player + offs.player_neutral).unwrap_or(1) != 0
        } else {
            true
        };
        let raw_fov: f32 = if local_player != 0 {
            proc.read(local_player + offs.player_camera_fov).unwrap_or(70.0)
        } else {
            70.0
        };
        let fov_deg = if raw_fov.is_finite() && (10.0..=170.0).contains(&raw_fov) {
            raw_fov
        } else {
            70.0
        };

        let local_name = if local_player != 0 {
            read_instance_name(proc, offs, local_player)
        } else {
            None
        };

        // Collect all non-local players by name.
        let mut player_map: HashMap<String, i32> = HashMap::new();
        for p_inst in read_children(proc, offs, players_svc).into_iter().take(MAX_PLAYERS) {
            if p_inst == local_player {
                continue;
            }
            if read_class_name(proc, offs, p_inst).as_deref() != Some("Player") {
                continue;
            }
            if let Some(pname) = read_instance_name(proc, offs, p_inst) {
                let team_color: i32 = proc.read(p_inst + offs.player_team_color).unwrap_or(-1);
                player_map.insert(pname, team_color);
            }
        }
        let mut player_names: Vec<String> = player_map.keys().cloned().collect();
        player_names.sort_unstable();
        let player_count = player_map.len();

        // Traverse Workspace via BFS up to depth 5 so nested map Folders/Models are included for WallCheck.
        let mut queue: VecDeque<(usize, u8)> = VecDeque::new();
        for child in read_children(proc, offs, workspace) {
            queue.push_back((child, 0));
        }

        let mut char_count = 0usize;
        let mut entities = Vec::new();
        let mut obstacles = Vec::new();
        let mut local_char = LocalCharacterSnapshot::default();
        let solo_mode = player_map.is_empty();
        let mut visited_nodes = 0usize;

        while let Some((inst, depth)) = queue.pop_front() {
            visited_nodes += 1;
            if visited_nodes > MAX_WORKSPACE_NODES {
                break;
            }
            let Some(inst_class) = read_class_name(proc, offs, inst) else {
                continue;
            };

            if inst_class == "Folder" {
                if depth < MAX_TRAVERSE_DEPTH {
                    for c in read_children(proc, offs, inst) {
                        queue.push_back((c, depth + 1));
                    }
                }
                continue;
            }

            if collect_obstacles
                && obstacles.len() < MAX_WORLD_PARTS
                && matches!(
                    inst_class.as_str(),
                    "Part"
                        | "MeshPart"
                        | "BasePart"
                        | "UnionOperation"
                        | "WedgePart"
                        | "CornerWedgePart"
                        | "TrussPart"
                )
            {
                if let Some(obs) = read_part_obstacle(proc, offs, inst) {
                    obstacles.push(obs);
                }
                continue;
            }

            if inst_class != "Model" {
                continue;
            }

            let Some(mname) = read_instance_name(proc, offs, inst) else {
                continue;
            };
            if local_name.as_deref() == Some(mname.as_str()) {
                for part in read_children(proc, offs, inst) {
                    let Some(cname) = read_class_name(proc, offs, part) else {
                        continue;
                    };
                    if cname == "Humanoid" {
                        local_char.humanoid = Some(part);
                    } else if matches!(cname.as_str(), "Part" | "MeshPart" | "BasePart") {
                        local_char.parts.push(part);
                        if let Some(pname) = read_instance_name(proc, offs, part) {
                            if pname == "HumanoidRootPart"
                                || (local_char.root_prim.is_none()
                                    && (pname == "Torso" || pname == "UpperTorso"))
                            {
                                if let Some((prim, pos, _)) = read_part_prim_pos_rot(proc, offs, part) {
                                    local_char.root_prim = Some(prim);
                                    local_char.root_pos = Some(pos);
                                }
                            }
                        }
                    }
                }
                continue;
            }

            let is_player_char = player_map.contains_key(&mname);
            if !solo_mode && !is_player_char {
                // Non-player Model (e.g. map building/props): descend for WallCheck obstacles.
                if collect_obstacles && depth < MAX_TRAVERSE_DEPTH {
                    for c in read_children(proc, offs, inst) {
                        queue.push_back((c, depth + 1));
                    }
                }
                continue;
            }

            let team_color = if solo_mode {
                -1
            } else {
                *player_map.get(&mname).unwrap_or(&-1)
            };
            if !solo_mode {
                char_count += 1;
            }

            let mut health = 100.0_f32;
            let mut max_health = 100.0_f32;
            let mut has_humanoid = false;
            let mut head_pos = None;
            let mut root_pos = None;
            let mut root_rot = None;
            let mut chams_parts = Vec::new();
            let model_children = read_children(proc, offs, inst);

            for &part in &model_children {
                let Some(cname) = read_class_name(proc, offs, part) else {
                    continue;
                };
                if cname == "Humanoid" {
                    has_humanoid = true;
                    if let Some(h) = proc.read::<f32>(part + offs.humanoid_health_xml) {
                        if h.is_finite() {
                            health = h;
                        }
                    }
                    if let Some(mh) = proc.read::<f32>(part + offs.humanoid_max_health) {
                        if mh.is_finite() && mh > 0.0 {
                            max_health = mh;
                        }
                    }
                    continue;
                }
                if matches!(cname.as_str(), "Part" | "MeshPart" | "BasePart") {
                    let Some(pname) = read_instance_name(proc, offs, part) else {
                        continue;
                    };
                    if pname == "Head" {
                        if let Some(pos) = read_part_pos(proc, offs, part) {
                            head_pos = Some(pos);
                        }
                    } else if pname == "HumanoidRootPart"
                        || (root_pos.is_none() && (pname == "Torso" || pname == "UpperTorso"))
                    {
                        if let Some((_, pos, rot)) = read_part_prim_pos_rot(proc, offs, part) {
                            root_pos = Some(pos);
                            if rot.is_some() {
                                root_rot = rot;
                            }
                        }
                    }
                    if collect_chams && pname != "HumanoidRootPart" && chams_parts.len() < 18 {
                        if let Some(obb) = read_part_obstacle(proc, offs, part) {
                            chams_parts.push(obb);
                        }
                    }
                }
            }

            if !has_humanoid || health <= 0.0 || (head_pos.is_none() && root_pos.is_none()) {
                continue;
            }
            if solo_mode {
                char_count += 1;
            }

            entities.push(EntitySnapshot {
                instance_addr: inst,
                name: mname,
                is_player: is_player_char,
                team_color,
                health,
                max_health,
                head_pos,
                root_pos,
                root_rot,
                chams_parts,
            });
        }

        Ok(FrameSnapshot {
            place_id,
            cam_ptr,
            cam_pos,
            cam_rot,
            fov_deg,
            local_team_color,
            local_neutral,
            player_count,
            char_count,
            player_names,
            local_char,
            entities,
            obstacles,
        })
    }
}

#[cfg(target_os = "windows")]
pub use reader::read_frame_snapshot;
