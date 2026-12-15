use super::*;

// ===========================================================================
// 1. TexRegistry / TexScan / TexStream / ResLocate / ModelFeed / MtrFeed Tests
// ===========================================================================

#[test]
fn arturo_grid_clamp_and_pow2() {
    assert_eq!(arturo_clamp_grid(-10, 0), (1, 1, true));
    assert_eq!(arturo_clamp_grid(0, 15), (1, 15, true));
    assert_eq!(arturo_clamp_grid(15, 64), (15, 64, false));
    assert_eq!(arturo_clamp_grid(64, 64), (64, 64, false));
    assert_eq!(arturo_clamp_grid(1024, 1024), (ARTURO_MAX_GRID, ARTURO_MAX_GRID, true));

    assert!(!arturo_is_pow2(-4));
    assert!(!arturo_is_pow2(0));
    assert!(arturo_is_pow2(1));
    assert!(arturo_is_pow2(2));
    assert!(!arturo_is_pow2(3));
    assert!(arturo_is_pow2(64));
    assert!(!arturo_is_pow2(65));
    assert!(arturo_is_pow2(1 << 30));
    assert!(!arturo_is_pow2(i32::MIN));
}

#[test]
fn txi_cycle_parse_and_step_fixes_negative_fps_runaway() {
    let parsed = txi_parse_cycle(
        b"blending additive\ndecal 1\nnumx 4\nnumy 2\nproceduretype cycle\nfps 12.5\n",
    );
    assert_eq!(parsed.blend, TXI_BLEND_ADDITIVE);
    assert_eq!(parsed.decal, 1);
    assert_eq!(parsed.num_x, 4);
    assert_eq!(parsed.num_y, 2);
    assert_eq!(parsed.cycle, 1);
    assert!((parsed.fps - 12.5).abs() < 1e-6);

    // Adversarial: negative FPS in C# (`TexRegistry.Cycle.cs:189`) caused `1/fps < acc` to
    // trigger every frame even at dt=0! Fixed here: negative/zero/NaN fps never advances.
    let neg = txi_cycle_step(0.0, 0.0, -5.0, 0, 4, 2);
    assert_eq!(neg.stepped, 0);
    assert_eq!(neg.next_frame, 0);
    assert_eq!(neg.next_acc, 0.0);

    let nan = txi_cycle_step(0.1, 0.016, f32::NAN, 3, 4, 2);
    assert_eq!(nan.stepped, 0);
    assert_eq!(nan.next_frame, 3);

    // Zero grid cannot divide-by-zero
    let zero = txi_cycle_step(0.0, 0.2, 10.0, 0, 0, 0);
    assert_eq!(zero.stepped, 0);
    assert_eq!(zero.next_frame, 0);

    // Normal wrap-around: 2x2 = 4 cells, fps=10 (period=0.1s), dt=0.15s -> advances frame 3 -> 0
    let ok = txi_cycle_step(0.0, 0.15, 10.0, 3, 2, 2);
    assert_eq!(ok.stepped, 1);
    assert_eq!(ok.next_frame, 0);
    assert_eq!(ok.next_acc, 0.0);

    // Sub-period dt accumulates without stepping
    let sub = txi_cycle_step(0.02, 0.03, 10.0, 1, 2, 2);
    assert_eq!(sub.stepped, 0);
    assert_eq!(sub.next_frame, 1);
    assert!((sub.next_acc - 0.05).abs() < 1e-5);
}

