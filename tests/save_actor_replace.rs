use rgpre::import::savegame::{
    SaveActorBinding, SaveObject, encode_save_objects, load_save_slot, parse_save_objects,
};

fn synthetic() -> SaveObject {
    let mut bytes = vec![0; 4 + 9 + 783 + 48];
    bytes[..4].copy_from_slice(&840u32.to_le_bytes());
    bytes[4..8].copy_from_slice(&7i32.to_le_bytes());
    for offset in [8, 12, 0x1d4, 0x23b] {
        bytes[13 + offset..17 + offset].copy_from_slice(&(-1i32).to_le_bytes());
    }
    parse_save_objects(&bytes).unwrap().remove(0)
}

fn binding(object: &SaveObject) -> SaveActorBinding {
    SaveActorBinding {
        object_id: object.object_id,
        runtime_identifier: object.runtime_identifier(),
    }
}

fn changed_roundtrip(mut object: SaveObject) {
    let original = object.clone();
    let state = object.actor_state().unwrap();
    let mut spatial = state.spatial;
    spatial.position_q8 = [i32::MIN, 23, i32::MAX];
    spatial.attached_position_q8 = [1, 2, 3];
    spatial.previous_attached_position_q8 = [4, 5, 6];
    spatial.initial_position_q8 = [7, 8, 9];
    spatial.previous_position_q8 = [10, 11, 12];
    spatial.water_rollback_position_q8 = [13, 14, 15];
    spatial.stable_validity = 255;
    spatial.stored_stable_position_q8 = [16, 17, 18];
    spatial.stable_position_q8 = Some(spatial.stored_stable_position_q8);
    spatial.angles = [-4097, 9999, 0];
    spatial.attached_angles = [19, 20, 21];
    spatial.previous_attached_angles = [22, 23, 24];
    spatial.initial_angles = [25, 26, 27];
    spatial.previous_angles = [28, 29, 30];
    let mut model = state.model_transform;
    model.translation_bits = [-0.0f32, 1.25, -19.5].map(f32::to_bits);
    model.matrix_bits =
        [[0.5f32, 0.25, -0.0], [1.0, 2.0, 3.0], [4.0, 5.0, 6.0]].map(|row| row.map(f32::to_bits));
    let owner = binding(&object);
    object.replace_spatial_model(owner, spatial, model).unwrap();
    let encoded = encode_save_objects(&[object.clone()]).unwrap();
    let decoded = parse_save_objects(&encoded).unwrap().remove(0);
    let replaced = decoded.actor_state().unwrap();
    assert_eq!(replaced.spatial, spatial);
    assert_eq!(replaced.model_transform, model);
    assert_eq!(replaced.controller, state.controller);
    assert_eq!(replaced.references, state.references);
    // Restoring only these fields must restore the entire retained record.
    object
        .replace_spatial_model(owner, state.spatial, state.model_transform)
        .unwrap();
    assert_eq!(object, original);
}

#[test]
fn packed_changed_spatial_and_independent_model_roundtrip() {
    changed_roundtrip(synthetic());
}

#[test]
fn packed_replacement_rejects_owner_nonfinite_and_contradictory_state_atomically() {
    let mut object = synthetic();
    let original = object.clone();
    let state = object.actor_state().unwrap();
    let owner = binding(&object);
    for wrong in [
        SaveActorBinding {
            object_id: 8,
            ..owner
        },
        SaveActorBinding {
            runtime_identifier: 1,
            ..owner
        },
    ] {
        assert!(
            object
                .replace_spatial_model(wrong, state.spatial, state.model_transform)
                .unwrap_err()
                .to_string()
                .contains("actor 7")
        );
        assert_eq!(object, original);
    }
    for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        for matrix in [false, true] {
            let mut model = state.model_transform;
            if matrix {
                model.matrix_bits[2][2] = value.to_bits();
            } else {
                model.translation_bits[2] = value.to_bits();
            }
            assert!(
                object
                    .replace_spatial_model(owner, state.spatial, model)
                    .is_err()
            );
            assert_eq!(object, original);
        }
    }
    for valid in [0, 1] {
        let mut spatial = state.spatial;
        spatial.stable_validity = valid;
        spatial.stable_position_q8 = if valid == 0 { Some([0; 3]) } else { None };
        assert!(
            object
                .replace_spatial_model(owner, spatial, state.model_transform)
                .is_err()
        );
        assert_eq!(object, original);
    }
    let mut spatial = state.spatial;
    spatial.stable_validity = 1;
    spatial.stable_position_q8 = Some([1; 3]);
    assert!(
        object
            .replace_spatial_model(owner, spatial, state.model_transform)
            .is_err()
    );
    assert_eq!(object, original);
    // Invalid conditional storage must reject before any write.
    object.opaque_60 = Some([0; 60]);
    let malformed = object.clone();
    assert!(
        object
            .replace_spatial_model(owner, state.spatial, state.model_transform)
            .is_err()
    );
    assert_eq!(object, malformed);
}

