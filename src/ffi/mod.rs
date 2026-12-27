//! C-compatible FFI layer for native plugin use (Unity, etc.).
//!
//! See [`README.md`](README.md) for the full API reference — architecture,
//! C struct definitions, function signatures, memory management, and error
//! handling.

mod buffer;
mod rgm_runtime;
pub mod scene;
pub mod types;
pub mod world;

use self::buffer::{
    into_ffi_i32_result, into_ffi_ptr_result, into_ffi_result, last_error_message,
    run_on_large_stack,
};
use crate::gltf::{
    TextureCache, convert_models_to_gltf, convert_positioned_models_to_gltf,
    convert_wld_scene_to_gltf, to_glb,
};
use crate::import::{
    FileType,
    palette::Palette,
    registry, rgm, rob, wld,
    world_ini::{self, WorldIni},
};
use crate::model3d;
use std::ffi::CStr;
use std::os::raw::c_char;
use std::path::{Path, PathBuf};
use std::ptr;

pub use self::buffer::ByteBuffer;

pub(crate) fn i32_to_usize(value: i32, name: &str) -> crate::Result<usize> {
    usize::try_from(value)
        .map_err(|_| crate::error::Error::Parse(format!("{name} must be >= 0, got {value}")))
}

pub(crate) fn fixed_string<const N: usize>(value: &str) -> [u8; N] {
    let mut buffer = [0; N];
    let length = value.len().min(N.saturating_sub(1));
    buffer[..length].copy_from_slice(&value.as_bytes()[..length]);
    buffer
}

pub(crate) unsafe fn with_world<T>(
    world: *mut WorldHandle,
    f: impl FnOnce(&mut WorldHandle) -> crate::Result<T>,
) -> crate::Result<T> {
    if world.is_null() {
        return Err(crate::error::Error::Parse("world handle is null".into()));
    }
    f(unsafe { &mut *world })
}

pub(crate) unsafe fn read_c_str(ptr: *const c_char, name: &str) -> crate::Result<String> {
    if ptr.is_null() {
        return Err(crate::error::Error::Parse(format!("{name} is null")));
    }
    let cstr = unsafe { CStr::from_ptr(ptr) };
    cstr.to_str()
        .map(|s| s.to_owned())
        .map_err(|e| crate::error::Error::Parse(format!("{name} is not valid UTF-8: {e}")))
}

/// Reads an optional C string argument. Treats null pointers and
/// whitespace-only strings as `None` so FFI callers can pass either an
/// honest null or the empty string they get from default-marshalled C# /
/// .NET interop.
pub(crate) unsafe fn read_optional_c_str(
    ptr: *const c_char,
    name: &str,
) -> crate::Result<Option<String>> {
    if ptr.is_null() {
        return Ok(None);
    }
    let value = unsafe { read_c_str(ptr, name) }?;
    if value.trim().is_empty() {
        Ok(None)
    } else {
        Ok(Some(value))
    }
}

pub(crate) fn auto_resolve_palette(
    asset_root: &Path,
    input_file: &Path,
    file_type: FileType,
) -> Option<Palette> {
    let ini_path = world_ini::find_world_ini(asset_root)?;
    let content = std::fs::read_to_string(ini_path).ok()?;
    let parsed_ini = WorldIni::parse(&content);

    let file_stem = input_file.file_stem()?.to_str().unwrap_or("");
    let matches = match file_type {
        FileType::Rgm => parsed_ini.find_by_map_stem(file_stem),
        FileType::Wld => parsed_ini.find_by_world_stem(file_stem),
        _ => Vec::new(),
    };
    let entry = matches.first().copied()?;
    let palette_path = world_ini::find_palette_on_disk(asset_root, &entry.palette)?;
    let bytes = std::fs::read(palette_path).ok()?;
    Palette::parse(&bytes).ok()
}

pub(crate) fn build_path_texture_cache(
    asset_root: &Path,
    file_path: &Path,
    file_type: FileType,
) -> (Option<Palette>, TextureCache) {
    let palette = auto_resolve_palette(asset_root, file_path, file_type);
    let cache = TextureCache::new(
        asset_root.to_path_buf(),
        palette.as_ref().map(|pal| Palette { colors: pal.colors }),
    );
    (palette, cache)
}