#[test]
fn arturo_parse_and_step_clock() {
    let a = txi_parse_arturo(
        b"proceduretype arturo\narturowidth 32\narturoheight 64\ndistort 1\ndistortangle 2\ndistortionamplitude 7.5\nspeed 2.0\n",
    );
    assert_eq!(a.on, 1);
    assert_eq!(a.grid_w, 32);
    assert_eq!(a.grid_h, 64);
    assert_eq!(a.distort, 1);
    assert_eq!(a.angle, 2);
    assert!((a.amplitude - 7.5).abs() < 1e-6);
    assert!((a.speed - 2.0).abs() < 1e-6);

    // Non-finite or negative dt/speed never poison clock
    let bad = arturo_step_clock(0.5, f32::NAN, 0, 0.2, 1.0);
    assert_eq!(bad.do_wave, 0);
    assert_eq!(bad.do_warp, 0);
    assert!(bad.next_acc.is_finite() && bad.next_phase.is_finite());

    // sub=1 -> next_sub=2 -> do_warp=1
    let warp = arturo_step_clock(0.0, 0.04, 1, 0.0, 1.0);
    assert_eq!(warp.next_sub, 2);
    assert_eq!(warp.do_warp, 1);
    assert_eq!(warp.do_wave, 0);

    // sub=2 -> next_sub=0 with phase crossing 1.0 -> do_wave=1
    let wave = arturo_step_clock(0.0, 0.05, 2, 0.99, 2.0);
    assert_eq!(wave.next_sub, 0);
    assert_eq!(wave.do_wave, 1);
    assert!(wave.next_phase >= 0.0 && wave.next_phase < 1.0);
}

#[test]
fn tex_scan_cell_and_dxt_overflow_guards() {
    // Normal 512x512 RGBA8, 4x2 flipbook, cell 5 (col=1, row=1)
    let c = tex_scan_cell_bounds(512, 512, 4, 4, 2, 5);
    assert_eq!(c.valid, 1);
    assert_eq!(c.cw, 128);
    assert_eq!(c.ch, 256);
    assert_eq!(c.x0, 128);
    assert_eq!(c.y0, 256);
    assert_eq!(c.stride, 2048);
    assert_eq!(c.image_bytes, 1_048_576);

    // Adversarial C# overflow inputs (`TexScan.cs:104,107`)
    assert_eq!(tex_scan_cell_bounds(i32::MAX, i32::MAX, 4, 1, 1, 0).valid, 0);
    assert_eq!(tex_scan_cell_bounds(100_000, 100_000, 4, 1, 1, 0).valid, 0);
    assert_eq!(tex_scan_cell_bounds(64, 64, 4, 4, 4, 16).valid, 0);
    assert_eq!(tex_scan_cell_bounds(64, 64, 4, 4, 4, -1).valid, 0);
    assert_eq!(tex_scan_cell_bounds(64, 64, 5, 1, 1, 0).valid, 0);

    // DXT1 / DXT5 level 0 byte span (`TexScan.cs:235`)
    assert_eq!(tex_scan_dxt_bytes(20, 4, 4, false), Some(28));
    assert_eq!(tex_scan_dxt_bytes(20, 4, 4, true), Some(36));
    assert_eq!(tex_scan_dxt_bytes(-1, 4, 4, true), None);
    assert_eq!(tex_scan_dxt_bytes(20, 0, 4, true), None);
    assert_eq!(tex_scan_dxt_bytes(20, i32::MAX, i32::MAX, true), None);
}

