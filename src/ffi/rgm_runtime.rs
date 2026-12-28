use super::fixed_string;
use super::types::*;
use crate::import::rgm;

fn usize_to_u32(value: usize, name: &str) -> crate::Result<u32> {
    u32::try_from(value)
        .map_err(|_| crate::error::Error::Parse(format!("{name} exceeds u32::MAX: {value}")))
}

fn read_u16_le(data: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        data.get(offset..offset + 2)?.try_into().ok()?,
    ))
}

fn read_i16_le(data: &[u8], offset: usize) -> Option<i16> {
    Some(i16::from_le_bytes(
        data.get(offset..offset + 2)?.try_into().ok()?,
    ))
}

fn read_u32_le(data: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        data.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

fn read_i32_le(data: &[u8], offset: usize) -> Option<i32> {
    Some(i32::from_le_bytes(
        data.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

fn read_i24_le(data: &[u8], offset: usize) -> Option<i32> {
    let bytes = data.get(offset..offset + 3)?;
    let raw = u32::from(bytes[0]) | (u32::from(bytes[1]) << 8) | (u32::from(bytes[2]) << 16);
    Some(if raw & 0x0080_0000 != 0 {
        (raw | 0xFF00_0000) as i32
    } else {
        raw as i32
    })
}

fn read_u24_le(data: &[u8], offset: usize) -> Option<u32> {
    let bytes = data.get(offset..offset + 3)?;
    Some(u32::from(bytes[0]) | (u32::from(bytes[1]) << 8) | (u32::from(bytes[2]) << 16))
}

fn parse_runtime_navigation(data: &[u8]) -> (Vec<RgrmWalkMap>, Vec<RgrmWalkNode>, Vec<RgrmRoute>) {
    let Some(map_count) = read_u32_le(data, 0).and_then(|value| usize::try_from(value).ok()) else {
        return (Vec::new(), Vec::new(), Vec::new());
    };
    let mut maps = Vec::with_capacity(map_count);
    let mut nodes = Vec::new();
    let mut routes = Vec::new();
    let mut cursor = 4usize;

    for map_id in 0..map_count {
        let map_start = cursor;
        let Some(map_length) =
            read_u32_le(data, map_start).and_then(|value| usize::try_from(value).ok())
        else {
            break;
        };
        let Some(node_count) =
            read_u32_le(data, map_start + 4).and_then(|value| usize::try_from(value).ok())
        else {
            break;
        };
        let Some(position) = (|| {
            Some([
                read_i24_le(data, map_start + 0x0C)?,
                read_i24_le(data, map_start + 0x10)?,
                read_i24_le(data, map_start + 0x14)?,
            ])
        })() else {
            break;
        };
        let Some(radius) = read_u32_le(data, map_start + 0x18) else {
            break;
        };
        let node_start = nodes.len();
        cursor = map_start + 0x1C;

        for _ in 0..node_count {
            let record_start = cursor;
            let Some(node_length) =
                read_u32_le(data, record_start).and_then(|value| usize::try_from(value).ok())
            else {
                break;
            };
            let Some(pos_x) = read_u16_le(data, record_start + 4) else {
                break;
            };
            let Some(pos_y) = read_i16_le(data, record_start + 6) else {
                break;
            };
            let Some(pos_z) = read_u16_le(data, record_start + 8) else {
                break;
            };
            let Some(_) = data.get(record_start + 0x0A) else {
                break;
            };
            let Some(&route_count_byte) = data.get(record_start + 0x0B) else {
                break;
            };
            let route_count = usize::from(route_count_byte);
            let route_start = routes.len();
            cursor = record_start + 0x0C;

            for _ in 0..route_count {
                let Some(target_node_id) = read_u16_le(data, cursor) else {
                    break;
                };
                let Some(cost) = read_u16_le(data, cursor + 2) else {
                    break;
                };
                routes.push(RgrmRoute {
                    target_node_id,
                    cost,
                });
                cursor += 4;
            }

            nodes.push(RgrmWalkNode {
                map_index: u32::try_from(map_id).unwrap_or_default(),
                pos_x,
                pos_y,
                pos_z,
                reserved: 0,
                _pad: 0,
                route_start: u32::try_from(route_start).unwrap_or_default(),
                route_count: u32::try_from(routes.len() - route_start).unwrap_or_default(),
            });

            let record_end = record_start.saturating_add(4).saturating_add(node_length);
            if record_end > cursor && record_end <= data.len() {
                cursor = record_end;
            }
        }

        maps.push(RgrmWalkMap {
            map_id: u32::try_from(map_id).unwrap_or_default(),
            position,
            radius,
            node_start: u32::try_from(node_start).unwrap_or_default(),
            node_count: u32::try_from(nodes.len() - node_start).unwrap_or_default(),
        });

        let map_end = map_start.saturating_add(4).saturating_add(map_length);
        if map_end > cursor && map_end <= data.len() {
            cursor = map_end;
        }
    }

    (maps, nodes, routes)
}

fn parse_runtime_mpsz(data: &[u8]) -> Vec<RgrmMpsz> {
    data.as_chunks::<49>()
        .0
        .iter()
        .map(|record| RgrmMpsz {
            flags: record[0],
            _pad: [0; 3],
            total_extent: [
                read_i32_le(record, 0x01).unwrap_or_default(),
                read_i32_le(record, 0x05).unwrap_or_default(),
                read_i32_le(record, 0x09).unwrap_or_default(),
            ],
            center_offset: [
                read_i32_le(record, 0x0D).unwrap_or_default(),
                read_i32_le(record, 0x11).unwrap_or_default(),
                read_i32_le(record, 0x15).unwrap_or_default(),
            ],
            pos_extent: [
                read_i32_le(record, 0x19).unwrap_or_default(),
                read_i32_le(record, 0x1D).unwrap_or_default(),
                read_i32_le(record, 0x21).unwrap_or_default(),
            ],
            neg_extent: [
                read_i32_le(record, 0x25).unwrap_or_default(),
                read_i32_le(record, 0x29).unwrap_or_default(),
                read_i32_le(record, 0x2D).unwrap_or_default(),
            ],
        })
        .collect()
}

fn parse_runtime_flats(data: &[u8]) -> Vec<RgrmFlat> {
    let Some(count) = read_u32_le(data, 0).and_then(|value| usize::try_from(value).ok()) else {
        return Vec::new();
    };
    (0..count)
        .filter_map(|index| {
            let offset = 4 + index * 24;
            let texture = read_u16_le(data, offset + 0x14)?;
            Some(RgrmFlat {
                id: read_u32_le(data, offset)?,
                position: [
                    read_i24_le(data, offset + 0x08)?,
                    read_i24_le(data, offset + 0x0C)?,
                    i32::try_from(read_u24_le(data, offset + 0x10)?).ok()?,
                ],
                texture_id: texture >> 7,
                image_id: u8::try_from(texture & 0x7F).ok()?,
                _pad: 0,
            })
        })
        .collect()
}

fn parse_runtime_rafs(data: &[u8]) -> Vec<RgrmRafs> {
    if data.len() <= 10 {
        return Vec::new();
    }
    data.as_chunks::<11>()
        .0
        .iter()
        .filter_map(|record| {
            Some(RgrmRafs {
                flags: record[0],
                _pad: 0,
                animation_group: read_u16_le(record, 1)?,
                center: [
                    read_i16_le(record, 3)?,
                    read_i16_le(record, 5)?,
                    read_i16_le(record, 7)?,
                ],
                radius: read_i16_le(record, 9)?,
            })
        })
        .collect()
}

pub(crate) fn serialize_rgm_runtime(data: &[u8]) -> crate::Result<Vec<u8>> {
    let rgm = rgm::parse_rgm_file(data)?;
    let mut walk_maps = Vec::new();
    let mut walk_nodes = Vec::new();
    let mut routes = Vec::new();
    let mut ravc = Vec::new();
    let mut mpsz = Vec::new();
    let mut raex = Vec::new();
    let mut local_lights = Vec::new();
    let mut ropes = Vec::new();
    let mut flats = Vec::new();
    let mut rafs = Vec::new();

    for section in &rgm.sections {
        match section {
            rgm::RgmSection::Wdnm(_, bytes) => {
                let (section_maps, section_nodes, section_routes) = parse_runtime_navigation(bytes);
                let map_base = u32::try_from(walk_maps.len()).unwrap_or_default();
                let node_base = u32::try_from(walk_nodes.len()).unwrap_or_default();
                let route_base = u32::try_from(routes.len()).unwrap_or_default();
                walk_maps.extend(section_maps.into_iter().map(|mut map| {
                    map.map_id += map_base;
                    map.node_start += node_base;
                    map
                }));
                walk_nodes.extend(section_nodes.into_iter().map(|mut node| {
                    node.map_index += map_base;
                    node.route_start += route_base;
                    node
                }));
                routes.extend(section_routes);
            }
            rgm::RgmSection::RavcParsed(_, records) => {
                ravc.extend(records.iter().map(|record| RgrmRavc {
                    offset_x: record.offset_x,
                    offset_y: record.offset_y,
                    offset_z: record.offset_z,
                    _pad0: 0,
                    vertex: record.vertex,
                    _pad1: [0; 2],
                    radius: record.radius,
                }));
            }
            rgm::RgmSection::Mpsz(_, bytes) => mpsz.extend(parse_runtime_mpsz(bytes)),
            rgm::RgmSection::RaexParsed(_, records) => {
                raex.extend(records.iter().map(|record| RgrmRaex {
                    values: [
                        record.grip0,
                        record.grip1,
                        record.scabbard0,
                        record.scabbard1,
                        record.unknown_08,
                        record.texture_id,
                        record.v_vertex,
                        record.v_size,
                        record.taunt_id,
                        record.unknown_12,
                        record.unknown_14,
                        record.unknown_16,
                        record.range_min,
                        record.range_ideal,
                        record.range_max,
                    ],
                }));
            }
            rgm::RgmSection::MplParsed(_, records) => {
                local_lights.extend(records.iter().map(|record| RgrmLocalLight {
                    link: record.link,
                    world_id: record.world_id,
                    position: record.position,
                    radius: record.radius,
                    field_16: record.field_16,
                    rgb: record.rgb,
                    field_1e: record.field_1e,
                    active: record.active,
                    field_20: record.field_20,
                    field_26: record.field_26,
                    _pad: [0; 2],
                }));
            }
            rgm::RgmSection::MprpParsed(_, records) => {
                ropes.extend(records.iter().map(|record| RgrmRope {
                    id: record.id,
                    position: [
                        record.pos_x,
                        record.pos_y,
                        i32::try_from(record.pos_z).unwrap_or_default(),
                    ],
                    angle_y: record.angle_y,
                    rope_type: record.rope_type,
                    swing: record.swing,
                    speed: record.speed,
                    length: record.length,
                    unknown0: record.unknown0,
                    _pad: 0,
                    static_model: fixed_string::<16>(&record.static_model),
                    rope_model: fixed_string::<16>(&record.rope_model),
                    unknown1: record.unknown1,
                }));
            }
            rgm::RgmSection::Mpf(_, bytes) => flats.extend(parse_runtime_flats(bytes)),
            rgm::RgmSection::Rafs(_, bytes) => rafs.extend(parse_runtime_rafs(bytes)),
            _ => {}
        }
    }

    let header = RgrmHeader {
        magic: *b"RGRM",
        version: 1,
        walk_map_count: usize_to_u32(walk_maps.len(), "walk_map_count")?,
        walk_node_count: usize_to_u32(walk_nodes.len(), "walk_node_count")?,
        route_count: usize_to_u32(routes.len(), "route_count")?,
        ravc_count: usize_to_u32(ravc.len(), "ravc_count")?,
        mpsz_count: usize_to_u32(mpsz.len(), "mpsz_count")?,
        raex_count: usize_to_u32(raex.len(), "raex_count")?,
        local_light_count: usize_to_u32(local_lights.len(), "local_light_count")?,
        rope_count: usize_to_u32(ropes.len(), "rope_count")?,
        flat_count: usize_to_u32(flats.len(), "flat_count")?,
        rafs_count: usize_to_u32(rafs.len(), "rafs_count")?,
    };
    let mut out = Vec::new();
    out.extend_from_slice(bytemuck::bytes_of(&header));
    out.extend_from_slice(bytemuck::cast_slice(&walk_maps));
    out.extend_from_slice(bytemuck::cast_slice(&walk_nodes));
    out.extend_from_slice(bytemuck::cast_slice(&routes));
    out.extend_from_slice(bytemuck::cast_slice(&ravc));
    out.extend_from_slice(bytemuck::cast_slice(&mpsz));
    out.extend_from_slice(bytemuck::cast_slice(&raex));
    out.extend_from_slice(bytemuck::cast_slice(&local_lights));
    out.extend_from_slice(bytemuck::cast_slice(&ropes));
    out.extend_from_slice(bytemuck::cast_slice(&flats));
    out.extend_from_slice(bytemuck::cast_slice(&rafs));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{parse_runtime_navigation, serialize_rgm_runtime};
    use crate::ffi::types::*;

    fn append_section(file: &mut Vec<u8>, name: &[u8; 4], payload: &[u8]) {
        file.extend_from_slice(name);
        file.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        file.extend_from_slice(payload);
    }

    fn navigation_payload() -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.extend_from_slice(&40u32.to_le_bytes());
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.extend_from_slice(&[0xFE, 0xFF, 0xFF, 0]);
        bytes.extend_from_slice(&[2, 0, 0, 0]);
        bytes.extend_from_slice(&[3, 0, 0, 0]);
        bytes.extend_from_slice(&99u32.to_le_bytes());
        bytes.extend_from_slice(&12u32.to_le_bytes());
        bytes.extend_from_slice(&10u16.to_le_bytes());
        bytes.extend_from_slice(&(-20i16).to_le_bytes());
        bytes.extend_from_slice(&30u16.to_le_bytes());
        bytes.push(7);
        bytes.push(1);
        bytes.extend_from_slice(&4u16.to_le_bytes());
        bytes.extend_from_slice(&5u16.to_le_bytes());
        bytes
    }

    #[test]
    fn rgrm_layout_sizes_are_stable() {
        assert_eq!(std::mem::size_of::<RgrmHeader>(), 48);
        assert_eq!(std::mem::size_of::<RgrmWalkMap>(), 28);
        assert_eq!(std::mem::size_of::<RgrmWalkNode>(), 20);
        assert_eq!(std::mem::size_of::<RgrmRoute>(), 4);
        assert_eq!(std::mem::size_of::<RgrmRavc>(), 12);
        assert_eq!(std::mem::size_of::<RgrmMpsz>(), 52);
        assert_eq!(std::mem::size_of::<RgrmRaex>(), 30);
        assert_eq!(std::mem::size_of::<RgrmLocalLight>(), 44);
        assert_eq!(std::mem::size_of::<RgrmRope>(), 96);
        assert_eq!(std::mem::size_of::<RgrmFlat>(), 20);
        assert_eq!(std::mem::size_of::<RgrmRafs>(), 12);
    }

    #[test]
    fn runtime_navigation_preserves_engine_coordinates_and_routes() {
        let (maps, nodes, routes) = parse_runtime_navigation(&navigation_payload());
        assert_eq!(maps.len(), 1);
        assert_eq!(maps[0].position, [-2, 2, 3]);
        assert_eq!(maps[0].radius, 99);
        assert_eq!(maps[0].node_count, 1);
        assert_eq!(nodes.len(), 1);
        assert_eq!(
            (nodes[0].pos_x, nodes[0].pos_y, nodes[0].pos_z),
            (10, -20, 30)
        );
        assert_eq!(nodes[0].reserved, 0);
        assert_eq!(nodes[0].route_count, 1);
        assert_eq!(routes.len(), 1);
        assert_eq!((routes[0].target_node_id, routes[0].cost), (4, 5));
    }

    #[test]
    fn runtime_serializer_emits_versioned_navigation_buffer() {
        let payload = navigation_payload();
        let mut rgm = Vec::new();
        append_section(&mut rgm, b"WDNM", &payload);
        append_section(&mut rgm, b"END ", &[]);

        let bytes = serialize_rgm_runtime(&rgm).expect("runtime data should serialize");
        let header =
            bytemuck::pod_read_unaligned::<RgrmHeader>(&bytes[..std::mem::size_of::<RgrmHeader>()]);
        assert_eq!(&header.magic, b"RGRM");
        assert_eq!(header.version, 1);
        assert_eq!(header.walk_map_count, 1);
        assert_eq!(header.walk_node_count, 1);
        assert_eq!(header.route_count, 1);
    }

    #[test]
    fn runtime_serializer_covers_each_runtime_section() {
        let mut rgm = Vec::new();
        append_section(&mut rgm, b"RAVC", &[1, 2, 3, 4, 0, 5, 0, 0, 0]);
        append_section(&mut rgm, b"MPSZ", &[0; 49]);
        append_section(&mut rgm, b"RAEX", &[0; 30]);

        let mut light = vec![0; 4 + 42];
        light[..4].copy_from_slice(&1u32.to_le_bytes());
        append_section(&mut rgm, b"MPSL", &light);

        let mut rope = vec![0; 4 + 80];
        rope[..4].copy_from_slice(&1u32.to_le_bytes());
        append_section(&mut rgm, b"MPRP", &rope);

        let mut flat = vec![0; 4 + 24];
        flat[..4].copy_from_slice(&1u32.to_le_bytes());
        append_section(&mut rgm, b"MPSF", &flat);
        append_section(&mut rgm, b"RAFS", &[0; 11]);
        append_section(&mut rgm, b"END ", &[]);

        let bytes = serialize_rgm_runtime(&rgm).expect("runtime data should serialize");
        let header =
            bytemuck::pod_read_unaligned::<RgrmHeader>(&bytes[..std::mem::size_of::<RgrmHeader>()]);
        assert_eq!(header.ravc_count, 1);
        assert_eq!(header.mpsz_count, 1);
        assert_eq!(header.raex_count, 1);
        assert_eq!(header.local_light_count, 1);
        assert_eq!(header.rope_count, 1);
        assert_eq!(header.flat_count, 1);
        assert_eq!(header.rafs_count, 1);
        assert_eq!(
            bytes.len(),
            std::mem::size_of::<RgrmHeader>()
                + std::mem::size_of::<RgrmRavc>()
                + std::mem::size_of::<RgrmMpsz>()
                + std::mem::size_of::<RgrmRaex>()
                + std::mem::size_of::<RgrmLocalLight>()
                + std::mem::size_of::<RgrmRope>()
                + std::mem::size_of::<RgrmFlat>()
                + std::mem::size_of::<RgrmRafs>()
        );
    }
}
