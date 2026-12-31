//! Semantic retained actor values and saved-identity binding, without execution.
use super::SaveObject;
use crate::{Result, error::Error};
use std::collections::BTreeMap;

/// Local and family pose histories. Positions use signed Q8 map units; angles
/// retain complete signed words, with 2048 units per turn. Decoding does not wrap
/// script-written angles or refresh the family/model matrices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaveActorSpatial {
    pub position_q8: [i32; 3],
    pub attached_position_q8: [i32; 3],
    pub previous_attached_position_q8: [i32; 3],
    pub initial_position_q8: [i32; 3],
    pub previous_position_q8: [i32; 3],
    /// Separate end-of-update position retained for nonplayer water rollback.
    pub water_rollback_position_q8: [i32; 3],
    /// Preserve the byte as well as its nonzero validity interpretation.
    pub stable_validity: u8,
    pub stored_stable_position_q8: [i32; 3],
    pub stable_position_q8: Option<[i32; 3]>,
    pub angles: [i32; 3],
    pub attached_angles: [i32; 3],
    pub previous_attached_angles: [i32; 3],
    pub initial_angles: [i32; 3],
    pub previous_angles: [i32; 3],
}

/// Receiver-owned controller/property state copied by full object load. Bytes
/// retain their stored values; decoding neither enters a motion nor requests an
/// animation. Native consumers validate their supported motion/AI variants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaveActorController {
    pub script_control: u8,
    pub heading_change: i16,
    pub rope_wait: u8,
    pub sliding_state: u8,
    pub falling_state: u8,
    pub queued_motion: u8,
    pub living_state: u8,
    pub extra_time: u8,
    pub pending_action: u32,
    pub accepted_action: u32,
    pub action_time: u8,
    pub arms_time: u8,
    pub jump_time: u8,
    pub jump_height: u8,
    pub fall_origin_q8: i32,
    pub fall_timer: u8,
    pub accumulated_displacement_q8: i32,
    pub last_direction: u8,
    pub movement_counter: u8,
    pub collision_response: u32,
    pub collision_age: u8,
    pub overlap_identifier: u16,
    pub surface: u8,
    pub surface_time: u8,
    pub ai_type: u8,
    pub ai_mode: u8,
    pub ai_delay: u8,
    pub ai_variables: [i16; 2],
    pub ai_length: i32,
    pub weapon_drawn: u8,
    pub torch_timer: u8,
    /// Burning counter retained by dousing and consumed by the next lighting transition.
    pub extinguished_torch_timer: u8,
    pub held_item: u8,
    /// Retained move.vx/vy/vz words. Their motion-dependent roles include
    /// displacement, heading and speed; preserve them without deriving from pose.
    pub motion_q8: [i32; 3],
    pub ledge_position_q8: [i32; 3],
    pub hand_position_q8: [i32; 3],
    pub hand_angles: [i32; 3],
    pub grip: [i16; 2],
    pub scabbard: [i16; 2],
    /// Runtime object-update exclusion byte: zero admits ordinary updates.
    pub active: u8,
    pub hidden: u8,
    pub dead: u8,
    pub invisible: u8,
    pub message_index: u8,
    pub broadcast_index: u8,
    pub anchor: u8,
}

/// Saved object references are identities, never host pointers. The null saved
/// identities are zero and minus one, independently of allocation record identities
/// and the unsigned runtime identity word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaveActorReferences {
    pub parent: Option<i32>,
    pub linked: Option<i32>,
    pub support: Option<i32>,
    pub position_link_owner: Option<i32>,
}

/// Stored embedded model-instance transform, separate from logical Q8 position
/// and angles. IEEE single-precision bits retain the exact saved matrix history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaveActorTransform {
    /// Map-unit translation, with no renderer-axis conversion.
    pub translation_bits: [u32; 3],
    /// Row-major single-precision orientation matrix.
    pub matrix_bits: [[u32; 3]; 3],
}

