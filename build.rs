use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }

    let sizes: &[u32] = &[16, 24, 32, 48, 64, 256];
    let mut png_frames: Vec<(u32, Vec<u8>)> = Vec::with_capacity(sizes.len());
    for &sz in sizes {
        let ss = if sz <= 64 { 4 } else { 2 };
        let rgba = render_rusthub_logo_rgba(sz, ss);
        let png = encode_png_rgba(sz, sz, &rgba);
        png_frames.push((sz, png));
    }

    // Write standalone assets/rusthub.ico for repo & Windows Explorer/shortcut reference
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let assets_dir = manifest_dir.join("assets");
    let _ = fs::create_dir_all(&assets_dir);
    let ico_bytes = build_ico_file(&png_frames);
    let ico_path = assets_dir.join("rusthub.ico");
    let need_write_ico = fs::read(&ico_path).map(|old| old != ico_bytes).unwrap_or(true);
    if need_write_ico {
        let _ = fs::write(&ico_path, &ico_bytes);
    }

    // Build native Windows x64 COFF .rsrc object (RT_ICON + RT_GROUP_ICON ID=1) with zero external rc.exe/windres dependency
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let obj_path = out_dir.join("rusthub_icon.o");
    let coff_bytes = build_coff_icon_rsrc_x64(&png_frames);
    fs::write(&obj_path, &coff_bytes).expect("failed to write rusthub_icon.o");

    println!("cargo:rustc-link-arg-bin=RustHub={}", obj_path.display());
}