fn wld_texbsi_id(wld_file: &wld::WldFile) -> u16 {
    u16::from_le_bytes([
        wld_file.sections[0].header[6],
        wld_file.sections[0].header[7],
    ])
}

/// # Safety
///
/// `buffer` must be either null or a pointer previously returned by this FFI module.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rg_free_buffer(buffer: *mut ByteBuffer) {
    if buffer.is_null() {
        return;
    }
    let owned = unsafe { Box::from_raw(buffer) };
    owned.destroy();
}

/// # Safety
///
/// The returned pointer must be released by calling `rg_free_buffer`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rg_last_error() -> *mut ByteBuffer {
    match last_error_message() {
        Some(err) => Box::into_raw(Box::new(ByteBuffer::from_vec(err.into_bytes()))),
        None => ptr::null_mut(),
    }
}

/// # Safety
///
/// `file_path` and `assets_dir` must be valid null-terminated UTF-8 strings.
/// The returned buffer must be freed with `rg_free_buffer`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rg_convert_model_from_path(
    file_path: *const c_char,
    assets_dir: *const c_char,
) -> *mut ByteBuffer {
    unsafe { convert_model_from_path(file_path, assets_dir, ptr::null()) }
}

/// Exports a model using the caller's selected palette rather than world inference.
///
/// # Safety
/// All arguments must be valid null-terminated UTF-8 strings. Free the result
/// with `rg_free_buffer`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rg_convert_model_from_path_with_palette(
    file_path: *const c_char,
    assets_dir: *const c_char,
    palette_path: *const c_char,
) -> *mut ByteBuffer {
    if palette_path.is_null() {
        return into_ffi_result(Err(crate::error::Error::Parse(
            "palette_path must not be null".into(),
        )));
    }
    unsafe { convert_model_from_path(file_path, assets_dir, palette_path) }
}

unsafe fn convert_model_from_path(
    file_path: *const c_char,
    assets_dir: *const c_char,
    palette_path: *const c_char,
) -> *mut ByteBuffer {
    let result = (|| -> crate::Result<Vec<u8>> {
        let file_path = unsafe { read_c_str(file_path, "file_path") }?;
        let assets_dir = unsafe { read_c_str(assets_dir, "assets_dir") }?;
        let file_path = PathBuf::from(file_path);
        let assets_dir = PathBuf::from(assets_dir);

        let file_type = FileType::from_path(&file_path).ok_or_else(|| {
            crate::error::Error::Parse(format!(
                "unsupported model path extension: {}",
                file_path.display()
            ))
        })?;

        let model_bytes = std::fs::read(&file_path)?;
        let palette = if palette_path.is_null() {
            auto_resolve_palette(&assets_dir, &file_path, file_type)
        } else {
            let path = unsafe { read_c_str(palette_path, "palette_path") }?;
            Some(Palette::parse(&std::fs::read(path)?)?)
        };

        run_on_large_stack(move || {
            let models = match file_type {
                FileType::Model3d | FileType::Model3dc => {
                    vec![model3d::parse_3d_file(&model_bytes)?]
                }
                FileType::Rob => {
                    let (_, models) = rob::parse_rob_with_models(&model_bytes)?;
                    models
                }
                _ => {
                    return Err(crate::error::Error::Parse(format!(
                        "rg_convert_model_from_path supports .3d/.3dc/.rob, got: {}",
                        file_path.display()
                    )));
                }
            };

            let software = models
                .first()
                .is_some_and(|model| model.header.is_v27_or_earlier());
            let mut texture_cache = TextureCache::new_for_edition(
                assets_dir,
                palette.as_ref().map(|p| Palette { colors: p.colors }),
                software,
            );
            let (root, buffer) =
                convert_models_to_gltf(&models, palette.as_ref(), Some(&mut texture_cache), false)?;
            to_glb(&root, &buffer)
        })
    })();

    into_ffi_result(result)
}