#[test]
fn tex_stream_res_locate_model_and_mtr_feed() {
    assert_eq!(tex_stream_budget_ms(true, false, true, 0), 0);
    assert_eq!(tex_stream_budget_ms(false, true, true, 0), 0);
    assert_eq!(tex_stream_budget_ms(false, false, true, 0), TEX_STREAM_LOADING_MS);
    assert_eq!(tex_stream_budget_ms(false, false, true, 1), TEX_STREAM_PLACED_MS);

    assert_eq!(tex_stream_segment(true, 0, 0), 0);
    assert_eq!(tex_stream_segment(false, 0, 0), 1);
    assert_eq!(tex_stream_segment(false, 5, 0), 2);
    assert_eq!(tex_stream_segment(false, 5, 1), 3);

    assert!(tex_stream_can_hold(0, 64));
    assert!(tex_stream_can_hold(64, 64));
    assert!(!tex_stream_can_hold(65, 64));
    assert!(!tex_stream_can_hold(-1, 64));

    // Case-insensitive FNV-1a 64-bit + NUL stop
    assert_eq!(
        res_locate_fnv1a_lower(b"Ttr01_Floor\0ignored"),
        res_locate_fnv1a_lower(b"ttr01_floor")
    );
    assert_eq!(res_locate_fnv1a_lower(b""), 0xCBF2_9CE4_8422_2325);

    // LoosePath overflow guard (`ResLocate.cs:264-268`)
    let ok = res_locate_loose_path_plan(b"/data/override", b"ttr01_floor");
    assert_eq!(ok.ok, 1);
    assert_eq!(ok.need_sep, 1);
    assert_eq!(ok.total_len, 14 + 1 + 11);

    let big_dir = [b'a'; 600];
    let big_rr = [b'z'; 64];
    let clamped = res_locate_loose_path_plan(&big_dir, &big_rr);
    assert_eq!(clamped.ok, 1);
    assert_eq!(clamped.resref_copy_len, RES_LOC_RESREF_CHARS);
    assert!(clamped.total_len < RES_LOC_MAX_PATH);

    // ModelFeed split key & MtrFeed cap
    let k = model_feed_split_key(b"c_kobold");
    assert_eq!(k.is_wok, 0);
    assert_eq!(k.res_type, RES_TYPE_MDL);
    assert_eq!(k.name_len, 8);
    let w = model_feed_split_key(b"ttr01_a01_01.WOK");
    assert_eq!(w.is_wok, 1);
    assert_eq!(w.res_type, RES_TYPE_WOK);
    assert_eq!(w.name_len, 12);

    assert_eq!(mtr_feed_enqueue_decision(0, false, false), MTR_QUEUE_ENQUEUE);
    assert_eq!(mtr_feed_enqueue_decision(0, false, true), MTR_QUEUE_ALREADY_KNOWN);
    assert_eq!(mtr_feed_enqueue_decision(0, true, false), MTR_QUEUE_ALREADY_QUEUED);
    assert_eq!(
        mtr_feed_enqueue_decision(MTR_FEED_MAX_QUEUED, false, false),
        MTR_QUEUE_DROPPED_FULL
    );
}

// ===========================================================================
// 2. PltColors / PltPalettes / PltVerify / MtrDef / MtrParams Tests
// ===========================================================================

#[test]
fn plt_clamp_pack_unpack_and_word_bounds() {
    assert_eq!(plt_clamp_row(-1).row, 0);
    assert_eq!(plt_clamp_row(-1).clamped, 1);
    assert_eq!(plt_clamp_row(1792).row, 1791);
    assert_eq!(plt_clamp_row(1792).clamped, 1);
    assert_eq!(plt_clamp_row(255).row, 255);
    assert_eq!(plt_clamp_row(255).clamped, 0);

    let rows = [0u16, 17, 255, 512, 1024, 1500, 1791, 42, 99, 777];
    let packed = plt_pack_record_words(&rows, true, false);
    assert_eq!(packed.words[5], PLT_FLAG_PLT | PLT_FLAG_CLAMP);
    for (layer, &expected) in rows.iter().enumerate() {
        assert_eq!(plt_unpack_row(&packed.words, layer), expected);
    }

    // Fixes C# `PltColors.cs:299-300` missing `word` bounds check!
    assert_eq!(plt_word_index(0, -1, 10, 60).valid, 0);
    assert_eq!(plt_word_index(0, 6, 10, 60).valid, 0);
    assert_eq!(plt_word_index(-1, 0, 10, 60).valid, 0);
    assert_eq!(plt_word_index(10, 0, 10, 60).valid, 0);
    let ok = plt_word_index(3, 5, 10, 60);
    assert_eq!(ok.valid, 1);
    assert_eq!(ok.flat_idx, 23);
}

