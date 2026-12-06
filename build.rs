use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.lock");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }

    // Auto-copy WebView2Loader.dll from webview2-com-sys build output into target/<profile>/ so `cargo build --release` works out of the box!
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    copy_webview2_loader_to_target(&out_dir, &target_arch);

    let sizes: &[u32] = &[16, 24, 32, 48, 64, 256];
    let mut png_frames: Vec<(u32, Vec<u8>)> = Vec::with_capacity(sizes.len());
    for &sz in sizes {
        let ss = if sz <= 64 { 4 } else { 2 };
        let rgba = render_rusthub_logo_rgba(sz, ss);
        let png = encode_png_rgba(sz, sz, &rgba);
        png_frames.push((sz, png));
    }

    // Write standalone assets/rusthub.ico only if changed (ignore errors on read-only source trees)
    let ico_bytes = build_ico_file(&png_frames);
    if let Ok(manifest_dir) = env::var("CARGO_MANIFEST_DIR") {
        let assets_dir = PathBuf::from(manifest_dir).join("assets");
        let ico_path = assets_dir.join("rusthub.ico");
        let need_write_ico = fs::read(&ico_path).map(|old| old != ico_bytes).unwrap_or(true);
        if need_write_ico && fs::create_dir_all(&assets_dir).is_ok() {
            let _ = fs::write(&ico_path, &ico_bytes);
        }
    }

    // Build native Windows x86-64 COFF .rsrc object (RT_ICON + RT_GROUP_ICON ID=1 + RT_MANIFEST ID=1 Common Controls v6)
    if target_arch == "x86_64" {
        let obj_path = out_dir.join("rusthub_icon.o");
        let coff_bytes = build_coff_rsrc_x64(&png_frames, APP_MANIFEST_XML.as_bytes());
        fs::write(&obj_path, &coff_bytes).expect("failed to write rusthub_icon.o");
        println!("cargo:rustc-link-arg-bin=RustHub={}", obj_path.display());
    }
}

const APP_MANIFEST_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="6.0.0.0" processorArchitecture="*" name="RustHub.App" type="win32"/>
  <description>RustHub Native Application Hub</description>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
</assembly>
"#;

fn copy_webview2_loader_to_target(out_dir: &PathBuf, target_arch: &str) {
    let arch_dir = match target_arch {
        "x86_64" => "x64",
        "x86" => "x86",
        "aarch64" => "arm64",
        _ => return,
    };
    // Find `target/<profile>/build` ancestor across both classic Cargo (`build/crate-<hash>/out`)
    // and new Cargo 1.95+ (`build/crate/<hash>/out`) directory layouts!
    let Some(build_dir) = out_dir
        .ancestors()
        .find(|p| p.file_name().and_then(|s| s.to_str()) == Some("build"))
    else {
        return;
    };
    let Some(profile_dir) = build_dir.parent() else {
        return;
    };
    let dst = profile_dir.join("WebView2Loader.dll");
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(entries) = fs::read_dir(build_dir) {
        for ent in entries.flatten() {
            let name = ent.file_name().to_string_lossy().into_owned();
            if name == "webview2-com-sys" {
                if let Ok(subs) = fs::read_dir(ent.path()) {
                    for sub in subs.flatten() {
                        candidates.push(sub.path().join("out").join(arch_dir).join("WebView2Loader.dll"));
                    }
                }
            } else if name.starts_with("webview2-com-sys-") {
                candidates.push(ent.path().join("out").join(arch_dir).join("WebView2Loader.dll"));
            }
        }
    }
    for candidate in candidates {
        if candidate.is_file() {
            println!("cargo:rerun-if-changed={}", candidate.display());
            println!("cargo:rerun-if-changed={}", dst.display());
            let need_copy = match (fs::metadata(&candidate), fs::metadata(&dst)) {
                (Ok(a), Ok(b)) => a.len() != b.len(),
                _ => true,
            };
            if need_copy {
                let _ = fs::copy(&candidate, &dst);
            }
            return;
        }
    }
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

    // Sub-filtered scanlines (filter type 1 = Sub) compress flat/gradient icon regions ~10-15x smaller!
    let row_len = (w * 4) as usize;
    let mut raw = Vec::with_capacity((row_len + 1) * (h as usize));
    for y in 0..h as usize {
        raw.push(1); // PNG Sub filter (bpp = 4)
        let row = &rgba[y * row_len..(y + 1) * row_len];
        for i in 0..row_len {
            let left = if i >= 4 { row[i - 4] } else { 0 };
            raw.push(row[i].wrapping_sub(left));
        }
    }

    // RFC 1950/1951 compliant fixed-Huffman LZ77 zlib stream (shrinks 296 KB stored ICO down to ~20-35 KB!)
    let mut z = Vec::with_capacity(raw.len() / 4 + 64);
    z.push(0x78); // CMF
    z.push(0x01); // FLG (0x7801 % 31 == 0)
    deflate_fixed_lz77(&raw, &mut z);
    z.extend_from_slice(&adler32(&raw).to_be_bytes());
    push_png_chunk(&mut out, b"IDAT", &z);
    push_png_chunk(&mut out, b"IEND", &[]);
    out
}