fn sdf_round_rect(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - (hw - r);
    let qy = (py - cy).abs() - (hh - r);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

fn blend_over(dst: &mut [f32; 4], src: [f32; 4]) {
    let sa = src[3].clamp(0.0, 1.0);
    let da = dst[3].clamp(0.0, 1.0);
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 1e-6 {
        *dst = [0.0; 4];
        return;
    }
    for i in 0..3 {
        dst[i] = (src[i] * sa + dst[i] * da * (1.0 - sa)) / out_a;
    }
    dst[3] = out_a;
}

/// Renders the RustHub multi-res logo in normalized [0..1] space with supersampled AA:
/// Dark obsidian squircle with hairline rim + crisp 2x2 hub emblem (3 alabaster/slate tiles + glowing Rust-ember accent tile).
fn sample_logo_pixel(u: f32, v: f32) -> [f32; 4] {
    let mut col = [0.0f32; 4];

    // 1. Outer rounded squircle container
    let d_bg = sdf_round_rect(u, v, 0.5, 0.5, 0.46, 0.46, 0.21);
    if d_bg < 0.0 {
        // Subtle carbon vertical gradient (#22242E -> #111218)
        let t = ((v - 0.04) / 0.92).clamp(0.0, 1.0);
        let mut r = 34.0 * (1.0 - t) + 17.0 * t;
        let mut g = 36.0 * (1.0 - t) + 18.0 * t;
        let mut b = 46.0 * (1.0 - t) + 24.0 * t;

        // Subtle warm ambient glow behind top-right Rust-ember tile
        let glow_d = (u - 0.645).hypot(v - 0.355);
        let glow = (1.0 - (glow_d / 0.42).clamp(0.0, 1.0)).powf(2.2) * 0.22;
        r += 249.0 * glow;
        g += 115.0 * glow;
        b += 22.0 * glow;

        // Crisp inner hairline bevel along outer squircle rim
        if d_bg > -0.028 {
            let rim = 1.0 - ((-d_bg) / 0.028).clamp(0.0, 1.0);
            let hi = if v < 0.5 { 1.0 - v } else { 0.35 };
            let rim_str = rim * (0.30 + 0.35 * hi);
            r = r * (1.0 - rim_str) + 110.0 * rim_str;
            g = g * (1.0 - rim_str) + 116.0 * rim_str;
            b = b * (1.0 - rim_str) + 140.0 * rim_str;
        }

        col = [
            (r / 255.0).clamp(0.0, 1.0),
            (g / 255.0).clamp(0.0, 1.0),
            (b / 255.0).clamp(0.0, 1.0),
            1.0,
        ];
    } else {
        return col;
    }

    // 2. 2x2 Hub Emblem geometry
    let tile_h = 0.132; // half-width of each tile -> 0.264 width
    let c0 = 0.342;
    let c1 = 0.658;
    let tr = 0.062;

    // Top-Left: bright alabaster rounded square
    if sdf_round_rect(u, v, c0, c0, tile_h, tile_h, tr) < 0.0 {
        let s = ((v - (c0 - tile_h)) / (2.0 * tile_h)).clamp(0.0, 1.0);
        let c = 0.96 - 0.07 * s;
        blend_over(&mut col, [c, c, (c + 0.015).min(1.0), 1.0]);
    }

    // Bottom-Left: bright alabaster rounded square
    if sdf_round_rect(u, v, c0, c1, tile_h, tile_h, tr) < 0.0 {
        let s = ((v - (c1 - tile_h)) / (2.0 * tile_h)).clamp(0.0, 1.0);
        let c = 0.91 - 0.08 * s;
        blend_over(&mut col, [c, c, (c + 0.02).min(1.0), 1.0]);
    }

    // Top-Right: signature Rust Ember vibrant orange-amber gradient tile
    let d_tr = sdf_round_rect(u, v, c1, c0, tile_h, tile_h, tr);
    if d_tr < 0.0 {
        let gx = ((u - (c1 - tile_h)) / (2.0 * tile_h)).clamp(0.0, 1.0);
        let gy = ((v - (c0 - tile_h)) / (2.0 * tile_h)).clamp(0.0, 1.0);
        let k = (gx * 0.45 + gy * 0.55).clamp(0.0, 1.0);
        // #FF9B42 -> #EA580C
        let r = (255.0 * (1.0 - k) + 234.0 * k) / 255.0;
        let g = (155.0 * (1.0 - k) + 88.0 * k) / 255.0;
        let b = (66.0 * (1.0 - k) + 12.0 * k) / 255.0;
        blend_over(&mut col, [r, g, b, 1.0]);
    }

    // Bottom-Right: sleek hollow dock slot tile (symbolizes docking apps into the Hub)
    let d_br = sdf_round_rect(u, v, c1, c1, tile_h, tile_h, tr);
    if d_br < 0.0 {
        if d_br > -0.044 {
            // Crisp metallic ring (#A8ADB8)
            blend_over(&mut col, [0.68, 0.70, 0.76, 1.0]);
        } else {
            // Subtle recessed dark well inside
            blend_over(&mut col, [0.15, 0.16, 0.21, 0.90]);
        }
    }

    col
}

fn render_rusthub_logo_rgba(size: u32, ss: u32) -> Vec<u8> {
    let mut out = vec![0u8; (size * size * 4) as usize];
    let inv_s = 1.0 / (size as f32);
    let inv_ss = 1.0 / (ss as f32);
    let samples = (ss * ss) as f32;

    for y in 0..size {
        for x in 0..size {
            let mut acc_r = 0.0f32;
            let mut acc_g = 0.0f32;
            let mut acc_b = 0.0f32;
            let mut acc_a = 0.0f32;
            for sy in 0..ss {
                for sx in 0..ss {
                    let u = (x as f32 + (sx as f32 + 0.5) * inv_ss) * inv_s;
                    let v = (y as f32 + (sy as f32 + 0.5) * inv_ss) * inv_s;
                    let c = sample_logo_pixel(u, v);
                    acc_r += c[0] * c[3];
                    acc_g += c[1] * c[3];
                    acc_b += c[2] * c[3];
                    acc_a += c[3];
                }
            }
            let a = (acc_a / samples).clamp(0.0, 1.0);
            let idx = ((y * size + x) * 4) as usize;
            if a > 1e-5 {
                let r = (acc_r / acc_a).clamp(0.0, 1.0);
                let g = (acc_g / acc_a).clamp(0.0, 1.0);
                let b = (acc_b / acc_a).clamp(0.0, 1.0);
                out[idx] = (r * 255.0).round() as u8;
                out[idx + 1] = (g * 255.0).round() as u8;
                out[idx + 2] = (b * 255.0).round() as u8;
                out[idx + 3] = (a * 255.0).round() as u8;
            }
        }
    }
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in data {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn push_png_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn encode_png_rgba(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgba.len() + 128);
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.push(8); // bit depth
    ihdr.push(6); // RGBA
    ihdr.push(0); // deflate
    ihdr.push(0); // filter
    ihdr.push(0); // no interlace
    push_png_chunk(&mut out, b"IHDR", &ihdr);

    // Raw scanlines with filter byte 0 (None)
    let row_len = (w * 4) as usize;
    let mut raw = Vec::with_capacity((row_len + 1) * (h as usize));
    for y in 0..h as usize {
        raw.push(0);
        raw.extend_from_slice(&rgba[y * row_len..(y + 1) * row_len]);
    }

    // Zlib stream using uncompressed stored deflate blocks (100% lossless, RFC 1950/1951 compliant)
    let mut z = Vec::with_capacity(raw.len() + 64);
    z.push(0x78); // CMF
    z.push(0x01); // FLG (check bits valid: 0x7801 % 31 == 0)
    let mut pos = 0usize;
    while pos < raw.len() {
        let take = (raw.len() - pos).min(65535);
        let is_last = pos + take >= raw.len();
        z.push(if is_last { 0x01 } else { 0x00 });
        let len16 = take as u16;
        z.extend_from_slice(&len16.to_le_bytes());
        z.extend_from_slice(&(!len16).to_le_bytes());
        z.extend_from_slice(&raw[pos..pos + take]);
        pos += take;
    }
    z.extend_from_slice(&adler32(&raw).to_be_bytes());
    push_png_chunk(&mut out, b"IDAT", &z);
    push_png_chunk(&mut out, b"IEND", &[]);
    out
}

fn build_ico_file(frames: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let n = frames.len() as u16;
    let mut out = Vec::new();
    // ICONDIR (6 bytes)
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // type = icon
    out.extend_from_slice(&n.to_le_bytes());

    let mut offset = 6u32 + (frames.len() as u32) * 16;
    for (sz, png) in frames {
        let dim = if *sz >= 256 { 0u8 } else { *sz as u8 };
        out.push(dim); // bWidth
        out.push(dim); // bHeight
        out.push(0); // bColorCount
        out.push(0); // bReserved
        out.extend_from_slice(&1u16.to_le_bytes()); // wPlanes
        out.extend_from_slice(&32u16.to_le_bytes()); // wBitCount
        out.extend_from_slice(&(png.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += png.len() as u32;
    }
    for (_, png) in frames {
        out.extend_from_slice(png);
    }
    out
}

fn build_grp_icon_dir(frames: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::with_capacity(6 + frames.len() * 14);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&(frames.len() as u16).to_le_bytes());
    for (idx, (sz, png)) in frames.iter().enumerate() {
        let dim = if *sz >= 256 { 0u8 } else { *sz as u8 };
        out.push(dim);
        out.push(dim);
        out.push(0);
        out.push(0);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(png.len() as u32).to_le_bytes());
        out.extend_from_slice(&((idx + 1) as u16).to_le_bytes()); // nID matches RT_ICON 1..=N
    }
    out
}

fn push_res_dir_header(buf: &mut Vec<u8>, id_entries: u16) {
    buf.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    buf.extend_from_slice(&0u32.to_le_bytes()); // TimeDateStamp
    buf.extend_from_slice(&0u16.to_le_bytes()); // MajorVersion
    buf.extend_from_slice(&0u16.to_le_bytes()); // MinorVersion
    buf.extend_from_slice(&0u16.to_le_bytes()); // NumberOfNamedEntries
    buf.extend_from_slice(&id_entries.to_le_bytes()); // NumberOfIdEntries
}

fn push_res_dir_entry(buf: &mut Vec<u8>, id: u32, offset_or_subdir: u32) {
    buf.extend_from_slice(&id.to_le_bytes());
    buf.extend_from_slice(&offset_or_subdir.to_le_bytes());
}

fn align4(buf: &mut Vec<u8>) {
    while buf.len() % 4 != 0 {
        buf.push(0);
    }
}

/// Emits a spec-compliant Windows x86-64 COFF `.o` containing a `.rsrc` section with:
/// - `RT_ICON` (3) IDs `1..=N`
/// - `RT_GROUP_ICON` (14) ID `1`
/// Works natively with both `ld.lld` (x86_64-pc-windows-gnu) and `link.exe` (x86_64-pc-windows-msvc).
fn build_coff_icon_rsrc_x64(frames: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let n = frames.len();
    let grp_blob = build_grp_icon_dir(frames);

    // Layout inside `.rsrc`:
    // 1. Root directory (16 + 2*8 = 32 bytes): RT_ICON (3), RT_GROUP_ICON (14)
    // 2. RT_ICON level-2 dir (16 + n*8 bytes)
    // 3. RT_GROUP_ICON level-2 dir (16 + 1*8 = 24 bytes)
    // 4. n + 1 level-3 (lang 0x0409) dirs (each 16 + 8 = 24 bytes)
    // 5. n + 1 IMAGE_RESOURCE_DATA_ENTRY structs (each 16 bytes)
    // 6. 4-byte-aligned raw blobs (n PNG frames + 1 GRPICONDIR)
    let root_off = 0u32;
    let icons_l2_off = root_off + 16 + 2 * 8;
    let group_l2_off = icons_l2_off + 16 + (n as u32) * 8;
    let l3_base_off = group_l2_off + 16 + 8;
    let total_leaves = n + 1;
    let data_entry_base_off = l3_base_off + (total_leaves as u32) * 24;
    let blobs_base_off = data_entry_base_off + (total_leaves as u32) * 16;

    let mut rsrc = Vec::with_capacity(blobs_base_off as usize + 300_000);

    // 1. Root dir
    push_res_dir_header(&mut rsrc, 2);
    push_res_dir_entry(&mut rsrc, 3, 0x8000_0000 | icons_l2_off); // RT_ICON
    push_res_dir_entry(&mut rsrc, 14, 0x8000_0000 | group_l2_off); // RT_GROUP_ICON

    // 2. RT_ICON L2 dir
    push_res_dir_header(&mut rsrc, n as u16);
    for i in 0..n {
        let l3_off = l3_base_off + (i as u32) * 24;
        push_res_dir_entry(&mut rsrc, (i + 1) as u32, 0x8000_0000 | l3_off);
    }

    // 3. RT_GROUP_ICON L2 dir
    push_res_dir_header(&mut rsrc, 1);
    let grp_l3_off = l3_base_off + (n as u32) * 24;
    push_res_dir_entry(&mut rsrc, 1, 0x8000_0000 | grp_l3_off);

    // 4. L3 lang dirs (0x0409 en-US)
    for leaf in 0..total_leaves {
        let de_off = data_entry_base_off + (leaf as u32) * 16;
        push_res_dir_header(&mut rsrc, 1);
        push_res_dir_entry(&mut rsrc, 0x0409, de_off);
    }

    // Precompute aligned blob offsets
    let mut cur_blob_off = blobs_base_off;
    let mut blob_spans: Vec<(u32, u32)> = Vec::with_capacity(total_leaves);
    for (_, png) in frames {
        let len = png.len() as u32;
        blob_spans.push((cur_blob_off, len));
        cur_blob_off = (cur_blob_off + len + 3) & !3;
    }
    blob_spans.push((cur_blob_off, grp_blob.len() as u32));

    // 5. IMAGE_RESOURCE_DATA_ENTRY records + relocations
    let mut reloc_vaddrs: Vec<u32> = Vec::with_capacity(total_leaves);
    for &(blob_off, blob_len) in &blob_spans {
        reloc_vaddrs.push(rsrc.len() as u32);
        rsrc.extend_from_slice(&blob_off.to_le_bytes()); // OffsetToData (RVA via ADDR32NB reloc)
        rsrc.extend_from_slice(&blob_len.to_le_bytes()); // Size
        rsrc.extend_from_slice(&0u32.to_le_bytes()); // CodePage
        rsrc.extend_from_slice(&0u32.to_le_bytes()); // Reserved
    }
    debug_assert_eq!(rsrc.len() as u32, blobs_base_off);

    // 6. Blobs
    for (_, png) in frames {
        rsrc.extend_from_slice(png);
        align4(&mut rsrc);
    }
    rsrc.extend_from_slice(&grp_blob);
    align4(&mut rsrc);

    // Assemble x86-64 COFF file
    let raw_data_ptr = 20u32 + 40u32; // COFF header + 1 section header
    let reloc_ptr = raw_data_ptr + rsrc.len() as u32;
    let symtab_ptr = reloc_ptr + (reloc_vaddrs.len() as u32) * 10;

    let mut coff = Vec::with_capacity(symtab_ptr as usize + 64);
    // IMAGE_FILE_HEADER (20 bytes)
    coff.extend_from_slice(&0x8664u16.to_le_bytes()); // IMAGE_FILE_MACHINE_AMD64
    coff.extend_from_slice(&1u16.to_le_bytes()); // NumberOfSections
    coff.extend_from_slice(&0u32.to_le_bytes()); // TimeDateStamp
    coff.extend_from_slice(&symtab_ptr.to_le_bytes()); // PointerToSymbolTable
    coff.extend_from_slice(&1u32.to_le_bytes()); // NumberOfSymbols
    coff.extend_from_slice(&0u16.to_le_bytes()); // SizeOfOptionalHeader
    coff.extend_from_slice(&0u16.to_le_bytes()); // Characteristics

    // IMAGE_SECTION_HEADER (40 bytes)
    coff.extend_from_slice(b".rsrc\0\0\0");
    coff.extend_from_slice(&0u32.to_le_bytes()); // VirtualSize
    coff.extend_from_slice(&0u32.to_le_bytes()); // VirtualAddress
    coff.extend_from_slice(&(rsrc.len() as u32).to_le_bytes()); // SizeOfRawData
    coff.extend_from_slice(&raw_data_ptr.to_le_bytes()); // PointerToRawData
    coff.extend_from_slice(&reloc_ptr.to_le_bytes()); // PointerToRelocations
    coff.extend_from_slice(&0u32.to_le_bytes()); // PointerToLinenumbers
    coff.extend_from_slice(&(reloc_vaddrs.len() as u16).to_le_bytes()); // NumberOfRelocations
    coff.extend_from_slice(&0u16.to_le_bytes()); // NumberOfLinenumbers
    coff.extend_from_slice(&0x4000_0040u32.to_le_bytes()); // INITIALIZED_DATA | MEM_READ

    // Section raw bytes
    coff.extend_from_slice(&rsrc);

    // IMAGE_RELOCATION entries (10 bytes each): IMAGE_REL_AMD64_ADDR32NB = 0x0003
    for vaddr in reloc_vaddrs {
        coff.extend_from_slice(&vaddr.to_le_bytes());
        coff.extend_from_slice(&0u32.to_le_bytes()); // SymbolTableIndex 0 (".rsrc")
        coff.extend_from_slice(&0x0003u16.to_le_bytes());
    }

    // IMAGE_SYMBOL (18 bytes) for `.rsrc` section base
    coff.extend_from_slice(b".rsrc\0\0\0");
    coff.extend_from_slice(&0u32.to_le_bytes()); // Value
    coff.extend_from_slice(&1i16.to_le_bytes()); // SectionNumber (1-based)
    coff.extend_from_slice(&0u16.to_le_bytes()); // Type
    coff.push(3); // IMAGE_SYM_CLASS_STATIC
    coff.push(0); // NumberOfAuxSymbols

    // Empty COFF string table (4-byte length = 4)
    coff.extend_from_slice(&4u32.to_le_bytes());
    coff
}
