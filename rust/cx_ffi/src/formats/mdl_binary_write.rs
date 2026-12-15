//! C ABI builder for `cx_core::formats::mdl_binary_write::serialize_mdl`.

extern crate alloc;

use alloc::boxed::Box;
use alloc::vec::Vec;

use cx_core::formats::mdl_binary_write::{
    MdlWriteAabb, MdlWriteAabbNode, MdlWriteAnim, MdlWriteAnimMesh, MdlWriteController,
    MdlWriteDangly, MdlWriteEmitter, MdlWriteEvent, MdlWriteFace, MdlWriteLight, MdlWriteMesh,
    MdlWriteModel, MdlWriteNode, MdlWriteReference, MdlWriteSkin, serialize_mdl,
};

use core::mem::size_of;

use crate::bytes_from_raw;

#[inline]
fn mut_ptr_ok<T>(p: *mut T) -> bool {
    !p.is_null() && p.is_aligned()
}

#[inline]
unsafe fn slice_from_raw<'a, T>(ptr: *const T, len: usize) -> &'a [T] {
    let elem = size_of::<T>();
    if len == 0 || ptr.is_null() || !ptr.is_aligned() || elem == 0 || len > (isize::MAX as usize) / elem {
        return &[];
    }
    unsafe { core::slice::from_raw_parts(ptr, len) }
}

pub struct MdlWriteBuilder {
    model: MdlWriteModel,
}