struct BitWriter<'a> {
    out: &'a mut Vec<u8>,
    acc: u32,
    bits: u8,
}

impl<'a> BitWriter<'a> {
    fn write_bits(&mut self, val: u32, count: u8) {
        self.acc |= val << self.bits;
        self.bits += count;
        while self.bits >= 8 {
            self.out.push((self.acc & 0xFF) as u8);
            self.acc >>= 8;
            self.bits -= 8;
        }
    }

    fn write_huff(&mut self, code: u16, len: u8) {
        // Huffman codes are transmitted MSB-first inside the LSB-first DEFLATE bitstream
        let mut rev = 0u32;
        for i in 0..len {
            if ((code >> (len - 1 - i)) & 1) != 0 {
                rev |= 1u32 << i;
            }
        }
        self.write_bits(rev, len);
    }

    fn write_litlen(&mut self, sym: u16) {
        if sym <= 143 {
            self.write_huff(0b0011_0000 + sym, 8);
        } else if sym <= 255 {
            self.write_huff(0b1_1001_0000 + (sym - 144), 9);
        } else if sym <= 279 {
            self.write_huff(sym - 256, 7);
        } else {
            self.write_huff(0b1100_0000 + (sym - 280), 8);
        }
    }

    fn flush(&mut self) {
        if self.bits > 0 {
            self.out.push((self.acc & 0xFF) as u8);
            self.acc = 0;
            self.bits = 0;
        }
    }
}