#[test]
fn authentic_world1_world20_world30_changed_packed_roundtrips() {
    let Some(group) = std::env::var_os("REDGUARD_ORIGINAL_SAVE_DIR") else {
        eprintln!("skipping packed actor replacement: REDGUARD_ORIGINAL_SAVE_DIR unset");
        return;
    };
    let original = std::env::var_os("CYRUS_ORIGINAL_SAVE").expect("world30 original slot required");
    for path in [
        std::path::PathBuf::from(&group).join("SAVEGAME.001"),
        std::path::PathBuf::from(group).join("SAVEGAME.002"),
        original.into(),
    ] {
        let slot = load_save_slot(&path).unwrap();
        let section = slot
            .game
            .sections
            .iter()
            .find(|s| s.name == *b"SMOB")
            .unwrap();
        let objects = parse_save_objects(&section.data).unwrap();
        assert!(!objects.is_empty(), "{}", path.display());
        let count = objects.len();
        for object in objects {
            changed_roundtrip(object);
        }
        eprintln!(
            "changed packed actor roundtrips: {} owners={count}",
            path.display()
        );
    }
}

fn execution_roundtrip(mut object: SaveObject) {
    let original = object.clone();
    let owner = binding(&object);
    let mut continuation = object.script_continuation();
    continuation.result = continuation.result.wrapping_add(1);
    continuation.saved_result ^= 0xff;
    continuation.anchor = continuation.anchor.wrapping_add(3);
    let mut tasks = object.task_slots();
    for (index, task) in tasks.iter_mut().enumerate() {
        task.status ^= 0x80;
        task.pause = task.pause.wrapping_add(1);
        task.timer = task.timer.wrapping_add(index as u16 + 17);
        for (word, value) in task.variables.iter_mut().enumerate() {
            *value ^= (index as u32 + 1) << (word * 8);
        }
    }
    object
        .replace_execution(owner, continuation, tasks)
        .unwrap();
    let decoded = parse_save_objects(&encode_save_objects(&[object.clone()]).unwrap())
        .unwrap()
        .remove(0);
    assert_eq!(decoded.script_continuation(), continuation);
    assert_eq!(decoded.task_slots(), tasks);
    assert_ne!(decoded, original);
    object
        .replace_execution(owner, original.script_continuation(), original.task_slots())
        .unwrap();
    assert_eq!(object, original, "unrelated packed state changed");
    let before = object.clone();
    for wrong in [
        SaveActorBinding {
            object_id: owner.object_id.wrapping_add(1),
            ..owner
        },
        SaveActorBinding {
            runtime_identifier: owner.runtime_identifier.wrapping_add(1),
            ..owner
        },
    ] {
        assert!(
            object
                .replace_execution(wrong, continuation, tasks)
                .is_err()
        );
        assert_eq!(object, before);
    }
    object.opaque_60 = if object.opaque_60.is_some() {
        None
    } else {
        Some([0; 60])
    };
    let malformed = object.clone();
    assert!(
        object
            .replace_execution(owner, continuation, tasks)
            .is_err()
    );
    assert_eq!(object, malformed);
}

#[test]
fn packed_actor_execution_preserves_all_unrelated_bytes_and_rejects_identity_or_framing() {
    execution_roundtrip(synthetic());
}

#[test]
fn authentic_world1_world20_world30_changed_execution_roundtrips() {
    let Some(group) = std::env::var_os("REDGUARD_ORIGINAL_SAVE_DIR") else {
        eprintln!("skipping packed actor execution: REDGUARD_ORIGINAL_SAVE_DIR unset");
        return;
    };
    let original = std::env::var_os("CYRUS_ORIGINAL_SAVE").expect("world30 original slot required");
    for path in [
        std::path::PathBuf::from(&group).join("SAVEGAME.001"),
        std::path::PathBuf::from(group).join("SAVEGAME.002"),
        original.into(),
    ] {
        let slot = load_save_slot(&path).unwrap();
        let section = slot
            .game
            .sections
            .iter()
            .find(|s| s.name == *b"SMOB")
            .unwrap();
        let objects = parse_save_objects(&section.data).unwrap();
        assert!(!objects.is_empty());
        let count = objects.len();
        for object in objects {
            execution_roundtrip(object);
        }
        eprintln!(
            "changed packed execution roundtrips: {} owners={count}",
            path.display()
        );
    }
}