/// # Safety
///
/// `file_path` and `assets_dir` must be valid null-terminated UTF-8 strings.
/// The returned buffer must be freed with `rg_free_buffer`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rg_convert_rgm_from_path(
    file_path: *const c_char,
    assets_dir: *const c_char,
) -> *mut ByteBuffer {
    let result = (|| -> crate::Result<Vec<u8>> {
        let file_path = unsafe { read_c_str(file_path, "file_path") }?;
        let assets_dir = unsafe { read_c_str(assets_dir, "assets_dir") }?;
        let file_path = PathBuf::from(file_path);
        let assets_dir = PathBuf::from(assets_dir);

        let rgm_bytes = std::fs::read(&file_path)?;
        let registry = registry::scan_dir(&assets_dir)?;
        let (palette, mut texture_cache) =
            build_path_texture_cache(&assets_dir, &file_path, FileType::Rgm);

        run_on_large_stack(move || {
            let (rgm_file, positioned_models, lights) =
                rgm::parse_rgm_with_models(&rgm_bytes, &registry)?;
            texture_cache.apply_flat_chroma_keys(rgm_file.flat_records());
            let (root, buffer) = convert_positioned_models_to_gltf(
                &positioned_models,
                &lights,
                palette.as_ref(),
                Some(&mut texture_cache),
                false,
            )?;
            to_glb(&root, &buffer)
        })
    })();

    into_ffi_result(result)
}

/// # Safety
///
/// `file_path` and `assets_dir` must be valid null-terminated UTF-8 strings.
/// The returned buffer must be freed with `rg_free_buffer`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rg_convert_wld_from_path(
    file_path: *const c_char,
    assets_dir: *const c_char,
) -> *mut ByteBuffer {
    let result = (|| -> crate::Result<Vec<u8>> {
        let file_path = unsafe { read_c_str(file_path, "file_path") }?;
        let assets_dir = unsafe { read_c_str(assets_dir, "assets_dir") }?;
        let file_path = PathBuf::from(file_path);
        let assets_dir = PathBuf::from(assets_dir);

        let wld_bytes = std::fs::read(&file_path)?;
        let wld_file = wld::parse_wld_file(&wld_bytes)?;
        let texbsi_id = wld_texbsi_id(&wld_file);

        let rgm_upper = file_path.with_extension("RGM");
        let rgm_lower = file_path.with_extension("rgm");
        let companion_rgm = if rgm_upper.is_file() {
            Some(rgm_upper)
        } else if rgm_lower.is_file() {
            Some(rgm_lower)
        } else {
            None
        };

        let (flat_records, positioned_models) = if let Some(rgm_path) = companion_rgm {
            let registry = registry::scan_dir(&assets_dir)?;
            let rgm_bytes = std::fs::read(rgm_path)?;
            let (rgm_file, models, _) = rgm::parse_rgm_with_models(&rgm_bytes, &registry)?;
            (rgm_file.flat_records().copied().collect(), models)
        } else {
            (Vec::new(), Vec::new())
        };

        let (palette, mut texture_cache) =
            build_path_texture_cache(&assets_dir, &file_path, FileType::Wld);
        texture_cache.apply_flat_chroma_keys(&flat_records);

        run_on_large_stack(move || {
            let (root, buffer) = convert_wld_scene_to_gltf(
                &wld_file,
                texbsi_id,
                &positioned_models,
                palette.as_ref(),
                Some(&mut texture_cache),
                false,
            )?;
            to_glb(&root, &buffer)
        })
    })();

    into_ffi_result(result)
}

use self::rgm_runtime::serialize_rgm_runtime;
use self::scene::{scan_rgm_sections, serialize_rgm_placements, serialize_terrain_primitives};
use self::types::RgWorldDescriptor;
use self::world::WorldHandle;
use crate::gltf::build_wld_unrolled_primitives;

/// # Safety
///
/// `assets_dir` must be a valid null-terminated UTF-8 string.
/// The returned handle must be freed with `rg_close_world`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rg_open_world(
    assets_dir: *const c_char,
    world_id: i32,
) -> *mut WorldHandle {
    let result = (|| -> crate::Result<WorldHandle> {
        let assets_dir = unsafe { read_c_str(assets_dir, "assets_dir") }?;
        let world_id = u32::try_from(world_id).map_err(|_| {
            crate::error::Error::Parse(format!("world_id must be >= 0, got {world_id}"))
        })?;
        WorldHandle::open(PathBuf::from(assets_dir), world_id)
    })();

    into_ffi_ptr_result(result)
}