pub struct MdlWriteBytes {
    data: Vec<u8>,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct MdlWMeshHdr {
    pub bmin: [f32; 3],
    pub bmax: [f32; 3],
    pub radius: f32,
    pub average: [f32; 3],
    pub diffuse: [f32; 3],
    pub ambient: [f32; 3],
    pub specular: [f32; 3],
    pub shininess: f32,
    pub transparency_hint: i32,
    pub render_hint_id: i32,
    pub tile_fade: i32,
    pub surface_area: f32,
    pub shadow: u8,
    pub beaming: u8,
    pub render: u8,
    pub rotate_texture: u8,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct MdlWFace {
    pub plane_normal: [f32; 3],
    pub plane_distance: f32,
    pub surface: i32,
    pub adj: [i16; 3],
    pub v: [u16; 3],
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct MdlWAabbNode {
    pub bmin: [f32; 3],
    pub bmax: [f32; 3],
    pub left: i32,
    pub right: i32,
    pub face: i32,
    pub plane: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct MdlWLightHdr {
    pub flare_radius: f32,
    pub priority: i32,
    pub ambient_only: u8,
    pub dynamic: u8,
    pub affect_dynamic: u8,
    pub shadow: u8,
    pub generate_flare: u8,
    pub fading: u8,
    pub _pad0: u8,
    pub _pad1: u8,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct MdlWEmitterHdr {
    pub dead_space: f32,
    pub blast_radius: f32,
    pub blast_length: f32,
    pub x_grid: i32,
    pub y_grid: i32,
    pub spawn_type: i32,
    pub flags: u32,
    pub render_order: i16,
    pub two_sided_tex: u8,
    pub loop_flag: u8,
}

/// Copy raw single-byte MDL string bytes (Latin-1/CP1252, MDL-BIN-007) without UTF-8 re-encoding.
unsafe fn raw_str_bytes(ptr: *const u8, len: usize) -> Vec<u8> {
    unsafe { bytes_from_raw(ptr, len) }.to_vec()
}

fn node_mut(b: &mut MdlWriteBuilder, anim_idx: i32, node_idx: i32) -> Option<&mut MdlWriteNode> {
    if node_idx < 0 {
        return None;
    }
    let ni = node_idx as usize;
    if anim_idx < 0 {
        b.model.nodes.get_mut(ni)
    } else {
        b.model.anims.get_mut(anim_idx as usize)?.nodes.get_mut(ni)
    }
}

fn write_err(err_buf: *mut u8, err_cap: usize, msg: &str) {
    if err_buf.is_null() || err_cap == 0 {
        return;
    }
    let bytes = msg.as_bytes();
    let n = bytes.len().min(err_cap - 1);
    unsafe {
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), err_buf, n);
        *err_buf.add(n) = 0;
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdlw_new(
    name: *const u8,
    name_len: usize,
    super_name: *const u8,
    super_len: usize,
    classification: u8,
    fog: u8,
    anim_scale: f32,
    bmin: *const f32,
    bmax: *const f32,
    radius: f32,
    node_id_next: u32,
) -> *mut MdlWriteBuilder {
    let bmin_s = unsafe { slice_from_raw(bmin, 3) };
    let bmax_s = unsafe { slice_from_raw(bmax, 3) };
    let bmin_v = if bmin_s.len() == 3 {
        [bmin_s[0], bmin_s[1], bmin_s[2]]
    } else {
        [0.0; 3]
    };
    let bmax_v = if bmax_s.len() == 3 {
        [bmax_s[0], bmax_s[1], bmax_s[2]]
    } else {
        [0.0; 3]
    };
    let model = MdlWriteModel {
        stated_name: unsafe { raw_str_bytes(name, name_len) },
        super_name: unsafe { raw_str_bytes(super_name, super_len) },
        classification,
        fog: fog != 0,
        anim_scale,
        bmin: bmin_v,
        bmax: bmax_v,
        radius,
        node_id_next,
        nodes: Vec::new(),
        anims: Vec::new(),
    };
    Box::into_raw(Box::new(MdlWriteBuilder { model }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdlw_free(b: *mut MdlWriteBuilder) {
    if mut_ptr_ok(b) {
        unsafe { drop(Box::from_raw(b)) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdlw_add_anim(
    b: *mut MdlWriteBuilder,
    name: *const u8,
    name_len: usize,
    length: f32,
    trans_time: f32,
    anim_root: *const u8,
    anim_root_len: usize,
    node_count: u32,
) -> i32 {
    if !mut_ptr_ok(b) {
        return -1;
    }
    let builder = unsafe { &mut *b };
    let idx = builder.model.anims.len();
    builder.model.anims.push(MdlWriteAnim {
        name: unsafe { raw_str_bytes(name, name_len) },
        length,
        trans_time,
        anim_root: unsafe { raw_str_bytes(anim_root, anim_root_len) },
        node_count,
        events: Vec::new(),
        nodes: Vec::new(),
    });
    i32::try_from(idx).unwrap_or(-1)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdlw_add_anim_event(
    b: *mut MdlWriteBuilder,
    anim_idx: i32,
    time: f32,
    name: *const u8,
    name_len: usize,
) {
    if !mut_ptr_ok(b) || anim_idx < 0 {
        return;
    }
    let builder = unsafe { &mut *b };
    if let Some(anim) = builder.model.anims.get_mut(anim_idx as usize) {
        anim.events.push(MdlWriteEvent {
            time,
            name: unsafe { raw_str_bytes(name, name_len) },
        });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdlw_add_node(
    b: *mut MdlWriteBuilder,
    anim_idx: i32,
    name: *const u8,
    name_len: usize,
    inherit_color: u8,
    part_number: i32,
    content_flags: u32,
    children: *const i32,
    child_count: usize,
) -> i32 {
    if !mut_ptr_ok(b) {
        return -1;
    }
    let builder = unsafe { &mut *b };
    let child_slice = unsafe { slice_from_raw(children, child_count) };
    let kids: Vec<usize> = child_slice
        .iter()
        .filter_map(|&c| usize::try_from(c).ok())
        .collect();
    let node = MdlWriteNode {
        name: unsafe { raw_str_bytes(name, name_len) },
        inherit_color: inherit_color != 0,
        part_number,
        content_flags,
        children: kids,
        ..Default::default()
    };
    let list = if anim_idx < 0 {
        &mut builder.model.nodes
    } else {
        let Some(anim) = builder.model.anims.get_mut(anim_idx as usize) else {
            return -1;
        };
        &mut anim.nodes
    };
    let idx = list.len();
    list.push(node);
    i32::try_from(idx).unwrap_or(-1)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdlw_add_controller(
    b: *mut MdlWriteBuilder,
    anim_idx: i32,
    node_idx: i32,
    ctl_type: u32,
    columns: u8,
    bezier: u8,
    times: *const f32,
    keys: usize,
    values: *const f32,
    val_count: usize,
) {
    if !mut_ptr_ok(b) {
        return;
    }
    let builder = unsafe { &mut *b };
    let Some(node) = node_mut(builder, anim_idx, node_idx) else {
        return;
    };
    let t_slice = unsafe { slice_from_raw(times, keys) };
    let v_slice = unsafe { slice_from_raw(values, val_count) };
    node.controllers.push(MdlWriteController {
        ctl_type,
        columns,
        bezier: bezier != 0,
        times: t_slice.to_vec(),
        values: v_slice.to_vec(),
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdlw_set_mesh(
    b: *mut MdlWriteBuilder,
    anim_idx: i32,
    node_idx: i32,
    hdr: *const MdlWMeshHdr,
    tex0: *const u8,
    tex0_len: usize,
    tex1: *const u8,
    tex1_len: usize,
    tex2: *const u8,
    tex2_len: usize,
    mat_name: *const u8,
    mat_len: usize,
    faces: *const MdlWFace,
    face_count: usize,
    positions: *const [f32; 3],
    pos_count: usize,
    normals: *const [f32; 3],
    nrm_count: usize,
    tangents: *const [f32; 4],
    tan_count: usize,
    colors: *const u32,
    col_count: usize,
    leftover: *const u32,
    leftover_count: usize,
) {
    if !mut_ptr_ok(b) || hdr.is_null() {
        return;
    }
    let builder = unsafe { &mut *b };
    let Some(node) = node_mut(builder, anim_idx, node_idx) else {
        return;
    };
    let h = unsafe { *hdr };
    let face_slice = unsafe { slice_from_raw(faces, face_count) };
    let mut face_vec = Vec::with_capacity(face_slice.len());
    for f in face_slice {
        face_vec.push(MdlWriteFace {
            plane_normal: f.plane_normal,
            plane_distance: f.plane_distance,
            surface: f.surface,
            adj: f.adj,
            v: f.v,
        });
    }
    node.mesh = Some(MdlWriteMesh {
        bmin: h.bmin,
        bmax: h.bmax,
        radius: h.radius,
        average: h.average,
        diffuse: h.diffuse,
        ambient: h.ambient,
        specular: h.specular,
        shininess: h.shininess,
        shadow: h.shadow != 0,
        beaming: h.beaming != 0,
        render: h.render != 0,
        transparency_hint: h.transparency_hint,
        render_hint_id: h.render_hint_id,
        tile_fade: h.tile_fade,
        rotate_texture: h.rotate_texture != 0,
        surface_area: h.surface_area,
        textures: [
            unsafe { raw_str_bytes(tex0, tex0_len) },
            unsafe { raw_str_bytes(tex1, tex1_len) },
            unsafe { raw_str_bytes(tex2, tex2_len) },
        ],
        material_name: unsafe { raw_str_bytes(mat_name, mat_len) },
        faces: face_vec,
        positions: unsafe { slice_from_raw(positions, pos_count) }.to_vec(),
        normals: unsafe { slice_from_raw(normals, nrm_count) }.to_vec(),
        tangents: unsafe { slice_from_raw(tangents, tan_count) }.to_vec(),
        uvs: [Vec::new(), Vec::new(), Vec::new(), Vec::new()],
        colors: unsafe { slice_from_raw(colors, col_count) }.to_vec(),
        index_groups: Vec::new(),
        leftover_faces: unsafe { slice_from_raw(leftover, leftover_count) }.to_vec(),
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdlw_set_mesh_uv(
    b: *mut MdlWriteBuilder,
    anim_idx: i32,
    node_idx: i32,
    set: u32,
    uvs: *const [f32; 2],
    count: usize,
) {
    if !mut_ptr_ok(b) || set >= 4 {
        return;
    }
    let builder = unsafe { &mut *b };
    let Some(mesh) = node_mut(builder, anim_idx, node_idx).and_then(|n| n.mesh.as_mut()) else {
        return;
    };
    mesh.uvs[set as usize] = unsafe { slice_from_raw(uvs, count) }.to_vec();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdlw_add_mesh_index_group(
    b: *mut MdlWriteBuilder,
    anim_idx: i32,
    node_idx: i32,
    indices: *const u16,
    count: usize,
) {
    if !mut_ptr_ok(b) {
        return;
    }
    let builder = unsafe { &mut *b };
    let Some(mesh) = node_mut(builder, anim_idx, node_idx).and_then(|n| n.mesh.as_mut()) else {
        return;
    };
    mesh.index_groups
        .push(unsafe { slice_from_raw(indices, count) }.to_vec());
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdlw_set_skin(
    b: *mut MdlWriteBuilder,
    node_idx: i32,
    weights: *const [f32; 4],
    w_count: usize,
    bone_indices: *const [i16; 4],
    bi_count: usize,
    bone_map: *const i16,
    bm_count: usize,
    qbone: *const [f32; 4],
    q_count: usize,
    tbone: *const [f32; 3],
    t_count: usize,
    const_idx: *const i32,
    c_count: usize,
    slot_to_part: *const i16,
) {
    if !mut_ptr_ok(b) {
        return;
    }
    let builder = unsafe { &mut *b };
    let Some(node) = node_mut(builder, -1, node_idx) else {
        return;
    };
    let mut s2p = [0i16; 64];
    let s2p_in = unsafe { slice_from_raw(slot_to_part, 64) };
    if s2p_in.len() == 64 {
        s2p.copy_from_slice(s2p_in);
    }
    node.skin = Some(MdlWriteSkin {
        weights: unsafe { slice_from_raw(weights, w_count) }.to_vec(),
        bone_indices: unsafe { slice_from_raw(bone_indices, bi_count) }.to_vec(),
        bone_map: unsafe { slice_from_raw(bone_map, bm_count) }.to_vec(),
        qbone_ref_inv: unsafe { slice_from_raw(qbone, q_count) }.to_vec(),
        tbone_ref_inv: unsafe { slice_from_raw(tbone, t_count) }.to_vec(),
        bone_constant_indices: unsafe { slice_from_raw(const_idx, c_count) }.to_vec(),
        slot_to_part: s2p,
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdlw_set_dangly(
    b: *mut MdlWriteBuilder,
    node_idx: i32,
    constraints: *const f32,
    count: usize,
    displacement: f32,
    tightness: f32,
    period: f32,
) {
    if !mut_ptr_ok(b) {
        return;
    }
    let builder = unsafe { &mut *b };
    let Some(node) = node_mut(builder, -1, node_idx) else {
        return;
    };
    node.dangly = Some(MdlWriteDangly {
        constraints: unsafe { slice_from_raw(constraints, count) }.to_vec(),
        displacement,
        tightness,
        period,
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdlw_set_animmesh(
    b: *mut MdlWriteBuilder,
    anim_idx: i32,
    node_idx: i32,
    sample_period: f32,
    vert_frames: u32,
    uv_frames: u32,
    flat_verts: *const [f32; 3],
    fv_count: usize,
    flat_uvs: *const [f32; 2],
    fu_count: usize,
) {
    if !mut_ptr_ok(b) {
        return;
    }
    let builder = unsafe { &mut *b };
    let Some(node) = node_mut(builder, anim_idx, node_idx) else {
        return;
    };
    node.anim_mesh = Some(MdlWriteAnimMesh {
        sample_period,
        vert_frames,
        uv_frames,
        flat_verts: unsafe { slice_from_raw(flat_verts, fv_count) }.to_vec(),
        flat_uvs: unsafe { slice_from_raw(flat_uvs, fu_count) }.to_vec(),
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdlw_set_aabb(
    b: *mut MdlWriteBuilder,
    node_idx: i32,
    nodes: *const MdlWAabbNode,
    count: usize,
) {
    if !mut_ptr_ok(b) {
        return;
    }
    let builder = unsafe { &mut *b };
    let Some(node) = node_mut(builder, -1, node_idx) else {
        return;
    };
    let sl = unsafe { slice_from_raw(nodes, count) };
    let mut out = Vec::with_capacity(sl.len());
    for a in sl {
        out.push(MdlWriteAabbNode {
            bmin: a.bmin,
            bmax: a.bmax,
            left: a.left,
            right: a.right,
            face: a.face,
            plane: a.plane,
        });
    }
    node.aabb = Some(MdlWriteAabb { nodes: out });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdlw_set_light(
    b: *mut MdlWriteBuilder,
    node_idx: i32,
    hdr: *const MdlWLightHdr,
    sizes: *const f32,
    sizes_n: usize,
    positions: *const f32,
    pos_n: usize,
    colors: *const [f32; 3],
    col_n: usize,
) {
    if !mut_ptr_ok(b) || hdr.is_null() {
        return;
    }
    let builder = unsafe { &mut *b };
    let Some(node) = node_mut(builder, -1, node_idx) else {
        return;
    };
    let h = unsafe { *hdr };
    node.light = Some(MdlWriteLight {
        flare_radius: h.flare_radius,
        priority: h.priority,
        ambient_only: h.ambient_only != 0,
        dynamic: h.dynamic != 0,
        affect_dynamic: h.affect_dynamic != 0,
        shadow: h.shadow != 0,
        generate_flare: h.generate_flare != 0,
        fading: h.fading != 0,
        flare_sizes: unsafe { slice_from_raw(sizes, sizes_n) }.to_vec(),
        flare_positions: unsafe { slice_from_raw(positions, pos_n) }.to_vec(),
        flare_colors: unsafe { slice_from_raw(colors, col_n) }.to_vec(),
        flare_textures: Vec::new(),
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdlw_add_light_flare_tex(
    b: *mut MdlWriteBuilder,
    node_idx: i32,
    tex: *const u8,
    tex_len: usize,
) {
    if !mut_ptr_ok(b) {
        return;
    }
    let builder = unsafe { &mut *b };
    let Some(light) = node_mut(builder, -1, node_idx).and_then(|n| n.light.as_mut()) else {
        return;
    };
    light.flare_textures.push(unsafe { raw_str_bytes(tex, tex_len) });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdlw_set_emitter(
    b: *mut MdlWriteBuilder,
    node_idx: i32,
    hdr: *const MdlWEmitterHdr,
    update: *const u8,
    update_len: usize,
    render: *const u8,
    render_len: usize,
    blend: *const u8,
    blend_len: usize,
    texture: *const u8,
    texture_len: usize,
    chunk_name: *const u8,
    chunk_len: usize,
) {
    if !mut_ptr_ok(b) || hdr.is_null() {
        return;
    }
    let builder = unsafe { &mut *b };
    let Some(node) = node_mut(builder, -1, node_idx) else {
        return;
    };
    let h = unsafe { *hdr };
    node.emitter = Some(MdlWriteEmitter {
        dead_space: h.dead_space,
        blast_radius: h.blast_radius,
        blast_length: h.blast_length,
        x_grid: h.x_grid,
        y_grid: h.y_grid,
        spawn_type: h.spawn_type,
        update: unsafe { raw_str_bytes(update, update_len) },
        render: unsafe { raw_str_bytes(render, render_len) },
        blend: unsafe { raw_str_bytes(blend, blend_len) },
        texture: unsafe { raw_str_bytes(texture, texture_len) },
        chunk_name: unsafe { raw_str_bytes(chunk_name, chunk_len) },
        two_sided_tex: h.two_sided_tex != 0,
        loop_flag: h.loop_flag != 0,
        render_order: h.render_order,
        flags: h.flags,
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdlw_set_reference(
    b: *mut MdlWriteBuilder,
    node_idx: i32,
    model: *const u8,
    model_len: usize,
    reattachable: u8,
) {
    if !mut_ptr_ok(b) {
        return;
    }
    let builder = unsafe { &mut *b };
    let Some(node) = node_mut(builder, -1, node_idx) else {
        return;
    };
    node.reference = Some(MdlWriteReference {
        model: unsafe { raw_str_bytes(model, model_len) },
        reattachable: reattachable != 0,
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdlw_finish(
    b: *mut MdlWriteBuilder,
    out_bytes: *mut *mut MdlWriteBytes,
    err_buf: *mut u8,
    err_cap: usize,
) -> u8 {
    if !mut_ptr_ok(b) || out_bytes.is_null() {
        write_err(err_buf, err_cap, "invalid builder or output pointer");
        return 0;
    }
    let builder = unsafe { &*b };
    match serialize_mdl(&builder.model) {
        Ok(data) => {
            unsafe { *out_bytes = Box::into_raw(Box::new(MdlWriteBytes { data })) };
            1
        }
        Err(e) => {
            unsafe { *out_bytes = core::ptr::null_mut() };
            write_err(err_buf, err_cap, e.as_str());
            0
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdlw_bytes_ptr(buf: *const MdlWriteBytes) -> *const u8 {
    if buf.is_null() {
        return core::ptr::null();
    }
    unsafe { (*buf).data.as_ptr() }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdlw_bytes_len(buf: *const MdlWriteBytes) -> usize {
    if buf.is_null() {
        return 0;
    }
    unsafe { (*buf).data.len() }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdlw_bytes_free(buf: *mut MdlWriteBytes) {
    if mut_ptr_ok(buf) {
        unsafe { drop(Box::from_raw(buf)) };
    }
}