fn script_control_roundtrip(mut object: SaveObject) {
    let original = object.clone();
    let owner = binding(&object);
    for value in [0, 1, 2, 4, 8, 16, 128, 255] {
        object.replace_script_control(owner, value).unwrap();
        let decoded = parse_save_objects(&encode_save_objects(&[object.clone()]).unwrap())
            .unwrap()
            .remove(0);
        assert_eq!(
            decoded.actor_state().unwrap().controller.script_control,
            value
        );
        object
            .replace_script_control(
                owner,
                original.actor_state().unwrap().controller.script_control,
            )
            .unwrap();
        assert_eq!(object, original);
    }
    for wrong in [
        SaveActorBinding {
            object_id: owner.object_id.wrapping_add(1),
            ..owner
        },
        SaveActorBinding {
            runtime_identifier: owner.runtime_identifier.wrapping_add(1),
            ..owner
        },
    ] {
        assert!(object.replace_script_control(wrong, 255).is_err());
        assert_eq!(object, original);
    }
    object.opaque_60 = if object.opaque_60.is_some() {
        None
    } else {
        Some([0; 60])
    };
    let malformed = object.clone();
    assert!(object.replace_script_control(owner, 255).is_err());
    assert_eq!(object, malformed);
}

#[test]
fn packed_script_control_preserves_unnamed_masks_and_rejects_atomically() {
    script_control_roundtrip(synthetic());
}

#[test]
fn authentic_world1_world20_world30_changed_script_control() {
    let Some(group) = std::env::var_os("REDGUARD_ORIGINAL_SAVE_DIR") else {
        eprintln!("skipping script-control export: REDGUARD_ORIGINAL_SAVE_DIR unset");
        return;
    };
    let original = std::env::var_os("CYRUS_ORIGINAL_SAVE").expect("world30 original slot required");
    for path in [
        std::path::PathBuf::from(&group).join("SAVEGAME.001"),
        std::path::PathBuf::from(group).join("SAVEGAME.002"),
        original.into(),
    ] {
        let slot = load_save_slot(&path).unwrap();
        let section = slot
            .game
            .sections
            .iter()
            .find(|s| s.name == *b"SMOB")
            .unwrap();
        let objects = parse_save_objects(&section.data).unwrap();
        assert!(!objects.is_empty());
        let count = objects.len();
        for object in objects {
            script_control_roundtrip(object);
        }
        eprintln!(
            "changed packed script-control: {} owners={count}",
            path.display()
        );
    }
}

fn rope_wait_roundtrip(mut object: SaveObject) {
    let original = object.clone();
    let owner = binding(&object);
    for value in [0, 1, 2, 4, 8, 16, 128, 255] {
        object.replace_rope_wait(owner, value).unwrap();
        let decoded = parse_save_objects(&encode_save_objects(&[object.clone()]).unwrap())
            .unwrap()
            .remove(0);
        assert_eq!(decoded.actor_state().unwrap().controller.rope_wait, value);
        object
            .replace_rope_wait(owner, original.actor_state().unwrap().controller.rope_wait)
            .unwrap();
        assert_eq!(object, original);
    }
    for wrong in [
        SaveActorBinding {
            object_id: owner.object_id.wrapping_add(1),
            ..owner
        },
        SaveActorBinding {
            runtime_identifier: owner.runtime_identifier.wrapping_add(1),
            ..owner
        },
    ] {
        assert!(object.replace_rope_wait(wrong, 255).is_err());
        assert_eq!(object, original);
    }
    object.opaque_60 = if object.opaque_60.is_some() {
        None
    } else {
        Some([0; 60])
    };
    let malformed = object.clone();
    assert!(object.replace_rope_wait(owner, 255).is_err());
    assert_eq!(object, malformed);
}

#[test]
fn packed_rope_wait_preserves_full_byte_and_rejects_atomically() {
    rope_wait_roundtrip(synthetic());
}

#[test]
fn authentic_world1_world20_world30_changed_rope_wait() {
    let Some(group) = std::env::var_os("REDGUARD_ORIGINAL_SAVE_DIR") else {
        eprintln!("skipping rope-wait export: REDGUARD_ORIGINAL_SAVE_DIR unset");
        return;
    };
    let original = std::env::var_os("CYRUS_ORIGINAL_SAVE").expect("world30 original slot required");
    for path in [
        std::path::PathBuf::from(&group).join("SAVEGAME.001"),
        std::path::PathBuf::from(group).join("SAVEGAME.002"),
        original.into(),
    ] {
        let slot = load_save_slot(&path).unwrap();
        let section = slot
            .game
            .sections
            .iter()
            .find(|s| s.name == *b"SMOB")
            .unwrap();
        let objects = parse_save_objects(&section.data).unwrap();
        assert!(!objects.is_empty());
        let count = objects.len();
        for object in objects {
            rope_wait_roundtrip(object);
        }
        eprintln!(
            "changed packed rope-wait: {} owners={count}",
            path.display()
        );
    }
}