#[test]
fn plt_compose_slot_vertical_flip_and_bounds() {
    let mut master = alloc::vec![0xAAu8; PLT_SLOTS * PLT_SLOT_BYTES];
    // 256x2 RGBA image: row 0 = all 0x11, row 1 = all 0x22.
    // Vertical flip puts row 1 at master row 0 and row 0 at master row 1; rest of slot zeroed.
    let mut rgba = alloc::vec![0x11u8; 256 * 2 * 4];
    for b in &mut rgba[256 * 4..] {
        *b = 0x22;
    }
    assert!(plt_compose_slot(&mut master, 1, &rgba, 256, 2));
    let base = PLT_SLOT_BYTES;
    assert_eq!(master[base], 0x22);
    assert_eq!(master[base + 256 * 4], 0x11);
    assert_eq!(master[base + 256 * 8], 0x00); // zeroed tail
    assert_eq!(master[0], 0xAA); // slot 0 untouched

    // Adversarial OOB / negative / undersized buffers
    assert!(!plt_compose_slot(&mut master, -1, &rgba, 256, 2));
    assert!(!plt_compose_slot(&mut master, 7, &rgba, 256, 2));
    assert!(!plt_compose_slot(&mut master, 0, &rgba, 0, 2));
    assert!(!plt_compose_slot(&mut master, 0, &rgba, 256, -5));
    assert!(!plt_compose_slot(&mut master, 0, &rgba[..16], 256, 2));

    assert!(plt_row_is_graded(&[0, 0, 0, 128]));
    assert!(!plt_row_is_graded(&[0, 0, 0, 255, 0, 0, 0, 0]));
    assert_eq!(plt_verify_pixel_bytes(256, 256), Some(262_144));
    assert_eq!(plt_verify_pixel_bytes(i32::MAX, i32::MAX), None);
    assert_eq!(plt_verify_pixel_bytes(0, 10), None);
}

#[test]
fn mtr_line_render_hint_flag_and_nan_safe_clamp() {
    assert_eq!(mtr_classify_line(b"  # comment").kind, MTR_LINE_SKIP);
    assert_eq!(mtr_classify_line(b"// comment").kind, MTR_LINE_SKIP);
    assert_eq!(mtr_classify_line(b"   \t\r").kind, MTR_LINE_SKIP);

    let rh = mtr_classify_line(b"  renderhint   NormalAndSpecMapped");
    assert_eq!(rh.kind, MTR_LINE_RENDERHINT);
    assert_eq!(
        &b"  renderhint   NormalAndSpecMapped"[rh.rest_start..rh.rest_start + rh.rest_len],
        b"NormalAndSpecMapped"
    );

    let t12 = mtr_classify_line(b"texture12  snow_mask");
    assert_eq!(t12.kind, MTR_LINE_TEXTURE);
    assert_eq!(t12.tex_slot, 12);

    assert_eq!(mtr_extract_render_hint(b"NormalAndSpecMapped"), 2);
    assert_eq!(mtr_extract_render_hint(b"NormalTangents"), 3);
    assert_eq!(mtr_extract_render_hint(b"None"), 1);
    assert_eq!(mtr_extract_render_hint(b"Other"), 0);

    assert!(mtr_parse_flag(b"1", false));
    assert!(mtr_parse_flag(b"TRUE", false));
    assert!(!mtr_parse_flag(b"0", true));
    assert!(!mtr_parse_flag(b"false", true));
    assert!(mtr_parse_flag(b"unknown", true));

    // Fixes C# `Math.Clamp(float.NaN, 0f, 1f) == NaN` and `(int)float.NaN` UB!
    assert_eq!(mtr_clamp_ext_unit(f32::NAN), 0.0);
    assert_eq!(mtr_clamp_ext_unit(f32::INFINITY), 0.0);
    assert_eq!(mtr_clamp_ext_unit(-2.0), 0.0);
    assert_eq!(mtr_clamp_ext_unit(3.0), 1.0);
    assert_eq!(mtr_clamp_emissive(f32::NAN), 0.0);
    assert_eq!(mtr_clamp_emissive(-5.0), 0.0);
    assert_eq!(mtr_clamp_emissive(200.0), MTR_DEF_MAX_EMISSIVE);
    assert_eq!(mtr_sanitize_int_param(f32::NAN, true, 7), 7);
    assert_eq!(mtr_sanitize_int_param(1e20, true, 7), 7);
    assert_eq!(mtr_sanitize_int_param(2.5, true, 0), 2); // banker's rounding
    assert_eq!(mtr_sanitize_int_param(3.5, true, 0), 4);
    assert_eq!(mtr_sanitize_int_param(3.9, false, 0), 3);
}

