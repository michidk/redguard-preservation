use bytemuck::{Pod, Zeroable};

// --- Texture decode output ---

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct TextureHeader {
    pub width: i32,
    pub height: i32,
    pub frame_count: i32,
    pub rgba_size: i32,
}
// 16 bytes, align 4. Followed by `rgba_size` bytes of RGBA pixel data.

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct AllFramesHeader {
    pub width: i32,
    pub height: i32,
    pub frame_count: i32,
}
// 12 bytes, align 4. Followed by `frame_count` frames, each prefixed by an i32 size.

// --- RGMD (model/terrain mesh data) ---

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct RgmdHeader {
    pub magic: [u8; 4],
    pub version: [u8; 4],
    pub submesh_count: i32,
    pub frame_count: i32,
    pub total_vertex_count: i32,
    pub total_index_count: i32,
    pub radius: f32,
}
// 28 bytes, align 4.

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct RgmdSubmeshHeader {
    pub textured: u8,
    pub color_r: u8,
    pub color_g: u8,
    pub color_b: u8,
    pub texture_id: u16,
    pub image_id: u8,
    pub _pad: u8,
    pub vertex_count: i32,
    pub index_count: i32,
}
// 16 bytes, align 4. textured: 0 = solid color (color_r/g/b hold resolved RGB),
// 1 = textured (texture_id + image_id identify the TEXBSI image).

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct RgmdVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
}
// 32 bytes, align 4. Followed by index_count × u32 indices.

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct RgmdDeltaVertex {
    pub dx: f32,
    pub dy: f32,
    pub dz: f32,
    pub dnx: f32,
    pub dny: f32,
    pub dnz: f32,
}
// 24 bytes, align 4.
// After all base submesh data, frame delta blocks follow:
// For each animation frame: i32 total_delta_count, then per-submesh: i32 delta_count, then delta_count × RgmdDeltaVertex

// --- RGPL (placements + lights) ---

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct RgplHeader {
    pub magic: [u8; 4],
    pub placement_count: i32,
    pub light_count: i32,
}
// 12 bytes, align 4.

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct RgplPlacement {
    pub model_name: [u8; 32],
    pub source_id: [u8; 32],
    pub transform: [f32; 16],
    pub texture_id: u16,
    pub image_id: u8,
    pub object_type: u8,
}
// 132 bytes, align 4. object_type: 0 = mesh, 1 = flat sprite, 2 = rope link.
// texture_id/image_id: TEXBSI texture for flat sprites; 0 for mesh/rope placements.

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct RgplLight {
    pub name: [u8; 32],
    pub color: [f32; 3],
    pub position: [f32; 3],
    pub range: f32,
    pub light_type: u8,
    pub _pad: [u8; 3],
}
// 64 bytes, align 4. light_type: 0 = point. color is linear RGB 0.0–1.0.

// --- RGRM (typed RGM runtime data) ---

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct RgrmHeader {
    pub magic: [u8; 4],
    pub version: u32,
    pub walk_map_count: u32,
    pub walk_node_count: u32,
    pub route_count: u32,
    pub ravc_count: u32,
    pub mpsz_count: u32,
    pub raex_count: u32,
    pub local_light_count: u32,
    pub rope_count: u32,
    pub flat_count: u32,
    pub rafs_count: u32,
}
// 48 bytes, align 4. Arrays follow in field order.

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct RgrmWalkMap {
    pub map_id: u32,
    pub position: [i32; 3],
    pub radius: u32,
    pub node_start: u32,
    pub node_count: u32,
}
// 28 bytes, align 4. position remains in original engine map units.

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct RgrmWalkNode {
    pub map_index: u32,
    pub pos_x: u16,
    pub pos_y: i16,
    pub pos_z: u16,
    pub reserved: u8,
    pub _pad: u8,
    pub route_start: u32,
    pub route_count: u32,
}
// 20 bytes, align 4.

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct RgrmRoute {
    pub target_node_id: u16,
    pub cost: u16,
}
// 4 bytes, align 2.

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct RgrmRavc {
    pub offset_x: i8,
    pub offset_y: i8,
    pub offset_z: i8,
    pub _pad0: u8,
    pub vertex: u16,
    pub _pad1: [u8; 2],
    pub radius: u32,
}
// 12 bytes, align 4.

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct RgrmMpsz {
    pub flags: u8,
    pub _pad: [u8; 3],
    pub total_extent: [i32; 3],
    pub center_offset: [i32; 3],
    pub pos_extent: [i32; 3],
    pub neg_extent: [i32; 3],
}
// 52 bytes, align 4.

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct RgrmRaex {
    pub values: [i16; 15],
}
// 30 bytes, align 2. Field order matches the RAEX record.

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct RgrmLocalLight {
    pub link: u32,
    pub world_id: u32,
    pub position: [i32; 3],
    pub radius: i16,
    pub field_16: i16,
    pub rgb: [i16; 3],
    pub field_1e: u8,
    pub active: u8,
    pub field_20: [u8; 6],
    pub field_26: [u8; 4],
    pub _pad: [u8; 2],
}
// 44 bytes, align 4. RGB remains signed engine strength, not normalized color.

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct RgrmRope {
    pub id: u32,
    pub position: [i32; 3],
    pub angle_y: i32,
    pub rope_type: i32,
    pub swing: i32,
    pub speed: i32,
    pub length: i16,
    pub unknown0: u8,
    pub _pad: u8,
    pub static_model: [u8; 16],
    pub rope_model: [u8; 16],
    pub unknown1: [i32; 7],
}
// 96 bytes, align 4.

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct RgrmFlat {
    pub id: u32,
    pub position: [i32; 3],
    pub texture_id: u16,
    pub image_id: u8,
    pub _pad: u8,
}
// 20 bytes, align 4.

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct RgrmRafs {
    pub flags: u8,
    pub _pad: u8,
    pub animation_group: u16,
    pub center: [i16; 3],
    pub radius: i16,
}
// 12 bytes, align 2. Shipped maps contain no records.

// --- ROB (segment archive) ---

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct RobHeader {
    pub segment_count: i32,
}
// 4 bytes, align 4.

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct RobSegmentHeader {
    pub segment_name: [u8; 8],
    pub has_model: u8,
    pub _pad: [u8; 3],
    pub model_data_size: i32,
}
// 16 bytes, align 4. If has_model == 1, followed by model_data_size bytes of RGMD data.

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct RgWorldDescriptor {
    pub world_id: i32,
    pub has_wld: u8,
    pub _pad: [u8; 3],
    pub texbsi_id: u16,
    pub _pad2: [u8; 2],
    pub rgm_path: [u8; 64],
    pub wld_path: [u8; 64],
    pub palette_path: [u8; 64],
}
// 204 bytes, align 4. Paths are null-terminated ASCII, zero-padded.