fn heading_change_roundtrip(mut object: SaveObject) {
    let original = object.clone();
    let owner = binding(&object);
    for value in [i16::MIN, -2049, -1, 0, 1, 2048, i16::MAX] {
        object.replace_heading_change(owner, value).unwrap();
        let decoded = parse_save_objects(&encode_save_objects(&[object.clone()]).unwrap())
            .unwrap()
            .remove(0);
        assert_eq!(
            decoded.actor_state().unwrap().controller.heading_change,
            value
        );
        object
            .replace_heading_change(
                owner,
                original.actor_state().unwrap().controller.heading_change,
            )
            .unwrap();
        assert_eq!(object, original);
    }
    for wrong in [
        SaveActorBinding {
            object_id: owner.object_id.wrapping_add(1),
            ..owner
        },
        SaveActorBinding {
            runtime_identifier: owner.runtime_identifier.wrapping_add(1),
            ..owner
        },
    ] {
        assert!(object.replace_heading_change(wrong, 255).is_err());
        assert_eq!(object, original);
    }
    object.opaque_60 = if object.opaque_60.is_some() {
        None
    } else {
        Some([0; 60])
    };
    let malformed = object.clone();
    assert!(object.replace_heading_change(owner, 255).is_err());
    assert_eq!(object, malformed);
}

#[test]
fn packed_heading_change_preserves_signed_word_and_rejects_atomically() {
    heading_change_roundtrip(synthetic());
}

#[test]
fn authentic_world1_world20_world30_changed_heading_change() {
    let Some(group) = std::env::var_os("REDGUARD_ORIGINAL_SAVE_DIR") else {
        eprintln!("skipping heading-change export: REDGUARD_ORIGINAL_SAVE_DIR unset");
        return;
    };
    let original = std::env::var_os("CYRUS_ORIGINAL_SAVE").expect("world30 original slot required");
    for path in [
        std::path::PathBuf::from(&group).join("SAVEGAME.001"),
        std::path::PathBuf::from(group).join("SAVEGAME.002"),
        original.into(),
    ] {
        let slot = load_save_slot(&path).unwrap();
        let section = slot
            .game
            .sections
            .iter()
            .find(|s| s.name == *b"SMOB")
            .unwrap();
        let objects = parse_save_objects(&section.data).unwrap();
        assert!(!objects.is_empty());
        let count = objects.len();
        for object in objects {
            heading_change_roundtrip(object);
        }
        eprintln!(
            "changed packed heading-change: {} owners={count}",
            path.display()
        );
    }
}

fn motion_roundtrip(mut object: SaveObject) {
    let original = object.clone();
    let owner = binding(&object);
    for value in [[i32::MIN, -1, i32::MAX], [0, 1, -1], [2049, -4097, 1234567]] {
        object.replace_motion(owner, value).unwrap();
        let decoded = parse_save_objects(&encode_save_objects(&[object.clone()]).unwrap())
            .unwrap()
            .remove(0);
        assert_eq!(decoded.actor_state().unwrap().controller.motion_q8, value);
        object
            .replace_motion(owner, original.actor_state().unwrap().controller.motion_q8)
            .unwrap();
        assert_eq!(object, original);
    }
    for wrong in [
        SaveActorBinding {
            object_id: owner.object_id.wrapping_add(1),
            ..owner
        },
        SaveActorBinding {
            runtime_identifier: owner.runtime_identifier.wrapping_add(1),
            ..owner
        },
    ] {
        assert!(object.replace_motion(wrong, [1, 2, 3]).is_err());
        assert_eq!(object, original);
    }
    object.opaque_60 = if object.opaque_60.is_some() {
        None
    } else {
        Some([0; 60])
    };
    let malformed = object.clone();
    assert!(object.replace_motion(owner, [1, 2, 3]).is_err());
    assert_eq!(object, malformed);
}

#[test]
fn packed_motion_preserves_full_words_and_rejects_atomically() {
    motion_roundtrip(synthetic());
}