// ===========================================================================
// 3. TextFontLoad / TextFonts / TextMarkup / TextQuads Tests
// ===========================================================================

#[test]
fn text_next_pow2_and_crop_width_fix_infinite_loops() {
    // Adversarial C# infinite-loop inputs (`TextFontLoad.cs:78-94`)!
    assert_eq!(text_next_pow2(-1), 1);
    assert_eq!(text_next_pow2(i32::MIN), 1);
    assert_eq!(text_next_pow2(0), 1);
    assert_eq!(text_next_pow2(1), 1);
    assert_eq!(text_next_pow2(2), 2);
    assert_eq!(text_next_pow2(3), 4);
    assert_eq!(text_next_pow2(1024), 1024);
    assert_eq!(text_next_pow2(1025), 2048);
    assert_eq!(text_next_pow2(i32::MAX), TEXT_MAX_POW2_I32);

    assert_eq!(text_crop_width(256, -1), 1); // C# looped forever!
    assert_eq!(text_crop_width(0, 10), 0);
    assert_eq!(text_crop_width(-64, 10), 0);
    assert_eq!(text_crop_width(256, 200), 256);
    assert_eq!(text_crop_width(256, 100), 128);
    assert_eq!(text_crop_width(256, 0), 1);

    // Atlas sizing guards
    assert_eq!(text_fit_atlas_size(f32::NAN, 256, 4096).ok, 0);
    assert_eq!(text_fit_atlas_size(-12.0, 256, 4096).ok, 0);
    assert_eq!(text_fit_atlas_size(16.0, 0, 4096).ok, 0);
    let sz = text_fit_atlas_size(16.0, 256, 512);
    assert_eq!(sz.ok, 1);
    assert!(sz.width <= 512 && sz.height >= 16);
}

#[test]
fn text_font_parse_remap_glyph_and_enhance() {
    assert_eq!(text_ttf_slot_source(0), 124);
    assert_eq!(text_ttf_slot_source(65), 65);

    let p = text_parse_font_name(b"ttf fnt_high_es 14");
    assert_eq!(p.is_ttf, 1);
    assert_eq!(
        &b"ttf fnt_high_es 14"[p.resref_start..p.resref_start + p.resref_len],
        b"fnt_high_es"
    );
    assert_eq!(p.point_size, 14);

    let long_len = text_parse_font_name(b"ttf aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa 14");
    assert_eq!(long_len.is_ttf, 1);
    assert_eq!(long_len.resref_len, TEXT_FONT_RESREF_MAX); // truncated to 31 per ParseTTFTokens

    assert_eq!(text_remap_font_name(b"ttf fnt_high 14", false), FONT_REMAP_KEEP_TTF);
    assert_eq!(text_remap_font_name(b"fnt_galahad14", false), FONT_REMAP_GALAHAD);
    assert_eq!(text_remap_font_name(b"fnt_floaty_smal", true), FONT_REMAP_DIALOG_LARGE);
    assert_eq!(text_remap_font_name(b"fnt_floaty_smal", false), FONT_REMAP_DEFAULT);

    // GlyphCoords div-by-zero guard
    assert_eq!(
        text_glyph_coords(0, 0, 10, 10, 0.0, 0.0, 8.0, 10.0, 0, 256, 12, 16.0).ok,
        0
    );
    let g = text_glyph_coords(10, 4, 20, 18, 1.0, 2.0, 9.0, 14.0, 256, 128, 12, 16.0);
    assert_eq!(g.ok, 1);
    assert!((g.ul_u - 9.5 / 256.0).abs() < 1e-6);

    // GlyphTrim & Enhance bounds
    let trim = text_glyph_trim(10, 20, 128, 0.0, 1.0);
    assert!(trim.top_texels >= 0.0 && trim.bot_texels >= 0.0);

    let src = [0u8, 255, 0, 255, 255, 255, 0, 255, 0];
    let ep = text_enhance_pixel(&src, 3, 4, 1.0, 0.0, 1.0);
    assert_eq!(ep.ok, 1);
    assert_eq!(ep.alpha, 255);
    assert_eq!(text_enhance_pixel(&src, 0, 0, 1.0, 0.0, 1.0).ok, 0);
    assert_eq!(text_enhance_pixel(&src, 3, 99, 1.0, 0.0, 1.0).ok, 0);
}