fn deflate_fixed_lz77(data: &[u8], out: &mut Vec<u8>) {
    const LEN_BASE: [u16; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const LEN_EXTRA: [u8; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DIST_BASE: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DIST_EXTRA: [u8; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
        13, 13,
    ];

    let mut bw = BitWriter { out, acc: 0, bits: 0 };
    // BFINAL=1, BTYPE=01 (fixed Huffman) -> 3 bits: 1, 1, 0 = 0b011
    bw.write_bits(0b011, 3);

    let mut head = vec![u32::MAX; 16384];
    let mut prev = vec![u32::MAX; data.len()];
    let hash3 = |p: usize| -> usize {
        (((data[p] as usize) << 10) ^ ((data[p + 1] as usize) << 5) ^ (data[p + 2] as usize))
            & 0x3FFF
    };

    let mut pos = 0usize;
    while pos < data.len() {
        let mut best_len = 0usize;
        let mut best_dist = 0usize;
        if pos + 3 <= data.len() {
            let h = hash3(pos);
            let mut cur = head[h];
            prev[pos] = cur;
            head[h] = pos as u32;
            let mut steps = 0usize;
            while cur != u32::MAX && steps < 48 {
                let c = cur as usize;
                let dist = pos - c;
                if dist > 32768 {
                    break;
                }
                let max_l = (data.len() - pos).min(258);
                if data[c + best_len.min(max_l - 1)] == data[pos + best_len.min(max_l - 1)] {
                    let mut l = 0usize;
                    while l < max_l && data[c + l] == data[pos + l] {
                        l += 1;
                    }
                    if l >= 3 && l > best_len {
                        best_len = l;
                        best_dist = dist;
                        if l >= 128 {
                            break;
                        }
                    }
                }
                cur = prev[c];
                steps += 1;
            }
        }
        if best_len >= 3 {
            let l16 = best_len as u16;
            let mut li = 28usize;
            for i in 0..29 {
                let next_base = if i + 1 < 29 { LEN_BASE[i + 1] } else { 259 };
                if l16 >= LEN_BASE[i] && l16 < next_base {
                    li = i;
                    break;
                }
            }
            bw.write_litlen(257 + li as u16);
            if LEN_EXTRA[li] > 0 {
                bw.write_bits((l16 - LEN_BASE[li]) as u32, LEN_EXTRA[li]);
            }
            let d16 = best_dist as u16;
            let mut di = 29usize;
            for i in 0..30 {
                let next_base = if i + 1 < 30 { DIST_BASE[i + 1] } else { 32769 };
                if d16 >= DIST_BASE[i] && d16 < next_base {
                    di = i;
                    break;
                }
            }
            bw.write_huff(di as u16, 5);
            if DIST_EXTRA[di] > 0 {
                bw.write_bits((d16 - DIST_BASE[di]) as u32, DIST_EXTRA[di]);
            }
            // Insert intermediate positions into hash chain for stronger compression
            let end = (pos + best_len).min(data.len());
            for k in (pos + 1)..end {
                if k + 3 <= data.len() {
                    let h = hash3(k);
                    prev[k] = head[h];
                    head[h] = k as u32;
                }
            }
            pos = end;
        } else {
            bw.write_litlen(data[pos] as u16);
            pos += 1;
        }
    }
    bw.write_litlen(256); // End of block
    bw.flush();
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
/// - `RT_MANIFEST` (24) ID `1` (Common Controls v6 for modern Win11 dialogs)
/// Works natively with both `ld.lld` (x86_64-pc-windows-gnu) and `link.exe` (x86_64-pc-windows-msvc).
fn build_coff_rsrc_x64(frames: &[(u32, Vec<u8>)], manifest_xml: &[u8]) -> Vec<u8> {
    let n = frames.len();
    let grp_blob = build_grp_icon_dir(frames);

    // Layout inside `.rsrc`:
    // 1. Root directory (16 + 3*8 = 40 bytes): RT_ICON (3), RT_GROUP_ICON (14), RT_MANIFEST (24)
    // 2. RT_ICON level-2 dir (16 + n*8 bytes)
    // 3. RT_GROUP_ICON level-2 dir (16 + 1*8 = 24 bytes)
    // 4. RT_MANIFEST level-2 dir (16 + 1*8 = 24 bytes)
    // 5. n + 2 level-3 (lang 0x0409) dirs (each 16 + 8 = 24 bytes)
    // 6. n + 2 IMAGE_RESOURCE_DATA_ENTRY structs (each 16 bytes)
    // 7. 4-byte-aligned raw blobs (n PNG frames + 1 GRPICONDIR + 1 manifest XML)
    let root_off = 0u32;
    let icons_l2_off = root_off + 16 + 3 * 8;
    let group_l2_off = icons_l2_off + 16 + (n as u32) * 8;
    let manifest_l2_off = group_l2_off + 16 + 8;
    let l3_base_off = manifest_l2_off + 16 + 8;
    let total_leaves = n + 2;
    let data_entry_base_off = l3_base_off + (total_leaves as u32) * 24;
    let blobs_base_off = data_entry_base_off + (total_leaves as u32) * 16;

    let mut rsrc = Vec::with_capacity(blobs_base_off as usize + 64_000);

    // 1. Root dir (IDs strictly ascending: 3, 14, 24)
    push_res_dir_header(&mut rsrc, 3);
    push_res_dir_entry(&mut rsrc, 3, 0x8000_0000 | icons_l2_off); // RT_ICON
    push_res_dir_entry(&mut rsrc, 14, 0x8000_0000 | group_l2_off); // RT_GROUP_ICON
    push_res_dir_entry(&mut rsrc, 24, 0x8000_0000 | manifest_l2_off); // RT_MANIFEST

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

    // 4. RT_MANIFEST L2 dir (CREATEPROCESS_MANIFEST_RESOURCE_ID = 1)
    push_res_dir_header(&mut rsrc, 1);
    let man_l3_off = l3_base_off + ((n + 1) as u32) * 24;
    push_res_dir_entry(&mut rsrc, 1, 0x8000_0000 | man_l3_off);

    // 5. L3 lang dirs (0x0409 en-US)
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
    cur_blob_off = (cur_blob_off + grp_blob.len() as u32 + 3) & !3;
    blob_spans.push((cur_blob_off, manifest_xml.len() as u32));

    // 6. IMAGE_RESOURCE_DATA_ENTRY records + relocations
    let mut reloc_vaddrs: Vec<u32> = Vec::with_capacity(total_leaves);
    for &(blob_off, blob_len) in &blob_spans {
        reloc_vaddrs.push(rsrc.len() as u32);
        rsrc.extend_from_slice(&blob_off.to_le_bytes()); // OffsetToData (RVA via ADDR32NB reloc)
        rsrc.extend_from_slice(&blob_len.to_le_bytes()); // Size
        rsrc.extend_from_slice(&0u32.to_le_bytes()); // CodePage
        rsrc.extend_from_slice(&0u32.to_le_bytes()); // Reserved
    }
    debug_assert_eq!(rsrc.len() as u32, blobs_base_off);

    // 7. Blobs
    for (_, png) in frames {
        rsrc.extend_from_slice(png);
        align4(&mut rsrc);
    }
    rsrc.extend_from_slice(&grp_blob);
    align4(&mut rsrc);
    rsrc.extend_from_slice(manifest_xml);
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