#[test]
fn authentic_world1_world20_world30_changed_motion() {
    let Some(group) = std::env::var_os("REDGUARD_ORIGINAL_SAVE_DIR") else {
        eprintln!("skipping motion export: REDGUARD_ORIGINAL_SAVE_DIR unset");
        return;
    };
    let original = std::env::var_os("CYRUS_ORIGINAL_SAVE").expect("world30 original slot required");
    for path in [
        std::path::PathBuf::from(&group).join("SAVEGAME.001"),
        std::path::PathBuf::from(group).join("SAVEGAME.002"),
        original.into(),
    ] {
        let slot = load_save_slot(&path).unwrap();
        let section = slot
            .game
            .sections
            .iter()
            .find(|s| s.name == *b"SMOB")
            .unwrap();
        let objects = parse_save_objects(&section.data).unwrap();
        assert!(!objects.is_empty());
        let count = objects.len();
        for object in objects {
            motion_roundtrip(object);
        }
        eprintln!("changed packed motion: {} owners={count}", path.display());
    }
}

fn support_roundtrip(objects: Vec<SaveObject>) {
    use rgpre::import::savegame::SaveActorOwners;
    let bindings: Vec<_> = objects.iter().map(binding).collect();
    let owners = SaveActorOwners::bind(&objects, &bindings).unwrap();
    for (index, original) in objects.iter().enumerate() {
        let mut object = original.clone();
        let owner = binding(original);
        for target in [Some(objects[(index + 1) % objects.len()].object_id), None] {
            object.replace_support(owner, target, &owners).unwrap();
            let decoded = parse_save_objects(&encode_save_objects(&[object.clone()]).unwrap())
                .unwrap()
                .remove(0);
            assert_eq!(decoded.support_object_id(), target);
            object
                .replace_support(owner, original.support_object_id(), &owners)
                .unwrap();
            assert_eq!(&object, original);
        }
        for invalid in [Some(-1), Some(i32::MIN)] {
            assert!(object.replace_support(owner, invalid, &owners).is_err());
            assert_eq!(&object, original);
        }
        let wrong = SaveActorBinding {
            runtime_identifier: owner.runtime_identifier.wrapping_add(1),
            ..owner
        };
        assert!(object.replace_support(wrong, None, &owners).is_err());
        assert_eq!(&object, original);
        object.opaque_60 = if object.opaque_60.is_some() {
            None
        } else {
            Some([0; 60])
        };
        let malformed = object.clone();
        assert!(object.replace_support(owner, None, &owners).is_err());
        assert_eq!(object, malformed);
    }
}

#[test]
fn packed_support_identity_replacement_is_atomic() {
    let first = synthetic();
    let mut second = first.clone();
    second.object_id = 8;
    support_roundtrip(vec![first, second]);
}

#[test]
fn authentic_world1_world20_world30_changed_support_reference() {
    let Some(group) = std::env::var_os("REDGUARD_ORIGINAL_SAVE_DIR") else {
        eprintln!("skipping support export: REDGUARD_ORIGINAL_SAVE_DIR unset");
        return;
    };
    let original = std::env::var_os("CYRUS_ORIGINAL_SAVE").expect("world30 original slot required");
    for path in [
        std::path::PathBuf::from(&group).join("SAVEGAME.001"),
        std::path::PathBuf::from(group).join("SAVEGAME.002"),
        original.into(),
    ] {
        let slot = load_save_slot(path).unwrap();
        let section = slot
            .game
            .sections
            .iter()
            .find(|s| s.name == *b"SMOB")
            .unwrap();
        support_roundtrip(parse_save_objects(&section.data).unwrap());
    }
}

