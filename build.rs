use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=manifests/netprofile.manifest");
    println!("cargo:rerun-if-changed=manifests/netprofile-apply.manifest");
    println!("cargo:rerun-if-changed=assets/netprofile.ico");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os != "windows" || target_env != "msvc" {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let ui_manifest = manifest_dir.join("manifests").join("netprofile.manifest");
    let apply_manifest = manifest_dir
        .join("manifests")
        .join("netprofile-apply.manifest");

    println!("cargo:rustc-link-arg-bin=netprofile=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bin=netprofile=/MANIFESTUAC:NO");
    println!(
        "cargo:rustc-link-arg-bin=netprofile=/MANIFESTINPUT:{}",
        ui_manifest.display()
    );

    let ico_path = manifest_dir.join("assets").join("netprofile.ico");
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap_or_default());
    let res_path = out_dir.join("netprofile_icon.res");
    if let Err(e) = build_icon_res(&ico_path, &res_path) {
        panic!("アイコンリソース生成に失敗しました: {e}");
    }
    println!("cargo:rustc-link-arg-bin=netprofile={}", res_path.display());

    println!("cargo:rustc-link-arg-bin=netprofile-apply=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bin=netprofile-apply=/MANIFESTUAC:NO");
    println!(
        "cargo:rustc-link-arg-bin=netprofile-apply=/MANIFESTINPUT:{}",
        apply_manifest.display()
    );
}

/// 外部クレート・`rc.exe` なしで `.ico` から Win32 `.res`（`RT_ICON` + `RT_GROUP_ICON` ID=1）を生成する。
fn build_icon_res(ico_path: &Path, res_path: &Path) -> Result<(), String> {
    let ico = fs::read(ico_path).map_err(|e| format!("ICO 読込失敗: {e}"))?;
    if ico.len() < 6 {
        return Err("ICO ヘッダが短すぎます".to_string());
    }
    let reserved = u16::from_le_bytes([ico[0], ico[1]]);
    let ico_type = u16::from_le_bytes([ico[2], ico[3]]);
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    if reserved != 0 || ico_type != 1 || count == 0 {
        return Err("不正な ICO ヘッダです".to_string());
    }
    if ico.len() < 6 + count * 16 {
        return Err("ICO ディレクトリが途中で切れています".to_string());
    }

    let mut out = Vec::with_capacity(ico.len() + 256);
    // 1. 32 バイト標準空リソースヘッダ（Win32 .res 識別子）
    out.extend_from_slice(&[
        0x00, 0x00, 0x00, 0x00, // DataSize = 0
        0x20, 0x00, 0x00, 0x00, // HeaderSize = 32
        0xFF, 0xFF, 0x00, 0x00, // Type = 0
        0xFF, 0xFF, 0x00, 0x00, // Name = 0
        0x00, 0x00, 0x00, 0x00, // DataVersion
        0x00, 0x00, // MemoryFlags
        0x00, 0x00, // LanguageId
        0x00, 0x00, 0x00, 0x00, // Version
        0x00, 0x00, 0x00, 0x00, // Characteristics
    ]);

    // 2. 各イメージを RT_ICON (3) ID=1..=count として格納しつつ RT_GROUP_ICON データを構築
    let mut group_data = Vec::with_capacity(6 + count * 14);
    group_data.extend_from_slice(&0u16.to_le_bytes());
    group_data.extend_from_slice(&1u16.to_le_bytes());
    group_data.extend_from_slice(&(count as u16).to_le_bytes());

    for i in 0..count {
        let base = 6 + i * 16;
        let width = ico[base];
        let height = ico[base + 1];
        let color_count = ico[base + 2];
        let reserved_b = ico[base + 3];
        let planes = u16::from_le_bytes([ico[base + 4], ico[base + 5]]);
        let bit_count = u16::from_le_bytes([ico[base + 6], ico[base + 7]]);
        let bytes_in_res =
            u32::from_le_bytes([ico[base + 8], ico[base + 9], ico[base + 10], ico[base + 11]]);
        let img_offset = u32::from_le_bytes([
            ico[base + 12],
            ico[base + 13],
            ico[base + 14],
            ico[base + 15],
        ]) as usize;
        let img_end = img_offset
            .checked_add(bytes_in_res as usize)
            .ok_or_else(|| "ICO オフセットオーバーフロー".to_string())?;
        if img_end > ico.len() {
            return Err("ICO イメージデータが範囲外です".to_string());
        }
        let icon_id = (i + 1) as u16;
        append_res_entry(&mut out, 3, icon_id, &ico[img_offset..img_end]);

        group_data.push(width);
        group_data.push(height);
        group_data.push(color_count);
        group_data.push(reserved_b);
        group_data.extend_from_slice(&planes.to_le_bytes());
        group_data.extend_from_slice(&bit_count.to_le_bytes());
        group_data.extend_from_slice(&bytes_in_res.to_le_bytes());
        group_data.extend_from_slice(&icon_id.to_le_bytes());
    }

    // 3. RT_GROUP_ICON (14) ID=1
    append_res_entry(&mut out, 14, 1, &group_data);

    fs::write(res_path, &out).map_err(|e| format!("RES 書込失敗: {e}"))?;
    Ok(())
}

fn append_res_entry(out: &mut Vec<u8>, res_type: u16, res_id: u16, data: &[u8]) {
    let data_size = data.len() as u32;
    let header_size: u32 = 32;
    out.extend_from_slice(&data_size.to_le_bytes());
    out.extend_from_slice(&header_size.to_le_bytes());
    out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    out.extend_from_slice(&res_type.to_le_bytes());
    out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    out.extend_from_slice(&res_id.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // DataVersion
    out.extend_from_slice(&0x1030u16.to_le_bytes()); // MemoryFlags (MOVEABLE | PURE | DISCARDABLE)
    out.extend_from_slice(&0x0409u16.to_le_bytes()); // LanguageId
    out.extend_from_slice(&0u32.to_le_bytes()); // Version
    out.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    out.extend_from_slice(data);
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}
