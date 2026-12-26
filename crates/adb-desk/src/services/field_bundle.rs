// 现场包（Bugreport）ZIP 写入工具（D-069）。
//
// 零新增运行时依赖：仅用标准库按 ZIP 规范写入 STORED（不压缩）条目。
// 现场包内容以文本/PNG 为主，不压缩换取实现简洁、跨平台稳定且可被
// Windows 资源管理器 / macOS 归档实用工具 / unzip 正常解压。

use std::io::Write;
use std::path::Path;

/// 标准 IEEE CRC-32（ZIP 条目校验和）。
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// 写入单个条目的本地文件头 + 数据（不压缩），返回 (CRC, 数据长度)。
fn write_entry<W: Write>(
    out: &mut W,
    name: &str,
    data: &[u8],
) -> Result<(), String> {
    if name.is_empty() || name.len() > u16::MAX as usize || data.len() > u32::MAX as usize {
        return Err("现场包条目名称或大小超出 ZIP 限制".to_string());
    }
    let crc = crc32(data);
    let name_bytes = name.as_bytes();
    let flags: u16 = 0x0800; // UTF-8 文件名
    out.write_all(&0x0403_4b50u32.to_le_bytes())
        .map_err(|e| e.to_string())?;
    out.write_all(&20u16.to_le_bytes()).map_err(|e| e.to_string())?; // version needed
    out.write_all(&flags.to_le_bytes()).map_err(|e| e.to_string())?;
    out.write_all(&0u16.to_le_bytes()).map_err(|e| e.to_string())?; // STORED
    out.write_all(&0u16.to_le_bytes()).map_err(|e| e.to_string())?; // mod time
    out.write_all(&0u16.to_le_bytes()).map_err(|e| e.to_string())?; // mod date
    out.write_all(&crc.to_le_bytes()).map_err(|e| e.to_string())?;
    out.write_all(&(data.len() as u32).to_le_bytes())
        .map_err(|e| e.to_string())?;
    out.write_all(&(data.len() as u32).to_le_bytes())
        .map_err(|e| e.to_string())?;
    out.write_all(&(name_bytes.len() as u16).to_le_bytes())
        .map_err(|e| e.to_string())?;
    out.write_all(&0u16.to_le_bytes()).map_err(|e| e.to_string())?; // extra len
    out.write_all(name_bytes).map_err(|e| e.to_string())?;
    out.write_all(data).map_err(|e| e.to_string())?;
    Ok(())
}

/// 生成 STORED ZIP 字节流（文件顺序保持入参顺序）。
pub fn build_zip_stored(files: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    if files.len() > u16::MAX as usize {
        return Err("现场包文件数量超出 ZIP 限制".to_string());
    }
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    for (name, data) in files {
        let offset = out.len() as u32;
        write_entry(&mut out, name, data)?;
        let crc = crc32(data);
        let name_bytes = name.as_bytes();
        let flags: u16 = 0x0800;
        central
            .write_all(&0x0201_4b50u32.to_le_bytes())
            .map_err(|e| e.to_string())?;
        central
            .write_all(&20u16.to_le_bytes())
            .map_err(|e| e.to_string())?; // version made by
        central
            .write_all(&20u16.to_le_bytes())
            .map_err(|e| e.to_string())?; // version needed
        central
            .write_all(&flags.to_le_bytes())
            .map_err(|e| e.to_string())?;
        central
            .write_all(&0u16.to_le_bytes())
            .map_err(|e| e.to_string())?; // STORED
        central
            .write_all(&0u16.to_le_bytes())
            .map_err(|e| e.to_string())?;
        central
            .write_all(&0u16.to_le_bytes())
            .map_err(|e| e.to_string())?;
        central
            .write_all(&crc.to_le_bytes())
            .map_err(|e| e.to_string())?;
        central
            .write_all(&(data.len() as u32).to_le_bytes())
            .map_err(|e| e.to_string())?;
        central
            .write_all(&(data.len() as u32).to_le_bytes())
            .map_err(|e| e.to_string())?;
        central
            .write_all(&(name_bytes.len() as u16).to_le_bytes())
            .map_err(|e| e.to_string())?;
        central
            .write_all(&0u16.to_le_bytes())
            .map_err(|e| e.to_string())?; // extra len
        central
            .write_all(&0u16.to_le_bytes())
            .map_err(|e| e.to_string())?; // comment len
        central
            .write_all(&0u16.to_le_bytes())
            .map_err(|e| e.to_string())?; // disk start
        central
            .write_all(&0u16.to_le_bytes())
            .map_err(|e| e.to_string())?; // internal attrs
        central
            .write_all(&0u32.to_le_bytes())
            .map_err(|e| e.to_string())?; // external attrs
        central
            .write_all(&offset.to_le_bytes())
            .map_err(|e| e.to_string())?;
        central
            .write_all(name_bytes)
            .map_err(|e| e.to_string())?;
    }
    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    out.extend_from_slice(&central);
    let count = files.len() as u16;
    out.write_all(&0x0605_4b50u32.to_le_bytes())
        .map_err(|e| e.to_string())?;
    out.write_all(&0u16.to_le_bytes()).map_err(|e| e.to_string())?;
    out.write_all(&0u16.to_le_bytes()).map_err(|e| e.to_string())?;
    out.write_all(&count.to_le_bytes()).map_err(|e| e.to_string())?;
    out.write_all(&count.to_le_bytes()).map_err(|e| e.to_string())?;
    out.write_all(&cd_size.to_le_bytes()).map_err(|e| e.to_string())?;
    out.write_all(&cd_offset.to_le_bytes())
        .map_err(|e| e.to_string())?;
    out.write_all(&0u16.to_le_bytes()).map_err(|e| e.to_string())?;
    Ok(out)
}

/// 写出 STORED ZIP 文件（自动创建父目录）。
pub fn write_zip_stored(path: &Path, files: &[(String, Vec<u8>)]) -> Result<(), String> {
    let bytes = build_zip_stored(files)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32标准向量() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn zip包含本地头中央目录与结束记录() {
        let files = vec![
            ("a.txt".to_string(), b"hello".to_vec()),
            ("dir/b.bin".to_string(), vec![1u8, 2, 3]),
        ];
        let zip = build_zip_stored(&files).unwrap();
        // 本地文件头签名
        assert_eq!(&zip[..4], b"PK\x03\x04");
        // 中央目录签名与 EOCD 签名存在
        let cd_sig = 0x0201_4b50u32.to_le_bytes();
        let eocd_sig = 0x0605_4b50u32.to_le_bytes();
        assert!(zip.windows(4).any(|w| w == cd_sig));
        assert!(zip.windows(4).any(|w| w == eocd_sig));
        // 条目数（EOCD 偏移 10 处 2 字节）
        let eocd_pos = zip
            .windows(4)
            .position(|w| w == eocd_sig)
            .expect("缺少 EOCD");
        let count = u16::from_le_bytes([zip[eocd_pos + 10], zip[eocd_pos + 11]]);
        assert_eq!(count, 2);
        // 文件内容原样内嵌
        assert!(zip.windows(5).any(|w| w == b"hello"));
    }
}