#[test]
fn authentic_position_link_owner_changes_preserve_complete_records() {
    use rgpre::import::savegame::SaveActorOwners;
    let Some(group) = std::env::var_os("REDGUARD_ORIGINAL_SAVE_DIR") else {
        eprintln!("skipping position-link replacement: REDGUARD_ORIGINAL_SAVE_DIR unset");
        return;
    };
    let original = std::env::var_os("CYRUS_ORIGINAL_SAVE").expect("world30 original slot required");
    for path in [
        std::path::PathBuf::from(&group).join("SAVEGAME.001"),
        std::path::PathBuf::from(group).join("SAVEGAME.002"),
        original.into(),
    ] {
        let slot = load_save_slot(&path).unwrap();
        let section = slot
            .game
            .sections
            .iter()
            .find(|s| s.name == *b"SMOB")
            .unwrap();
        let objects = parse_save_objects(&section.data).unwrap();
        let bindings: Vec<_> = objects.iter().map(binding).collect();
        let owners = SaveActorOwners::bind(&objects, &bindings).unwrap();
        let mut count = 0;
        for original in &objects {
            let Some(link) = original.position_link().unwrap() else {
                let mut absent = original.clone();
                assert!(
                    absent
                        .replace_position_link_owner(binding(original), None, &owners)
                        .is_err()
                );
                assert_eq!(&absent, original);
                continue;
            };
            let target = objects
                .iter()
                .find(|o| Some(o.object_id) != link.owner && o.object_id != original.object_id)
                .unwrap()
                .object_id;
            let mut changed = original.clone();
            changed
                .replace_position_link_owner(binding(original), Some(target), &owners)
                .unwrap();
            assert_eq!(
                changed.position_link().unwrap().unwrap().owner,
                Some(target)
            );
            let packed = encode_save_objects(&[changed.clone()]).unwrap();
            let mut decoded = parse_save_objects(&packed).unwrap().remove(0);
            assert_eq!(decoded, changed);
            decoded
                .replace_position_link_owner(binding(original), None, &owners)
                .unwrap();
            assert_eq!(decoded.position_link().unwrap().unwrap().owner, None);
            decoded
                .replace_position_link_owner(binding(original), link.owner, &owners)
                .unwrap();
            assert_eq!(&decoded, original);
            let mut expected = original.clone();
            expected.opaque_60.as_mut().unwrap()[..4].copy_from_slice(&target.to_le_bytes());
            assert_eq!(changed, expected, "unrelated record bytes changed");
            for invalid in [Some(-1), Some(i32::MAX)] {
                let before = changed.clone();
                assert!(
                    changed
                        .replace_position_link_owner(binding(original), invalid, &owners)
                        .is_err()
                );
                assert_eq!(changed, before);
            }
            let before = changed.clone();
            let mut wrong = binding(original);
            wrong.runtime_identifier ^= 1;
            assert!(
                changed
                    .replace_position_link_owner(wrong, None, &owners)
                    .is_err()
            );
            assert_eq!(changed, before);
            changed.body[0x21..0x25].copy_from_slice(&0u32.to_le_bytes());
            let malformed = changed.clone();
            assert!(
                changed
                    .replace_position_link_owner(binding(original), None, &owners)
                    .is_err()
            );
            assert_eq!(changed, malformed);
            count += 1;
        }
        assert!(count > 0, "authentic position-link allocation required");
        eprintln!(
            "world{} changed position-link owner records={count}",
            slot.game.metadata.world_id
        );
    }
}

#[test]
fn authentic_position_link_state_changes_preserve_allocation_tails() {
    use rgpre::import::savegame::SaveActorOwners;
    let Some(group) = std::env::var_os("REDGUARD_ORIGINAL_SAVE_DIR") else {
        eprintln!("skipping position-link state: REDGUARD_ORIGINAL_SAVE_DIR unset");
        return;
    };
    let original = std::env::var_os("CYRUS_ORIGINAL_SAVE").expect("world30 original slot required");
    for path in [
        std::path::PathBuf::from(&group).join("SAVEGAME.001"),
        std::path::PathBuf::from(group).join("SAVEGAME.002"),
        original.into(),
    ] {
        let slot = load_save_slot(path).unwrap();
        let section = slot
            .game
            .sections
            .iter()
            .find(|s| s.name == *b"SMOB")
            .unwrap();
        let objects = parse_save_objects(&section.data).unwrap();
        let initialized: Vec<_> = objects.iter().map(binding).collect();
        let owners = SaveActorOwners::bind(&objects, &initialized).unwrap();
        let mut count = 0;
        for original in &objects {
            let Some(retained) = original.position_link().unwrap() else {
                continue;
            };
            let target = objects
                .iter()
                .find(|o| o.object_id != original.object_id)
                .unwrap()
                .object_id;
            let mut state = retained;
            state.owner = Some(target);
            state.offset_q8 = [i32::MIN, 19, i32::MAX];
            state.position_q8 = [31, -47, 59];
            state.previous_position_q8 = [-61, 73, -89];
            let mut changed = original.clone();
            changed
                .replace_position_link(binding(original), state, &owners)
                .unwrap();
            assert_eq!(changed.position_link().unwrap(), Some(state));
            let mut expected = original.clone();
            let allocation = expected.opaque_60.as_mut().unwrap();
            for (bytes, value) in allocation[..40].as_chunks_mut::<4>().0.iter_mut().zip(
                std::iter::once(target)
                    .chain(state.offset_q8)
                    .chain(state.position_q8)
                    .chain(state.previous_position_q8),
            ) {
                bytes.copy_from_slice(&value.to_le_bytes());
            }
            assert_eq!(changed, expected, "unrelated complete-record bytes changed");
            let packed = encode_save_objects(&[changed.clone()]).unwrap();
            assert_eq!(parse_save_objects(&packed).unwrap(), [changed.clone()]);
            state.owner = None;
            changed
                .replace_position_link(binding(original), state, &owners)
                .unwrap();
            assert_eq!(changed.position_link().unwrap(), Some(state));
            assert_eq!(
                &changed.opaque_60.as_ref().unwrap()[4..],
                &expected.opaque_60.as_ref().unwrap()[4..]
            );
            for invalid in [Some(-1), Some(i32::MAX)] {
                let mut bad = state;
                bad.owner = invalid;
                let before = changed.clone();
                assert!(
                    changed
                        .replace_position_link(binding(original), bad, &owners)
                        .is_err()
                );
                assert_eq!(changed, before);
            }
            let mut wrong = binding(original);
            wrong.runtime_identifier ^= 1;
            let before = changed.clone();
            assert!(
                changed
                    .replace_position_link(wrong, state, &owners)
                    .is_err()
            );
            assert_eq!(changed, before);
            changed.body[0x21..0x25].copy_from_slice(&0u32.to_le_bytes());
            let malformed = changed.clone();
            assert!(
                changed
                    .replace_position_link(binding(original), state, &owners)
                    .is_err()
            );
            assert_eq!(changed, malformed);
            let mut absent = original.clone();
            absent.body[0x21..0x25].copy_from_slice(&0u32.to_le_bytes());
            absent.opaque_60 = None;
            let before = absent.clone();
            assert!(
                absent
                    .replace_position_link(binding(original), state, &owners)
                    .is_err()
            );
            assert_eq!(absent, before, "missing storage synthesized");
            count += 1;
        }
        assert!(count > 0, "authentic allocation required");
        eprintln!(
            "world{} changed position-link state records={count}",
            slot.game.metadata.world_id
        );
    }
}

