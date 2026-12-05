use rgpre::import::savegame::{
    SaveActorBinding, SaveActorController, SaveObject, encode_save_objects, load_save_slot,
    parse_save_objects,
};

fn owner(object: &SaveObject) -> SaveActorBinding {
    SaveActorBinding {
        object_id: object.object_id,
        runtime_identifier: object.runtime_identifier(),
    }
}

fn changed() -> SaveActorController {
    SaveActorController {
        script_control: 255,
        heading_change: i16::MIN,
        rope_wait: 254,
        sliding_state: 253,
        falling_state: 252,
        queued_motion: 251,
        living_state: 250,
        extra_time: 249,
        pending_action: u32::MAX,
        accepted_action: 0x80000001,
        action_time: 248,
        arms_time: 247,
        jump_time: 246,
        jump_height: 245,
        fall_origin_q8: i32::MIN,
        fall_timer: 244,
        accumulated_displacement_q8: i32::MAX,
        last_direction: 243,
        movement_counter: 242,
        collision_response: 0xfedcba98,
        collision_age: 241,
        overlap_identifier: u16::MAX,
        surface: 240,
        surface_time: 239,
        ai_type: 238,
        ai_mode: 237,
        ai_delay: 236,
        ai_variables: [i16::MIN, i16::MAX],
        ai_length: -1234567,
        weapon_drawn: 235,
        torch_timer: 234,
        extinguished_torch_timer: 233,
        held_item: 232,
        motion_q8: [i32::MIN, 17, i32::MAX],
        ledge_position_q8: [-19, 23, -29],
        hand_position_q8: [31, -37, 41],
        hand_angles: [-4097, 8193, i32::MIN],
        grip: [i16::MIN, i16::MAX],
        scabbard: [-317, 419],
        active: 231,
        hidden: 230,
        dead: 229,
        invisible: 228,
        message_index: 227,
        broadcast_index: 226,
        anchor: 225,
    }
}

fn roundtrip(mut object: SaveObject) {
    let original = object.clone();
    let before = original.actor_state().unwrap();
    let binding = owner(&object);
    object.replace_controller(binding, changed()).unwrap();
    let bytes = encode_save_objects(&[object.clone()]).unwrap();
    let decoded = parse_save_objects(&bytes).unwrap().remove(0);
    let actual = decoded.actor_state().unwrap();
    assert_eq!(actual.controller, changed());
    assert_eq!(actual.spatial, before.spatial);
    assert_eq!(actual.references, before.references);
    assert_eq!(actual.model_transform, before.model_transform);
    let mut execution = original.script_continuation();
    execution.anchor = changed().anchor;
    assert_eq!(decoded.script_continuation(), execution);
    assert_eq!(decoded.task_slots(), original.task_slots());
    object
        .replace_controller(binding, before.controller)
        .unwrap();
    assert_eq!(
        object, original,
        "unrelated body or optional allocation changed"
    );
    for wrong in [
        SaveActorBinding {
            object_id: binding.object_id.wrapping_add(1),
            ..binding
        },
        SaveActorBinding {
            runtime_identifier: binding.runtime_identifier.wrapping_add(1),
            ..binding
        },
    ] {
        assert!(object.replace_controller(wrong, changed()).is_err());
        assert_eq!(object, original);
    }
}

#[test]
fn complete_controller_replacement_preserves_unrelated_records_and_all_bits() {
    let mut bytes = vec![0; 4 + 9 + 783 + 48];
    bytes[..4].copy_from_slice(&840u32.to_le_bytes());
    bytes[4..8].copy_from_slice(&7i32.to_le_bytes());
    for offset in [8, 12, 0x1d4, 0x23b] {
        bytes[13 + offset..17 + offset].copy_from_slice(&(-1i32).to_le_bytes());
    }
    let mut object = parse_save_objects(&bytes).unwrap().remove(0);
    roundtrip(object.clone());
    let binding = owner(&object);
    let original = object.clone();
    object.script_state = Some([0; 422]);
    let malformed = object.clone();
    let error = object
        .replace_controller(binding, changed())
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("actor 7") && error.contains("controller"),
        "{error}"
    );
    assert_eq!(object, malformed);
    object = original;
    object.opaque_60 = Some([0; 60]);
    let malformed = object.clone();
    assert!(object.replace_controller(binding, changed()).is_err());
    assert_eq!(object, malformed);
}

#[test]
fn authentic_controller_replacement_preserves_conditional_allocations() {
    let Some(path) = std::env::var_os("CYRUS_ORIGINAL_SAVE") else {
        eprintln!("skipped: controller replacement requires CYRUS_ORIGINAL_SAVE");
        return;
    };
    let slot = load_save_slot(path).unwrap();
    let section = slot
        .game
        .sections
        .iter()
        .find(|section| section.name == *b"SMOB")
        .unwrap();
    let objects = parse_save_objects(&section.data).unwrap();
    assert!(!objects.is_empty());
    eprintln!(
        "controller inverse world {}: {} objects",
        slot.game.metadata.world_id,
        objects.len()
    );
    for object in objects {
        roundtrip(object);
    }
}