#[test]
fn text_markup_fixes_non_lt_and_quads_overflow() {
    // Adversarial C# `TextMarkup.cs:33-52`: non-'<' byte or OOB must NOT match!
    assert_eq!(text_markup_classify_token(b"/c>", 0), 0);
    assert_eq!(text_markup_classify_token(b"cRGB>", 0), 0);
    assert_eq!(text_markup_classify_token(b"<c\xFF\x80\x00>", 0), 0); // NUL byte inside RGB
    assert_eq!(text_markup_classify_token(b"<c\xFF\x80\x01>", 0), 6);
    assert_eq!(text_markup_classify_token(b"</c>", 0), 4);
    assert_eq!(text_markup_classify_token(b"<c\xFF\x80", 0), 0); // unclosed

    let mut ring = TextMarkupRing::default();
    let s1 = text_markup_step(&mut ring, b"<c\xFF\x01\x02>hi</c>", 0, [1.0, 1.0, 1.0, 1.0]);
    assert_eq!(s1.consumed, 6);
    assert_eq!(ring.index, 1);
    assert!((s1.r - 1.0).abs() < 1e-6);

    let s2 = text_markup_step(&mut ring, b"<c\xFF\x01\x02>hi</c>", 8, [s1.r, s1.g, s1.b, s1.a]);
    assert_eq!(s2.consumed, 4);
    assert_eq!(ring.index, 0);
    assert_eq!([s2.r, s2.g, s2.b, s2.a], [1.0, 1.0, 1.0, 1.0]);

    // TextQuads overflow guard (`TextQuads.cs:66`)
    assert_eq!(text_quads_alloc_plan(-1).ok, 0);
    assert_eq!(text_quads_alloc_plan(i32::MAX).ok, 0);
    let q = text_quads_alloc_plan(100);
    assert_eq!(q.ok, 1);
    assert_eq!(q.quad_floats, 100 * TEXT_FLOATS_PER_GLYPH);
    assert_eq!(q.run_cap, 108);

    let mut id_mvp = [0.0f32; 16];
    id_mvp[0] = 1.0;
    id_mvp[5] = 1.0;
    id_mvp[10] = 1.0;
    id_mvp[15] = 1.0;
    assert_eq!(text_quads_snap_ortho(&id_mvp, 800, 600).snapped, 1);
    assert_eq!(text_quads_snap_ortho(&id_mvp, 0, 600).snapped, 0);
}

// ===========================================================================
// 4. DebugStringService / DrawFunnelService / MovieService Pure Core Tests
// ===========================================================================