fn allocation_roundtrip(original: &SaveObject, owners: &rgpre::import::savegame::SaveActorOwners) {
    use rgpre::import::savegame::{
        SavePositionLink, SavePositionLinkAllocation, SavePositionLinkCommand,
    };
    let receiver = binding(original);
    let state = SavePositionLinkAllocation {
        link: SavePositionLink {
            owner: Some(original.object_id),
            offset_q8: [i32::MIN, 7, i32::MAX],
            position_q8: [1, 2, 3],
            previous_position_q8: [-4, -5, -6],
        },
        command: SavePositionLinkCommand {
            invocation_words: [0x12345678, u32::MAX, 0x89abcdef, 0xff807fff],
            point_value: 0xfedcba98,
        },
    };
    let mut object = original.clone();
    for current in [
        Some(state),
        None,
        Some(state),
        Some(SavePositionLinkAllocation {
            link: SavePositionLink {
                owner: None,
                ..state.link
            },
            ..state
        }),
    ] {
        object
            .replace_position_link_allocation(receiver, current, owners)
            .unwrap();
        let decoded = parse_save_objects(&encode_save_objects(&[object.clone()]).unwrap())
            .unwrap()
            .remove(0);
        assert_eq!(decoded.position_link_allocation().unwrap(), current);
        let mut unrelated = decoded.clone();
        unrelated.body[0x21..0x25].copy_from_slice(&original.body[0x21..0x25]);
        unrelated.opaque_60 = original.opaque_60;
        assert_eq!(&unrelated, original);
    }
    let prior = object.clone();
    for wrong in [
        SaveActorBinding {
            object_id: receiver.object_id.wrapping_add(1),
            ..receiver
        },
        SaveActorBinding {
            runtime_identifier: receiver.runtime_identifier.wrapping_add(1),
            ..receiver
        },
    ] {
        assert!(
            object
                .replace_position_link_allocation(wrong, None, owners)
                .is_err()
        );
        assert_eq!(object, prior);
    }
    let foreign = SavePositionLinkAllocation {
        link: SavePositionLink {
            owner: Some(i32::MIN),
            ..state.link
        },
        ..state
    };
    assert!(
        object
            .replace_position_link_allocation(receiver, Some(foreign), owners)
            .is_err()
    );
    assert_eq!(object, prior);
    object.body[0x21..0x25].copy_from_slice(&2u32.to_le_bytes());
    let malformed = object.clone();
    assert!(
        object
            .replace_position_link_allocation(receiver, None, owners)
            .is_err()
    );
    assert_eq!(object, malformed);
}

#[test]
fn complete_position_link_allocation_transitions_are_atomic() {
    use rgpre::import::savegame::SaveActorOwners;
    let object = synthetic();
    let owners = SaveActorOwners::bind(std::slice::from_ref(&object), &[binding(&object)]).unwrap();
    allocation_roundtrip(&object, &owners);
}