/// Opens the selected renderer edition in an install containing both art trees.
///
/// # Safety
/// `assets_dir` must be a valid null-terminated UTF-8 string.
/// Release the returned handle with `rg_close_world`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rg_open_world_for_edition(
    assets_dir: *const c_char,
    world_id: i32,
    software: bool,
) -> *mut WorldHandle {
    let result = (|| -> crate::Result<WorldHandle> {
        let assets_dir = unsafe { read_c_str(assets_dir, "assets_dir") }?;
        let world_id = u32::try_from(world_id)
            .map_err(|_| crate::error::Error::Parse("world_id must be >= 0".into()))?;
        WorldHandle::open_for_edition(PathBuf::from(assets_dir), world_id, software)
    })();
    into_ffi_ptr_result(result)
}

/// Opens a world from caller-supplied asset paths.
///
/// `palette_path` must be an absolute path to an existing file. `rgm_path`
/// and `wld_path` may each be null or an empty string — pass null/empty for
/// palette-only contexts (e.g. the ModelViewer needs a palette to decode 3D
/// model textures but has no scene) or for worlds without a terrain layer.
/// When supplied, all paths must refer to existing files. The function does
/// not perform lookup heuristics, extension fallback, or case-insensitive
/// directory walks — it loads exactly what the caller names. For WORLD.INI-
/// relative lookup, use [`rg_open_world`] with the world id instead.
///
/// On invalid input (missing file, parse failure, ...) returns `NULL` and the
/// error is available via [`rg_last_error`].
///
/// # Safety
///
/// `assets_dir` and `palette_path` must be valid null-terminated UTF-8
/// strings. `rgm_path` and `wld_path` may each be null or point to a
/// null-terminated UTF-8 string. The returned handle must be freed with
/// `rg_close_world`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rg_open_world_explicit(
    assets_dir: *const c_char,
    rgm_path: *const c_char,
    wld_path: *const c_char,
    palette_path: *const c_char,
) -> *mut WorldHandle {
    let result = (|| -> crate::Result<WorldHandle> {
        let assets_dir = unsafe { read_c_str(assets_dir, "assets_dir") }?;
        let rgm_path = unsafe { read_optional_c_str(rgm_path, "rgm_path") }?;
        let wld_path = unsafe { read_optional_c_str(wld_path, "wld_path") }?;
        let palette_path = unsafe { read_c_str(palette_path, "palette_path") }?;

        WorldHandle::open_explicit(PathBuf::from(assets_dir), rgm_path, wld_path, palette_path)
    })();

    into_ffi_ptr_result(result)
}

/// # Safety
///
/// `world` must be either null or a pointer previously returned by `rg_open_world`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rg_close_world(world: *mut WorldHandle) {
    if world.is_null() {
        return;
    }
    let _ = unsafe { Box::from_raw(world) };
}

/// Returns the number of worlds defined in WORLD.INI.
///
/// # Safety
///
/// `assets_dir` must be a valid null-terminated UTF-8 string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rg_world_count(assets_dir: *const c_char) -> i32 {
    let result = (|| -> crate::Result<i32> {
        let assets_dir = unsafe { read_c_str(assets_dir, "assets_dir") }?;
        let assets_dir = PathBuf::from(assets_dir);
        let ini_path = world_ini::find_world_ini(&assets_dir).ok_or_else(|| {
            crate::error::Error::Parse(format!("WORLD.INI not found in: {}", assets_dir.display()))
        })?;
        let content = std::fs::read_to_string(ini_path)?;
        let world_ini = WorldIni::parse(&content);
        i32::try_from(world_ini.entries.len()).map_err(|_| {
            crate::error::Error::Parse(format!(
                "world count exceeds i32::MAX: {}",
                world_ini.entries.len()
            ))
        })
    })();

    into_ffi_i32_result(result, -1)
}