#[test]
fn debug_string_grid_clamp_fixes_overflow_and_nan() {
    // Adversarial C# `DebugStringService.cs:143-144` signed `i32` overflow!
    let (c1, r1) = debug_clamp_grid_cell(i32::MAX, i32::MAX, 20, 80, 40);
    assert!(c1 >= 0 && c1 < 80);
    assert!(r1 >= 0 && r1 < 40);
    assert_eq!(c1, 60); // 80 - 20
    assert_eq!(r1, 39);

    let (c2, r2) = debug_clamp_grid_cell(i32::MIN, i32::MIN, 20, 80, 40);
    assert_eq!(c2, 0);
    assert_eq!(r2, 0);

    // Negative col right-justifies: cols + (-1) - len + 1 = cols - len
    let (c3, r3) = debug_clamp_grid_cell(-1, -1, 10, 80, 40);
    assert_eq!(c3, 70);
    assert_eq!(r3, 39);

    // Viewport / gui guards
    assert_eq!(debug_place(0, 0, 5, 299.0, 200.0, 1.0).ok, 0);
    assert_eq!(debug_place(0, 0, 5, 800.0, 600.0, 0.0).ok, 0);
    assert_eq!(debug_place(0, 0, 5, 800.0, 600.0, -1.0).ok, 0);
    assert_eq!(debug_place(0, 0, 5, f32::NAN, 600.0, 1.0).ok, 0);

    let ok = debug_place(0, 0, 5, 800.0, 600.0, 1.0);
    assert_eq!(ok.ok, 1);
    assert_eq!(ok.clamped_col, 0);
    assert_eq!(ok.clamped_row, 0);
    assert!((ok.cell_h - 14.0).abs() < 1e-6);

    // FacePx & alpha NaN guards
    assert_eq!(debug_face_px(f32::NAN, 64.0), DEBUG_FACE_MIN_PX);
    assert_eq!(debug_face_px(0.0, 64.0), DEBUG_FACE_MIN_PX);
    assert_eq!(debug_face_px(2.0, 64.0), 28.0);
    assert_eq!(debug_face_px(10.0, 64.0), 64.0);
    assert_eq!(debug_clamp_alpha(f32::NAN), 0.0);
    assert_eq!(debug_clamp_alpha(-0.5), 0.0);
    assert_eq!(debug_clamp_alpha(1.5), 1.0);
    assert_eq!(debug_sanitize_channel(f32::NAN), 0.0);

    // Truncation invariant Full >= Len & ring admission
    let long = [b'A'; 300];
    let (len, full) = debug_slice_text_len(&long);
    assert_eq!(len, DEBUG_MAX_BYTES);
    assert_eq!(full, 300);
    assert!(full >= len);

    assert_eq!(debug_ring_admission(0, 0), DEBUG_CAP_EMPTY);
    assert_eq!(debug_ring_admission(0, 5), DEBUG_CAP_ACCEPTED);
    assert_eq!(debug_ring_admission(DEBUG_MAX_STRINGS - 1, 5), DEBUG_CAP_ACCEPTED);
    assert_eq!(debug_ring_admission(DEBUG_MAX_STRINGS, 5), DEBUG_CAP_OVERFLOW);

    // Dirty-diff comparison
    let p = DebugPostRecord {
        col: 1,
        row: 2,
        len: 5,
        full: 5,
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };
    let mut txt = alloc::vec![0u8; DEBUG_MAX_BYTES];
    txt[..5].copy_from_slice(b"hello");
    assert!(debug_layer_unchanged(1, 1, &[p], &[p], &txt, &txt));
    let mut txt2 = txt.clone();
    txt2[0] = b'X';
    assert!(!debug_layer_unchanged(1, 1, &[p], &[p], &txt, &txt2));
}

#[test]
fn draw_funnel_mode_and_boot_verdict() {
    assert_eq!(draw_funnel_parse_mode(b"batch"), DRAW_MODE_BATCH);
    assert_eq!(draw_funnel_parse_mode(b"stats"), DRAW_MODE_STATS);
    assert_eq!(draw_funnel_parse_mode(b"off"), DRAW_MODE_NONE);
    assert_eq!(draw_funnel_parse_mode(b""), DRAW_MODE_NONE);

    let v_dis = draw_funnel_boot_verdict(false, DRAW_MODE_BATCH, true);
    assert_eq!(v_dis.armed, 0);
    assert_eq!(v_dis.reason, DRAW_VERDICT_ALLOY_DISABLED);

    let v_stats = draw_funnel_boot_verdict(true, DRAW_MODE_STATS, true);
    assert_eq!(v_stats.armed, 0);
    assert_eq!(v_stats.reason, DRAW_VERDICT_MODE_NOT_BATCH);

    let v_syms = draw_funnel_boot_verdict(true, DRAW_MODE_BATCH, false);
    assert_eq!(v_syms.armed, 0);
    assert_eq!(v_syms.reason, DRAW_VERDICT_SYMBOLS_MISSING);

    let v_ok = draw_funnel_boot_verdict(true, DRAW_MODE_BATCH, true);
    assert_eq!(v_ok.armed, 1);
    assert_eq!(v_ok.reason, DRAW_VERDICT_ARMED);
}

