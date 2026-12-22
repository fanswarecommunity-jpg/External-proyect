use serde::Serialize;
use serde_json::Value;

pub const EMBEDDED_OFFSETS_JSON: &str = include_str!("../assets/Offsets.json");

#[derive(Debug, Clone, Serialize)]
pub struct OffsetMetadata {
    pub source: String,
    pub roblox_version: String,
    pub client_version: String,
    pub dumped_at: String,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct RobloxOffsets {
    pub meta: OffsetMetadata,

    // FakeDataModel -> DataModel
    pub fake_datamodel_pointer: usize,
    pub fake_datamodel_real_datamodel: usize,

    // Instance
    pub instance_name_container: usize,
    pub instance_name: usize,
    pub instance_class_descriptor: usize,
    pub instance_class_name: usize,
    pub instance_parent: usize,
    pub instance_children_start: usize,
    pub instance_children_end: usize,
    pub instance_children_layout: usize,

    // DataModel
    pub datamodel_place_id: usize,
    pub datamodel_game_id: usize,

    // Workspace & Camera
    pub workspace_current_camera: usize,
    pub camera_rotation: usize,
    pub camera_position: usize,
    pub camera_focus: usize,

    // Player
    pub player_local_player: usize,
    pub player_team_color: usize,
    pub player_neutral: usize,
    pub player_camera_fov: usize,

    // Humanoid
    pub humanoid_health_xml: usize,
    pub humanoid_max_health: usize,
    pub humanoid_walk_speed: usize,
    pub humanoid_platform_stand: usize,

    // BasePart & Primitive
    pub basepart_primitive: usize,
    pub basepart_transparency: usize,
    pub basepart_can_collide: Option<usize>,
    pub primitive_position: usize,
    pub primitive_rotation: usize,
    pub primitive_size: usize,
}

fn opt_offset(offsets: &Value, class: &str, field: &str) -> Option<usize> {
    offsets
        .get(class)
        .and_then(|c| c.get(field))
        .and_then(|v| v.as_u64())
        .and_then(|v| usize::try_from(v).ok())
}

fn req_offset(offsets: &Value, class: &str, field: &str) -> Result<usize, String> {
    let val = offsets
        .get(class)
        .and_then(|c| c.get(field))
        .and_then(|v| v.as_u64())
        .ok_or_else(|| format!("Missing required offset {class}.{field} in Offsets.json"))?;
    usize::try_from(val)
        .map_err(|_| format!("Offset {class}.{field} ({val}) exceeds platform pointer size"))
}

fn req_str(root: &Value, key: &str) -> String {
    root.get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string()
}

impl RobloxOffsets {
    pub fn from_embedded() -> Result<Self, String> {
        Self::from_json_str(EMBEDDED_OFFSETS_JSON)
    }

    pub fn from_json_str(raw: &str) -> Result<Self, String> {
        let root: Value =
            serde_json::from_str(raw).map_err(|e| format!("Invalid Offsets.json: {e}"))?;
        let offsets = root
            .get("Offsets")
            .ok_or_else(|| "Offsets.json is missing top-level 'Offsets' object".to_string())?;

        let meta = OffsetMetadata {
            source: req_str(&root, "Source"),
            roblox_version: req_str(&root, "Roblox Version"),
            client_version: req_str(&root, "Client Version"),
            dumped_at: req_str(&root, "Dumped At"),
        };

        Ok(Self {
            meta,
            fake_datamodel_pointer: req_offset(offsets, "FakeDataModel", "Pointer")?,
            fake_datamodel_real_datamodel: req_offset(offsets, "FakeDataModel", "RealDataModel")?,
            instance_name_container: req_offset(offsets, "Instance", "NameContainer")?,
            instance_name: req_offset(offsets, "Instance", "Name")?,
            instance_class_descriptor: req_offset(offsets, "Instance", "ClassDescriptor")?,
            instance_class_name: req_offset(offsets, "Instance", "ClassName")?,
            instance_parent: req_offset(offsets, "Instance", "Parent")?,
            instance_children_start: req_offset(offsets, "Instance", "ChildrenStart")?,
            instance_children_end: req_offset(offsets, "Instance", "ChildrenEnd")?,
            instance_children_layout: req_offset(offsets, "Instance", "ChildrenLayout")?,
            datamodel_place_id: req_offset(offsets, "DataModel", "PlaceId")?,
            datamodel_game_id: req_offset(offsets, "DataModel", "GameId")?,
            workspace_current_camera: req_offset(offsets, "Workspace", "CurrentCamera")?,
            camera_rotation: req_offset(offsets, "Camera", "Rotation")?,
            camera_position: req_offset(offsets, "Camera", "Position")?,
            camera_focus: req_offset(offsets, "Camera", "Focus")?,
            player_local_player: req_offset(offsets, "Player", "LocalPlayer")?,
            player_team_color: req_offset(offsets, "Player", "TeamColor")?,
            player_neutral: req_offset(offsets, "Player", "Neutral")?,
            player_camera_fov: req_offset(offsets, "Player", "CameraFieldOfView")?,
            humanoid_health_xml: req_offset(offsets, "Humanoid", "Health_XML")?,
            humanoid_max_health: req_offset(offsets, "Humanoid", "MaxHealth")?,
            humanoid_walk_speed: req_offset(offsets, "Humanoid", "WalkSpeed")?,
            humanoid_platform_stand: req_offset(offsets, "Humanoid", "PlatformStand")?,
            basepart_primitive: req_offset(offsets, "BasePart", "Primitive")?,
            basepart_transparency: req_offset(offsets, "BasePart", "Transparency")?,
            basepart_can_collide: opt_offset(offsets, "BasePart", "CanCollide"),
            primitive_position: req_offset(offsets, "Primitive", "Position")?,
            primitive_rotation: req_offset(offsets, "Primitive", "Rotation")?,
            primitive_size: req_offset(offsets, "Primitive", "Size")?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_offsets_load_and_match_build() {
        let offs = RobloxOffsets::from_embedded().expect("embedded Offsets.json should parse");
        assert_eq!(offs.meta.roblox_version, "version-c1f9d027352b4852");
        assert_eq!(offs.meta.client_version, "0.751.0.7511602");
        assert_eq!(offs.fake_datamodel_pointer, 155_243_344);
        assert_eq!(offs.fake_datamodel_real_datamodel, 504);
        assert_eq!(offs.workspace_current_camera, 1232);
        assert_eq!(offs.player_local_player, 280);
        assert_eq!(offs.basepart_primitive, 376);
        assert_eq!(offs.primitive_position, 212);
    }

    #[test]
    fn missing_offset_is_rejected_not_zero() {
        let bad = r#"{"Offsets":{"FakeDataModel":{"Pointer":123}}}"#;
        let err = RobloxOffsets::from_json_str(bad).unwrap_err();
        assert!(err.contains("FakeDataModel.RealDataModel"));
    }
}