/// # Safety
///
/// `world` must be a valid pointer returned by `rg_open_world`.
/// The returned buffer must be freed with `rg_free_buffer`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rg_get_world_descriptor(world: *mut WorldHandle) -> *mut ByteBuffer {
    let result = unsafe {
        with_world(world, |handle| {
            let wld_bytes = handle.wld_bytes().ok();
            let texbsi_id = wld_bytes
                .and_then(|bytes| wld::parse_wld_file(bytes).ok())
                .map(|wld_file| {
                    u16::from_le_bytes([
                        wld_file.sections[0].header[6],
                        wld_file.sections[0].header[7],
                    ])
                })
                .unwrap_or(0);

            let descriptor = RgWorldDescriptor {
                world_id: i32::try_from(handle.world_id()).unwrap_or(-1),
                has_wld: if handle.wld_path_raw().is_some() {
                    1
                } else {
                    0
                },
                _pad: [0; 3],
                texbsi_id,
                _pad2: [0; 2],
                rgm_path: fixed_string::<64>(handle.rgm_path_raw()),
                wld_path: fixed_string::<64>(handle.wld_path_raw().unwrap_or("")),
                palette_path: fixed_string::<64>(handle.palette_path_raw()),
            };

            Ok(bytemuck::bytes_of(&descriptor).to_vec())
        })
    };

    into_ffi_result(result)
}

/// # Safety
///
/// `world` must be a valid pointer returned by `rg_open_world`.
/// The returned buffer must be freed with `rg_free_buffer`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rg_get_world_terrain(world: *mut WorldHandle) -> *mut ByteBuffer {
    let result = unsafe {
        with_world(world, |handle| {
            let wld_bytes = handle.wld_bytes()?.to_vec();

            run_on_large_stack(move || {
                let wld_file = wld::parse_wld_file(&wld_bytes)?;
                let texbsi_id = u16::from_le_bytes([
                    wld_file.sections[0].header[6],
                    wld_file.sections[0].header[7],
                ]);
                let primitives = build_wld_unrolled_primitives(&wld_file, texbsi_id)?;
                serialize_terrain_primitives(primitives)
            })
        })
    };

    into_ffi_result(result)
}

/// # Safety
///
/// `world` must be a valid pointer returned by `rg_open_world`.
/// The returned buffer must be freed with `rg_free_buffer`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rg_get_world_placements(world: *mut WorldHandle) -> *mut ByteBuffer {
    let result = unsafe {
        with_world(world, |handle| {
            let rgm_bytes = handle.rgm_bytes()?;

            run_on_large_stack(move || {
                let (placements, lights) = rgm::extract_rgm_placements(rgm_bytes)?;
                serialize_rgm_placements(&placements, &lights)
            })
        })
    };

    into_ffi_result(result)
}

/// # Safety
///
/// `world` must be a valid pointer returned by `rg_open_world`.
/// The returned buffer must be freed with `rg_free_buffer`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rg_get_world_rgm_runtime(world: *mut WorldHandle) -> *mut ByteBuffer {
    let result = unsafe {
        with_world(world, |handle| {
            let rgm_bytes = handle.rgm_bytes()?;
            run_on_large_stack(move || serialize_rgm_runtime(rgm_bytes))
        })
    };

    into_ffi_result(result)
}

/// # Safety
///
/// `world` must be a valid pointer returned by `rg_open_world`.
/// The returned buffer must be freed with `rg_free_buffer`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rg_decode_texture_world(
    world: *mut WorldHandle,
    texture_id: u16,
    image_id: u8,
) -> *mut ByteBuffer {
    let result = unsafe {
        with_world(world, |handle| {
            let cache = handle.texture_cache_mut();

            run_on_large_stack(move || {
                let (rgba, width, height, frame_count) = cache
                    .get_image_rgba_with_frame_count(texture_id, image_id)
                    .ok_or_else(|| {
                        crate::error::Error::Parse(format!(
                            "texture not found: TEXBSI.{texture_id:03} image {image_id}"
                        ))
                    })?;

                let header = types::TextureHeader {
                    width: i32::from(width),
                    height: i32::from(height),
                    frame_count: i32::from(frame_count),
                    rgba_size: i32::try_from(rgba.len()).map_err(|_| {
                        crate::error::Error::Parse(format!(
                            "rgba_size exceeds i32::MAX: {}",
                            rgba.len()
                        ))
                    })?,
                };

                let mut out =
                    Vec::with_capacity(std::mem::size_of::<types::TextureHeader>() + rgba.len());
                out.extend_from_slice(bytemuck::bytes_of(&header));
                out.extend_from_slice(&rgba);
                Ok(out)
            })
        })
    };

    into_ffi_result(result)
}