#[test]
fn movie_plate_fit_fixes_div_by_zero_and_on_screen_saturates() {
    // Adversarial C# `MovieService.cs:26-31` div-by-zero / NaN / negative extents!
    for &(fw, fh, sw, sh) in &[
        (0, 480, 1920, 1080),
        (640, 0, 1920, 1080),
        (640, 480, 0, 1080),
        (640, 480, 1920, 0),
        (-640, 480, 1920, 1080),
        (640, -480, 1920, 1080),
        (0, 0, 0, 0),
    ] {
        let f = movie_plate_fit(fw, fh, sw, sh);
        assert_eq!(f.valid, 0, "expected invalid for ({fw},{fh},{sw},{sh})");
        assert_eq!(f.sx, 0.0);
        assert_eq!(f.sy, 0.0);
    }

    // 4:3 movie (640x480) on 16:9 screen (1920x1080): pillarboxed -> sy == 1, sx == 0.75
    let pillar = movie_plate_fit(640, 480, 1920, 1080);
    assert_eq!(pillar.valid, 1);
    assert!((pillar.sx - 0.75).abs() < 1e-6);
    assert_eq!(pillar.sy, 1.0);

    // Ultrawide movie (2560x1080) on 16:9 screen (1920x1080): letterboxed -> sx == 1, sy == 0.75
    let letter = movie_plate_fit(2560, 1080, 1920, 1080);
    assert_eq!(letter.valid, 1);
    assert_eq!(letter.sx, 1.0);
    assert!((letter.sy - 0.75).abs() < 1e-6);

    // Exact match -> (1, 1)
    let exact = movie_plate_fit(1920, 1080, 1920, 1080);
    assert_eq!(exact.valid, 1);
    assert_eq!(exact.sx, 1.0);
    assert_eq!(exact.sy, 1.0);

    // OnScreen saturating idle counter
    assert!(movie_is_on_screen(0));
    assert!(movie_is_on_screen(1));
    assert!(!movie_is_on_screen(2));
    assert_eq!(movie_age_present(0), 1);
    assert_eq!(movie_age_present(1), 2);
    assert_eq!(movie_age_present(2), 2);
    assert_eq!(movie_age_present(u32::MAX), 2);

    // Draw decision matrix
    let d_skip = movie_draw_decision(false, false, true, 1920, 1080, 640, 480, 640, 480, true, true, true);
    assert_eq!(d_skip.action, MOVIE_DECISION_SKIP);

    let d_vk = movie_draw_decision(true, false, true, 1920, 1080, 640, 480, 640, 480, true, true, false);
    assert_eq!(d_vk.action, MOVIE_DECISION_DRAW_ALLOY);
    assert_eq!(d_vk.warn_knob_ignored, 1);

    let d_fb = movie_draw_decision(true, false, true, 1920, 1080, 640, 480, 640, 480, false, true, false);
    assert_eq!(d_fb.action, MOVIE_DECISION_FALLBACK_ENGINE);

    let d_bad = movie_draw_decision(true, false, true, 1920, 1080, 640, 480, 320, 480, true, true, true);
    assert_eq!(d_bad.action, MOVIE_DECISION_STAND_BAD_DIMS);

    let d_noscr = movie_draw_decision(true, false, true, 0, 0, 640, 480, 640, 480, true, true, true);
    assert_eq!(d_noscr.action, MOVIE_DECISION_NOT_YET_NO_SCREEN);
}