impl SaveActorTransform {
    pub fn translation(self) -> [f32; 3] {
        self.translation_bits.map(f32::from_bits)
    }
    pub fn matrix(self) -> [[f32; 3]; 3] {
        self.matrix_bits.map(|row| row.map(f32::from_bits))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaveActorState {
    pub model_transform: SaveActorTransform,
    pub spatial: SaveActorSpatial,
    pub controller: SaveActorController,
    pub references: SaveActorReferences,
}

/// Native command context retained independently in a position-link allocation.
/// These four invocation words do not belong to any of the six actor task slots.
/// The elapsed/point word is stored separately and all bits are significant.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SavePositionLinkCommand {
    pub invocation_words: [u32; 4],
    pub point_value: u32,
}

/// Complete optional position-link allocation, including its independent command context.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavePositionLinkAllocation {
    pub link: SavePositionLink,
    pub command: SavePositionLinkCommand,
}

/// Retained position-link allocation, including caches after detachment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavePositionLink {
    pub owner: Option<i32>,
    pub offset_q8: [i32; 3],
    pub position_q8: [i32; 3],
    pub previous_position_q8: [i32; 3],
}

impl SaveObject {
    /// Replace the complete property-backed controller view of an ordinary actor.
    ///
    /// Saved/runtime identity and all conditional allocation framing validate
    /// before mutation. Raw bytes, masks and signed words retain every bit;
    /// this codec does not validate native motion or AI support. The Anchor byte
    /// is shared with `script_continuation().anchor`. Spatial history, model
    /// transforms, references, other execution fields and optional tails are unchanged.
    pub fn replace_controller(
        &mut self,
        owner: SaveActorBinding,
        controller: SaveActorController,
    ) -> Result<()> {
        if owner.object_id != self.object_id
            || owner.runtime_identifier != self.runtime_identifier()
        {
            return Err(Error::Parse(format!(
                "save game SMOB actor {}: controller owner identity mismatch",
                self.object_id
            )));
        }
        super::encode_save_objects(std::slice::from_ref(self)).map_err(|error| {
            Error::Parse(format!(
                "save game SMOB actor {} controller framing: {error}",
                self.object_id
            ))
        })?;
        self.actor_state()?;
        let mut body = self.body;
        for (offset, value) in [
            (0x1b, controller.script_control),
            (0x1b0, controller.rope_wait),
            (0x1b1, controller.sliding_state),
            (0x1b2, controller.falling_state),
            (0x1b3, controller.queued_motion),
            (0x1b4, controller.living_state),
            (0x1b5, controller.extra_time),
            (0x1be, controller.action_time),
            (0x1bf, controller.arms_time),
            (0x1c0, controller.jump_time),
            (0x1c1, controller.jump_height),
            (0x1c6, controller.fall_timer),
            (0x1cb, controller.last_direction),
            (0x1cc, controller.movement_counter),
            (0x1d1, controller.collision_age),
            (0x1dc, controller.surface),
            (0x1dd, controller.surface_time),
            (0x1de, controller.ai_type),
            (0x1df, controller.ai_mode),
            (0x1e0, controller.ai_delay),
            (0x1fd, controller.weapon_drawn),
            (0x1fe, controller.torch_timer),
            (0x1ff, controller.extinguished_torch_timer),
            (0x200, controller.held_item),
            (0x237, controller.active),
            (0x238, controller.hidden),
            (0x239, controller.dead),
            (0x23a, controller.invisible),
            (0x259, controller.message_index),
            (0x25a, controller.broadcast_index),
            (0x25b, controller.anchor),
        ] {
            body[offset] = value;
        }
        for (offset, value) in [
            (0x1a9, controller.heading_change as u16),
            (0x1d2, controller.overlap_identifier),
            (0x1e1, controller.ai_variables[0] as u16),
            (0x1e3, controller.ai_variables[1] as u16),
            (0x219, controller.grip[0] as u16),
            (0x21b, controller.grip[1] as u16),
            (0x21d, controller.scabbard[0] as u16),
            (0x21f, controller.scabbard[1] as u16),
        ] {
            body[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
        }
        for (offset, value) in [
            (0x1b6, controller.pending_action),
            (0x1ba, controller.accepted_action),
            (0x1c2, controller.fall_origin_q8 as u32),
            (0x1c7, controller.accumulated_displacement_q8 as u32),
            (0x1cd, controller.collision_response),
            (0x1e5, controller.ai_length as u32),
        ] {
            body[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (offset, triple) in [
            (0x15c, controller.motion_q8),
            (0x168, controller.ledge_position_q8),
            (0x201, controller.hand_position_q8),
            (0x20d, controller.hand_angles),
        ] {
            for (axis, value) in triple.into_iter().enumerate() {
                let start = offset + axis * 4;
                body[start..start + 4].copy_from_slice(&value.to_le_bytes());
            }
        }
        self.body = body;
        Ok(())
    }

    /// Replace the retained receiver script-control byte without normalizing masks.
    /// Saved object/runtime identity and packed framing validate before mutation.
    /// Every other byte remains unchanged. This does not bind installed script
    /// ownership, certify the remaining controller state or admit a complete slot.
    pub fn replace_script_control(&mut self, owner: SaveActorBinding, value: u8) -> Result<()> {
        if owner.object_id != self.object_id
            || owner.runtime_identifier != self.runtime_identifier()
        {
            return Err(Error::Parse(format!(
                "save game SMOB actor {}: script-control owner identity mismatch",
                self.object_id
            )));
        }
        super::encode_save_objects(std::slice::from_ref(self))?;
        self.body[0x1b] = value;
        Ok(())
    }

    /// Replace the independent receiver rope-grab cooldown byte without executing
    /// its countdown or changing the last-rope reference. Identity and full packed
    /// framing validate before mutation; every unrelated byte remains unchanged.
    /// This does not certify other controller fields or a complete save slot.
    pub fn replace_rope_wait(&mut self, owner: SaveActorBinding, value: u8) -> Result<()> {
        if owner.object_id != self.object_id
            || owner.runtime_identifier != self.runtime_identifier()
        {
            return Err(Error::Parse(format!(
                "save game SMOB actor {}: rope-wait owner identity mismatch",
                self.object_id
            )));
        }
        super::encode_save_objects(std::slice::from_ref(self))?;
        self.body[0x1b0] = value;
        Ok(())
    }

    /// Replace the retained signed heading-change word without recomputing pose.
    /// Identity and complete packed framing validate before mutation. The full
    /// signed word and every unrelated body, reference and tail byte are retained.
    /// This does not validate other controller fields or a complete save slot.
    pub fn replace_heading_change(&mut self, owner: SaveActorBinding, value: i16) -> Result<()> {
        if owner.object_id != self.object_id
            || owner.runtime_identifier != self.runtime_identifier()
        {
            return Err(Error::Parse(format!(
                "save game SMOB actor {}: heading-change owner identity mismatch",
                self.object_id
            )));
        }
        super::encode_save_objects(std::slice::from_ref(self))?;
        self.body[0x1a9..0x1ab].copy_from_slice(&value.to_le_bytes());
        Ok(())
    }

    /// Replace the supporting actor's saved identity in a bound population.
    /// None clears the reference, preserving an existing null encoding. Some(0),
    /// Some(-1), foreign identities, mismatched
    /// receiver identity and malformed framing reject before any mutation.
    /// Runtime pointers, actor poses and every unrelated record byte are unchanged.
    /// This does not certify other references or a complete save slot.
    pub fn replace_support(
        &mut self,
        owner: SaveActorBinding,
        support: Option<i32>,
        owners: &SaveActorOwners,
    ) -> Result<()> {
        if owner.object_id != self.object_id
            || owner.runtime_identifier != self.runtime_identifier()
        {
            return Err(Error::Parse(format!(
                "save game SMOB actor {}: support owner identity mismatch",
                self.object_id
            )));
        }
        owners.receiver(owner.object_id)?;
        if let Some(identity) = support {
            owners.reference_receiver(identity)?;
        }
        super::encode_save_objects(std::slice::from_ref(self))?;
        if support != self.support_object_id() {
            self.body[0x1d4..0x1d8].copy_from_slice(&support.unwrap_or(-1).to_le_bytes());
        }
        Ok(())
    }

    /// Replace only an existing position-link allocation's saved owner identity.
    /// None clears the owner while retaining its allocation, offset and caches.
    /// Receiver identity, target ownership and complete packed framing validate
    /// before mutation. Missing allocations reject rather than creating state.
    /// Every other reference, controller and tail byte remains unchanged.
    pub fn replace_position_link_owner(
        &mut self,
        owner: SaveActorBinding,
        target: Option<i32>,
        owners: &SaveActorOwners,
    ) -> Result<()> {
        let invalid = |field: &str| {
            Error::Parse(format!(
                "save game SMOB actor {}: position-link {field}",
                self.object_id
            ))
        };
        if owner.object_id != self.object_id
            || owner.runtime_identifier != self.runtime_identifier()
        {
            return Err(invalid("receiver identity mismatch"));
        }
        owners.receiver(owner.object_id)?;
        if let Some(target) = target {
            owners.reference_receiver(target)?;
        }
        super::encode_save_objects(std::slice::from_ref(self))?;
        let link = self
            .position_link()?
            .ok_or_else(|| invalid("allocation absent"))?;
        if link.owner != target {
            self.opaque_60.as_mut().unwrap()[..4]
                .copy_from_slice(&target.unwrap_or(-1).to_le_bytes());
        }
        Ok(())
    }

    /// Replace the represented state of an existing position-link allocation.
    /// Owner identities bind to the supplied saved population. Offset and both
    /// cache histories are independent signed Q8 words; no position is refreshed.
    /// Full framing and ownership validate before mutation. The remaining allocation
    /// bytes and every unrelated record byte stay exact. Missing storage rejects:
    /// this API neither creates an allocation nor synthesizes its unrepresented tail.
    pub fn replace_position_link(
        &mut self,
        owner: SaveActorBinding,
        state: SavePositionLink,
        owners: &SaveActorOwners,
    ) -> Result<()> {
        let mut staged = self.clone();
        staged.replace_position_link_owner(owner, state.owner, owners)?;
        let allocation = staged.opaque_60.as_mut().unwrap();
        for (bytes, value) in allocation[4..40].as_chunks_mut::<4>().0.iter_mut().zip(
            state
                .offset_q8
                .into_iter()
                .chain(state.position_q8)
                .chain(state.previous_position_q8),
        ) {
            bytes.copy_from_slice(&value.to_le_bytes());
        }
        *self = staged;
        Ok(())
    }

    /// Replace complete allocation storage using explicitly supplied current state.
    /// `None` removes storage; it is not UnOffset, which retains the allocation.
    /// Full old framing and receiver/target identities validate before staged mutation.
    /// No allocation tail is inferred, initialized from a different record or reused.
    /// Callers own lifecycle admission; this method only encodes represented state.
    pub fn replace_position_link_allocation(
        &mut self,
        owner: SaveActorBinding,
        state: Option<SavePositionLinkAllocation>,
        owners: &SaveActorOwners,
    ) -> Result<()> {
        self.actor_state()?;
        super::encode_save_objects(std::slice::from_ref(self))?;
        if owner.object_id != self.object_id
            || owner.runtime_identifier != self.runtime_identifier()
        {
            return Err(Error::Parse(format!(
                "save game SMOB actor {}: position-link receiver identity mismatch",
                self.object_id
            )));
        }
        owners.receiver(owner.object_id)?;
        let mut staged = self.clone();
        staged.body[0x21..0x25].copy_from_slice(&u32::from(state.is_some()).to_le_bytes());
        staged.opaque_60 = state.map(|_| {
            self.opaque_60.unwrap_or_else(|| {
                let mut allocation = [0; 60];
                allocation[..4].copy_from_slice(&(-1i32).to_le_bytes());
                allocation
            })
        });
        if let Some(state) = state {
            staged.replace_position_link(owner, state.link, owners)?;
            for (bytes, word) in staged.opaque_60.as_mut().unwrap()[40..]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(
                    state
                        .command
                        .invocation_words
                        .into_iter()
                        .chain(std::iter::once(state.command.point_value)),
                )
            {
                bytes.copy_from_slice(&word.to_le_bytes());
            }
        }
        super::encode_save_objects(std::slice::from_ref(&staged))?;
        *self = staged;
        Ok(())
    }

    /// Decode every field of the optional allocation, without binding actor identities.
    pub fn position_link_allocation(&self) -> Result<Option<SavePositionLinkAllocation>> {
        Ok(self.position_link()?.map(|link| {
            let bytes = self.opaque_60.as_ref().unwrap();
            let word = |offset| u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
            SavePositionLinkAllocation {
                link,
                command: SavePositionLinkCommand {
                    invocation_words: std::array::from_fn(|index| word(40 + index * 4)),
                    point_value: word(56),
                },
            }
        }))
    }

    /// Replace the retained move.vx/vy/vz words without moving the actor.
    /// Saved/runtime identity and full packed framing validate before mutation.
    /// All signed bits, other controller fields, references and tails are retained.
    /// The words are motion-dependent state, not a vector derived from pose.
    /// This does not certify other controller state or a complete save slot.
    pub fn replace_motion(&mut self, owner: SaveActorBinding, words: [i32; 3]) -> Result<()> {
        if owner.object_id != self.object_id
            || owner.runtime_identifier != self.runtime_identifier()
        {
            return Err(Error::Parse(format!(
                "save game SMOB actor {}: motion owner identity mismatch",
                self.object_id
            )));
        }
        super::encode_save_objects(std::slice::from_ref(self))?;
        for (bytes, value) in self.body[0x15c..0x168]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(words)
        {
            bytes.copy_from_slice(&value.to_le_bytes());
        }
        Ok(())
    }

    /// Replace independent retained spatial histories and embedded model bits.
    /// The binding must identify this saved allocation. All other body fields,
    /// conditional tails and redundant trailing vectors remain byte-identical.
    /// This does not validate world population ownership or certify a full slot.
    ///
    /// # Errors
    /// Rejects mismatched identity, malformed conditional link storage,
    /// contradictory stable-position views and nonfinite model components before
    /// changing any byte. Finite model bits, including signed zero, are preserved.
    pub fn replace_spatial_model(
        &mut self,
        owner: SaveActorBinding,
        spatial: SaveActorSpatial,
        model: SaveActorTransform,
    ) -> Result<()> {
        let invalid =
            |field: &str| Error::Parse(format!("save game SMOB actor {}: {field}", self.object_id));
        if owner.object_id != self.object_id
            || owner.runtime_identifier != self.runtime_identifier()
        {
            return Err(invalid("spatial/model owner identity mismatch"));
        }
        self.actor_state()?;
        let stable = (spatial.stable_validity != 0).then_some(spatial.stored_stable_position_q8);
        if spatial.stable_position_q8 != stable {
            return Err(invalid(
                "stable position contradicts validity or stored coordinates",
            ));
        }
        if model
            .translation()
            .into_iter()
            .any(|value| !value.is_finite())
        {
            return Err(invalid("model translation is nonfinite"));
        }
        if model
            .matrix()
            .into_iter()
            .flatten()
            .any(|value| !value.is_finite())
        {
            return Err(invalid("model matrix is nonfinite"));
        }
        let mut body = self.body;
        for (offset, triple) in [
            (0xcb, spatial.position_q8),
            (0xd7, spatial.attached_position_q8),
            (0xe3, spatial.previous_attached_position_q8),
            (0xef, spatial.initial_position_q8),
            (0xfb, spatial.previous_position_q8),
            (0x108, spatial.stored_stable_position_q8),
            (0x114, spatial.water_rollback_position_q8),
            (0x120, spatial.angles),
            (0x12c, spatial.attached_angles),
            (0x138, spatial.previous_attached_angles),
            (0x144, spatial.initial_angles),
            (0x150, spatial.previous_angles),
        ] {
            for (axis, value) in triple.into_iter().enumerate() {
                let start = offset + axis * 4;
                body[start..start + 4].copy_from_slice(&value.to_le_bytes());
            }
        }
        body[0x107] = spatial.stable_validity;
        for (offset, values) in [
            (0x39, model.translation_bits.as_slice()),
            (0x51, model.matrix_bits.as_flattened()),
        ] {
            for (index, value) in values.iter().enumerate() {
                let start = offset + index * 4;
                body[start..start + 4].copy_from_slice(&value.to_le_bytes());
            }
        }
        self.body = body;
        Ok(())
    }

    /// Read the optional position-link allocation without discarding detached caches.
    /// Presence is validated by the actor view; owner identities require population binding.
    pub fn position_link(&self) -> Result<Option<SavePositionLink>> {
        self.actor_state()?;
        Ok(self.opaque_60.as_ref().map(|record| {
            let word = |offset| i32::from_le_bytes(record[offset..offset + 4].try_into().unwrap());
            let triple = |offset| std::array::from_fn(|axis| word(offset + axis * 4));
            let owner = word(0);
            SavePositionLink {
                owner: super::runtime::actor_reference(owner),
                offset_q8: triple(4),
                position_q8: triple(16),
                previous_position_q8: triple(28),
            }
        }))
    }

    /// Decode retained actor state without substituting initialized values.
    /// Missing conditional link storage is rejected before owner binding.
    pub fn actor_state(&self) -> Result<SaveActorState> {
        let word = |offset| u32::from_le_bytes(self.body[offset..offset + 4].try_into().unwrap());
        let short = |offset| i16::from_le_bytes(self.body[offset..offset + 2].try_into().unwrap());
        let triple = |offset| std::array::from_fn(|axis| word(offset + axis * 4) as i32);
        let reference = super::runtime::actor_reference;
        let stable = triple(0x108);
        let link = match (word(0x21), &self.opaque_60) {
            (0, None) => None,
            (1, Some(record)) => reference(i32::from_le_bytes(record[..4].try_into().unwrap())),
            _ => {
                return Err(Error::Parse(format!(
                    "save game SMOB actor {}: position-link presence differs from retained allocation",
                    self.object_id
                )));
            }
        };
        Ok(SaveActorState {
            model_transform: SaveActorTransform {
                translation_bits: std::array::from_fn(|axis| word(0x39 + axis * 4)),
                matrix_bits: std::array::from_fn(|row| {
                    std::array::from_fn(|column| word(0x51 + (row * 3 + column) * 4))
                }),
            },
            spatial: SaveActorSpatial {
                position_q8: triple(0xcb),
                attached_position_q8: triple(0xd7),
                previous_attached_position_q8: triple(0xe3),
                initial_position_q8: triple(0xef),
                previous_position_q8: triple(0xfb),
                water_rollback_position_q8: triple(0x114),
                stable_validity: self.body[0x107],
                stored_stable_position_q8: stable,
                stable_position_q8: (self.body[0x107] != 0).then_some(stable),
                angles: triple(0x120),
                attached_angles: triple(0x12c),
                previous_attached_angles: triple(0x138),
                initial_angles: triple(0x144),
                previous_angles: triple(0x150),
            },
            controller: SaveActorController {
                script_control: self.body[0x1b],
                heading_change: short(0x1a9),
                rope_wait: self.body[0x1b0],
                sliding_state: self.body[0x1b1],
                falling_state: self.body[0x1b2],
                queued_motion: self.body[0x1b3],
                living_state: self.body[0x1b4],
                extra_time: self.body[0x1b5],
                pending_action: word(0x1b6),
                accepted_action: word(0x1ba),
                action_time: self.body[0x1be],
                arms_time: self.body[0x1bf],
                jump_time: self.body[0x1c0],
                jump_height: self.body[0x1c1],
                fall_origin_q8: word(0x1c2) as i32,
                fall_timer: self.body[0x1c6],
                accumulated_displacement_q8: word(0x1c7) as i32,
                last_direction: self.body[0x1cb],
                movement_counter: self.body[0x1cc],
                collision_response: word(0x1cd),
                collision_age: self.body[0x1d1],
                overlap_identifier: short(0x1d2) as u16,
                surface: self.body[0x1dc],
                surface_time: self.body[0x1dd],
                ai_type: self.body[0x1de],
                ai_mode: self.body[0x1df],
                ai_delay: self.body[0x1e0],
                ai_variables: [short(0x1e1), short(0x1e3)],
                ai_length: word(0x1e5) as i32,
                weapon_drawn: self.body[0x1fd],
                torch_timer: self.body[0x1fe],
                extinguished_torch_timer: self.body[0x1ff],
                held_item: self.body[0x200],
                motion_q8: triple(0x15c),
                ledge_position_q8: triple(0x168),
                hand_position_q8: triple(0x201),
                hand_angles: triple(0x20d),
                grip: [short(0x219), short(0x21b)],
                scabbard: [short(0x21d), short(0x21f)],
                active: self.body[0x237],
                hidden: self.body[0x238],
                dead: self.body[0x239],
                invisible: self.body[0x23a],
                message_index: self.body[0x259],
                broadcast_index: self.body[0x25a],
                anchor: self.body[0x25b],
            },
            references: SaveActorReferences {
                parent: reference(word(8) as i32),
                linked: reference(word(12) as i32),
                support: self.support_object_id(),
                position_link_owner: link,
            },
        })
    }
}

/// One independently initialized actor allocation. Special player identities are
/// distinct from ordinary runtime identifiers, including runtime identifier zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaveActorBinding {
    pub object_id: i32,
    pub runtime_identifier: u16,
}

/// Complete saved-to-initialized owner population. Indices are into the supplied
/// initialized bindings; no live state is touched during construction.
#[derive(Debug)]
pub struct SaveActorOwners {
    receivers: BTreeMap<i32, usize>,
    created: Vec<usize>,
    record_receivers: Vec<usize>,
}

impl SaveActorOwners {
    /// Validate the complete census, identity words and every decoded reference.
    /// Nonzero identities bind independently of record order and must be unique.
    /// Identity-zero allocations must occur in SMOB record order among the supplied
    /// initialized bindings: the loader allocates one fresh owner for each such record.
    /// These allocations are selected by [`Self::record_receiver`], not by references.
    pub fn bind(objects: &[SaveObject], initialized: &[SaveActorBinding]) -> Result<Self> {
        let invalid =
            |message: String| Error::Parse(format!("save game SMOB ownership: {message}"));
        if objects.len() != initialized.len() {
            return Err(invalid("initialized actor census differs".into()));
        }
        let mut receivers = BTreeMap::new();
        let mut created = Vec::new();
        for (index, owner) in initialized.iter().enumerate() {
            if owner.object_id == 0 {
                created.push(index);
            } else if owner.object_id == -1 || receivers.insert(owner.object_id, index).is_some() {
                return Err(invalid(format!(
                    "initialized actor identity {} is null or duplicated",
                    owner.object_id
                )));
            }
        }
        let mut result = Self {
            receivers,
            created,
            record_receivers: Vec::with_capacity(objects.len()),
        };
        let mut saved = std::collections::BTreeSet::new();
        let mut next_created = 0;
        for (record, object) in objects.iter().enumerate() {
            let index = if object.object_id == 0 {
                let index = result.created.get(next_created).copied().ok_or_else(|| {
                    invalid(format!("record {record}: created allocation absent"))
                })?;
                next_created += 1;
                index
            } else {
                if !saved.insert(object.object_id) {
                    return Err(invalid(format!(
                        "actor {} saved identity duplicated",
                        object.object_id
                    )));
                }
                result.receiver(object.object_id)?
            };
            if initialized[index].runtime_identifier != object.runtime_identifier() {
                return Err(invalid(format!(
                    "record {record} actor {} runtime binding differs",
                    object.object_id
                )));
            }
            result.record_receivers.push(index);
            let references = object.actor_state()?.references;
            for (field, identity) in [
                ("parent", references.parent),
                ("linked", references.linked),
                ("support", references.support),
                ("position link", references.position_link_owner),
            ] {
                if let Some(identity) = identity {
                    result.receiver(identity).map_err(|_| {
                        invalid(format!(
                            "actor {} {field}: owner {identity} absent",
                            object.object_id
                        ))
                    })?;
                }
            }
        }
        if next_created != result.created.len() {
            return Err(invalid("created allocation census differs".into()));
        }
        Ok(result)
    }

    /// Resolve a saved record ordinal to its initialized allocation, including
    /// distinct identity-zero objects. The ordinal is into the `objects` passed to bind.
    pub fn record_receiver(&self, record: usize) -> Result<usize> {
        self.record_receivers.get(record).copied().ok_or_else(|| {
            Error::Parse(format!(
                "save game SMOB ownership: record {record} is not initialized"
            ))
        })
    }

    /// Resolve a unique saved allocation identity to native allocation order.
    /// A single identity-zero allocation remains available for compatibility;
    /// multiple such allocations require [`Self::record_receiver`]. In decoded
    /// object references, zero and minus one always represent no actor.
    pub fn receiver(&self, object_id: i32) -> Result<usize> {
        if object_id == 0 {
            return match self.created.as_slice() {
                [index] => Ok(*index),
                _ => Err(Error::Parse(
                    "save game SMOB ownership: identity zero requires a unique record allocation"
                        .into(),
                )),
            };
        }
        self.receivers.get(&object_id).copied().ok_or_else(|| {
            Error::Parse(format!(
                "save game SMOB ownership: actor {object_id} is not initialized"
            ))
        })
    }

    fn reference_receiver(&self, identity: i32) -> Result<usize> {
        if super::runtime::actor_reference(identity).is_none() {
            return Err(Error::Parse(format!(
                "save game SMOB ownership: {identity} is a null actor reference"
            )));
        }
        self.receiver(identity)
    }
}