#[test]
fn authentic_complete_position_link_allocation_roundtrips() {
    use rgpre::import::savegame::SaveActorOwners;
    let Some(group) = std::env::var_os("REDGUARD_ORIGINAL_SAVE_DIR") else {
        eprintln!("skipping complete position-link allocation: REDGUARD_ORIGINAL_SAVE_DIR unset");
        return;
    };
    let world30 = std::env::var_os("CYRUS_ORIGINAL_SAVE").expect("world30 original slot required");
    for path in [
        std::path::PathBuf::from(&group).join("SAVEGAME.001"),
        std::path::PathBuf::from(group).join("SAVEGAME.002"),
        world30.into(),
    ] {
        let slot = load_save_slot(path).unwrap();
        let section = slot
            .game
            .sections
            .iter()
            .find(|s| s.name == *b"SMOB")
            .unwrap();
        let objects = parse_save_objects(&section.data).unwrap();
        let owners =
            SaveActorOwners::bind(&objects, &objects.iter().map(binding).collect::<Vec<_>>())
                .unwrap();
        assert!(!objects.is_empty());
        for object in &objects {
            allocation_roundtrip(object, &owners);
        }
        eprintln!(
            "complete allocation changed roundtrip: world{} owners={}",
            slot.game.metadata.world_id,
            objects.len()
        );
    }
}

fn changed_animation_request_roundtrip(mut object: SaveObject) {
    use rgpre::import::savegame::{SaveAnimationPlayback, SaveAnimationRequest};
    let original = object.clone();
    let owner = binding(&object);
    for next in [-1, 0, 255, i16::MIN, i16::MAX] {
        for next_speed in [0, 1, 255] {
            object
                .replace_animation_request(owner, SaveAnimationRequest { next, next_speed })
                .unwrap();
            let decoded = parse_save_objects(&encode_save_objects(&[object.clone()]).unwrap())
                .unwrap()
                .remove(0);
            let playback = SaveAnimationPlayback::from(decoded.animation_header.as_ref().unwrap());
            assert_eq!((playback.next, playback.next_speed), (next, next_speed));
            let mut unrelated = decoded;
            unrelated.animation_header.as_mut().unwrap()[2..5]
                .copy_from_slice(&original.animation_header.as_ref().unwrap()[2..5]);
            assert_eq!(unrelated, original);
        }
    }
    for wrong in [
        SaveActorBinding {
            object_id: owner.object_id.wrapping_add(1),
            ..owner
        },
        SaveActorBinding {
            runtime_identifier: owner.runtime_identifier.wrapping_add(1),
            ..owner
        },
    ] {
        let before = object.clone();
        assert!(
            object
                .replace_animation_request(
                    wrong,
                    SaveAnimationRequest {
                        next: 0,
                        next_speed: 1
                    }
                )
                .is_err()
        );
        assert_eq!(object, before);
    }
    object.animation_header = None;
    let malformed = object.clone();
    assert!(
        object
            .replace_animation_request(
                owner,
                SaveAnimationRequest {
                    next: 0,
                    next_speed: 1
                }
            )
            .is_err()
    );
    assert_eq!(object, malformed);
}

#[test]
fn animation_request_rejects_missing_allocation_without_mutation() {
    use rgpre::import::savegame::SaveAnimationRequest;
    let mut object = synthetic();
    let before = object.clone();
    let owner = binding(&object);
    assert!(
        object
            .replace_animation_request(
                owner,
                SaveAnimationRequest {
                    next: -1,
                    next_speed: 255
                }
            )
            .is_err()
    );
    assert_eq!(object, before);
}

#[test]
fn authentic_changed_animation_requests_preserve_unrelated_world_records() {
    let Some(group) = std::env::var_os("REDGUARD_ORIGINAL_SAVE_DIR") else {
        eprintln!("skipping animation requests: REDGUARD_ORIGINAL_SAVE_DIR unset");
        return;
    };
    let world30 = std::env::var_os("CYRUS_ORIGINAL_SAVE").expect("authentic world30 slot required");
    for path in [
        std::path::PathBuf::from(&group).join("SAVEGAME.001"),
        std::path::PathBuf::from(group).join("SAVEGAME.002"),
        world30.into(),
    ] {
        let slot = load_save_slot(path).unwrap();
        let section = slot
            .game
            .sections
            .iter()
            .find(|section| section.name == *b"SMOB")
            .unwrap();
        let objects = parse_save_objects(&section.data).unwrap();
        let mut count = 0;
        for object in objects
            .into_iter()
            .filter(|object| object.animation_header.is_some())
        {
            changed_animation_request_roundtrip(object);
            count += 1;
        }
        assert!(count > 0, "authentic world has no playback records");
        eprintln!(
            "world {} animation request owners {count}",
            slot.game.metadata.world_id
        );
    }
}