/// # Safety
///
/// `world` must be a valid pointer returned by `rg_open_world`.
/// The returned buffer must be freed with `rg_free_buffer`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rg_decode_texture_all_frames_world(
    world: *mut WorldHandle,
    texture_id: u16,
    image_id: u8,
) -> *mut ByteBuffer {
    let result = unsafe {
        with_world(world, |handle| {
            let cache = handle.texture_cache_mut();

            run_on_large_stack(move || {
                let info = cache
                    .get_all_frames_by_image_id(texture_id, image_id)
                    .ok_or_else(|| {
                        crate::error::Error::Parse(format!(
                            "texture not found: TEXBSI.{texture_id:03} image {image_id}"
                        ))
                    })?;

                let header = types::AllFramesHeader {
                    width: i32::from(info.width),
                    height: i32::from(info.height),
                    frame_count: i32::from(info.frame_count),
                };

                let mut out = Vec::new();
                out.extend_from_slice(bytemuck::bytes_of(&header));
                for frame in &info.frames {
                    match frame {
                        Some(rgba) => {
                            let size = i32::try_from(rgba.len()).map_err(|_| {
                                crate::error::Error::Parse(format!(
                                    "rgba_size exceeds i32::MAX: {}",
                                    rgba.len()
                                ))
                            })?;
                            out.extend_from_slice(&size.to_le_bytes());
                            out.extend_from_slice(rgba);
                        }
                        None => {
                            out.extend_from_slice(&0_i32.to_le_bytes());
                        }
                    }
                }
                Ok(out)
            })
        })
    };

    into_ffi_result(result)
}

/// # Safety
///
/// `world` must be a valid pointer returned by `rg_open_world`.
/// `section_tag` must be a valid 4-character null-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rg_rgm_section_count_world(
    world: *mut WorldHandle,
    section_tag: *const c_char,
) -> i32 {
    let result = unsafe {
        with_world(world, |handle| {
            let tag = read_section_tag(section_tag)?;
            let rgm_bytes = handle.rgm_bytes()?;
            let count = scan_rgm_sections(rgm_bytes, &tag).len();
            i32::try_from(count).map_err(|_| {
                crate::error::Error::Parse(format!("section count exceeds i32::MAX: {count}"))
            })
        })
    };

    into_ffi_i32_result(result, -1)
}

fn read_section_tag(tag_ptr: *const c_char) -> crate::Result<[u8; 4]> {
    let tag_str = unsafe { read_c_str(tag_ptr, "section_tag") }?;
    let bytes = tag_str.as_bytes();
    if bytes.len() != 4 {
        return Err(crate::error::Error::Parse(format!(
            "section_tag must be exactly 4 bytes, got {}",
            bytes.len()
        )));
    }
    Ok([bytes[0], bytes[1], bytes[2], bytes[3]])
}

/// # Safety
///
/// `world` must be a valid pointer returned by `rg_open_world`.
/// `section_tag` must be a valid 4-character null-terminated string.
/// The returned buffer must be freed with `rg_free_buffer`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rg_get_rgm_section_world(
    world: *mut WorldHandle,
    section_tag: *const c_char,
    section_index: i32,
) -> *mut ByteBuffer {
    let result = unsafe {
        with_world(world, |handle| {
            let tag = read_section_tag(section_tag)?;
            let idx = i32_to_usize(section_index, "section_index")?;
            let rgm_bytes = handle.rgm_bytes()?;
            let sections = scan_rgm_sections(rgm_bytes, &tag);
            let payload = sections.get(idx).ok_or_else(|| {
                crate::error::Error::Parse(format!(
                    "section '{}' index {} out of range (found {})",
                    String::from_utf8_lossy(&tag),
                    idx,
                    sections.len()
                ))
            })?;
            Ok(payload.to_vec())
        })
    };

    into_ffi_result(result)
}
