// 应用图标提取（纯解析，用户 2026-12-25）：从设备 APK 中定位并解压启动器
// 图标位图，供「应用管理」列表展示真实图标（失败/自适应 XML 图标时 UI 走
// 原有兜底图标）。本模块不依赖 gpui，可独立单测。
//
// 数据流（不整包下载 APK，避免几百 MB 传输）：
//   设备侧只读 ZIP 尾部的 EOCD（tail -c 65536）→ 中央目录（dd 块对齐读）
//   → AndroidManifest.xml（二进制 AXML，解析 application/activity 的
//   android:icon：字符串路径或资源引用 ID）
//   → resources.arsc（解析 ResTable，资源 ID 映射到所有配置候选路径，
//   优先选高密度 PNG/WebP/JPEG，跳过 anydpi-v26 等 XML 图标）
//   → 只解压命中图标条目（ZIP store/deflate，flate2 已在运行时依赖中）。
// 解析失败一律返回 None/空，调用方回落现有图标，不阻断列表加载。

use std::io::Read;

/// ZIP 存储方式（不压缩）。
pub const ZIP_METHOD_STORE: u16 = 0;
/// ZIP deflate 压缩。
pub const ZIP_METHOD_DEFLATE: u16 = 8;

/// AXML 属性资源 ID：android:icon（framework 属性 0x01010002）。
const ANDROID_ATTR_ICON: u32 = 0x0101_0002;

fn u16_at(data: &[u8], off: usize) -> Option<u16> {
    let bytes = data.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn u32_at(data: &[u8], off: usize) -> Option<u32> {
    let bytes = data.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

// ---- ZIP 中央目录与本地条目 ----

/// ZIP 中央目录条目（只保留图标提取需要的字段）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipEntry {
    pub name: String,
    /// 压缩方式：0=store / 8=deflate（其它不支持，回落兜底图标）
    pub method: u16,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
    /// 本地文件头在 APK 中的绝对偏移
    pub local_header_offset: u64,
    /// 文件名长度（校验本地文件头一致）
    pub name_len: u16,
}

/// 在 APK 尾部缓冲（最多 64KB）中定位 EOCD，返回 `(中央目录偏移, 大小)`。
/// ZIP64 不支持（返回 None，走兜底图标）。
pub fn find_eocd(tail: &[u8]) -> Option<(u64, u64)> {
    if tail.len() < 22 {
        return None;
    }
    let mut i = tail.len() - 22;
    loop {
        if tail.get(i..i + 4)? == [0x50, 0x4b, 0x05, 0x06] {
            let cd_size = u32_at(tail, i + 12)? as u64;
            let cd_offset = u32_at(tail, i + 16)? as u64;
            if cd_size == 0xFFFF_FFFF || cd_offset == 0xFFFF_FFFF {
                return None;
            }
            return Some((cd_offset, cd_size));
        }
        if i == 0 {
            break;
        }
        i -= 1;
    }
    None
}

/// 解析 ZIP 中央目录字节（`PK\x01\x02` 记录序列）。
pub fn parse_central_directory(cd: &[u8]) -> Vec<ZipEntry> {
    let mut entries = Vec::new();
    let mut pos = 0usize;
    while pos + 46 <= cd.len() {
        if cd.get(pos..pos + 4) != Some(b"PK\x01\x02") {
            break;
        }
        let Some(method) = u16_at(cd, pos + 10) else { break };
        let Some(compressed_size) = u32_at(cd, pos + 20) else { break };
        let Some(uncompressed_size) = u32_at(cd, pos + 24) else { break };
        let Some(name_len) = u16_at(cd, pos + 28) else { break };
        let Some(extra_len) = u16_at(cd, pos + 30) else { break };
        let Some(comment_len) = u16_at(cd, pos + 32) else { break };
        let Some(local_header_offset) = u32_at(cd, pos + 42) else { break };
        let name_start = pos + 46;
        let Some(name_end) = name_start.checked_add(name_len as usize) else { break };
        let Some(name_bytes) = cd.get(name_start..name_end) else { break };
        if compressed_size != 0xFFFF_FFFF
            && uncompressed_size != 0xFFFF_FFFF
            && local_header_offset != 0xFFFF_FFFF
        {
            entries.push(ZipEntry {
                name: String::from_utf8_lossy(name_bytes).to_string(),
                method,
                compressed_size: compressed_size as u64,
                uncompressed_size: uncompressed_size as u64,
                local_header_offset: local_header_offset as u64,
                name_len,
            });
        }
        let Some(next) = name_end
            .checked_add(extra_len as usize)
            .and_then(|v| v.checked_add(comment_len as usize))
        else {
            break;
        };
        pos = next;
    }
    entries
}

/// 按名称查找中央目录条目（APK 内路径区分大小写）。
pub fn find_entry<'a>(entries: &'a [ZipEntry], name: &str) -> Option<&'a ZipEntry> {
    entries.iter().find(|entry| entry.name == name)
}

/// 从本地文件头计算数据区起点相对偏移（30 + 文件名长度 + extra 长度）。
/// 缓冲至少需覆盖本地文件头前 30 字节。
pub fn local_entry_data_offset(head: &[u8]) -> Option<usize> {
    if head.get(0..4)? != b"PK\x03\x04" {
        return None;
    }
    let name_len = u16_at(head, 26)? as usize;
    let extra_len = u16_at(head, 28)? as usize;
    30usize
        .checked_add(name_len)?
        .checked_add(extra_len)
}

/// 从「自本地文件头开始的缓冲」切出压缩数据。缓冲不足或长度不匹配返回 None
/// （调用方据此补读数据区）。
pub fn local_entry_payload<'a>(head_and_data: &'a [u8], entry: &ZipEntry) -> Option<&'a [u8]> {
    if head_and_data.get(0..4)? != b"PK\x03\x04" {
        return None;
    }
    let name_len = u16_at(head_and_data, 26)? as usize;
    if name_len != entry.name_len as usize {
        return None;
    }
    let start = local_entry_data_offset(head_and_data)?;
    let end = start.checked_add(entry.compressed_size as usize)?;
    if end > head_and_data.len() {
        return None;
    }
    head_and_data.get(start..end)
}

/// 解压单个 ZIP 条目（store / deflate），限制输出上限防异常包膨胀。
pub fn decompress_entry(
    method: u16,
    compressed: &[u8],
    expected_size: u64,
    max_output: usize,
) -> Result<Vec<u8>, String> {
    if expected_size as usize > max_output {
        return Err(format!("ZIP 条目解压后过大（{expected_size} 字节）"));
    }
    match method {
        ZIP_METHOD_STORE => {
            if compressed.len() > max_output {
                return Err(format!("ZIP 条目过大（{} 字节）", compressed.len()));
            }
            Ok(compressed.to_vec())
        }
        ZIP_METHOD_DEFLATE => {
            let mut decoder = flate2::read::DeflateDecoder::new(compressed)
                .take(max_output as u64 + 1);
            let mut out = Vec::new();
            decoder
                .read_to_end(&mut out)
                .map_err(|err| format!("ZIP deflate 解压失败：{err}"))?;
            if out.len() > max_output {
                return Err(format!("ZIP 条目解压超过上限（{max_output} 字节）"));
            }
            Ok(out)
        }
        other => Err(format!("不支持的 ZIP 压缩方式：{other}")),
    }
}

// ---- Android 资源字符串池 ----

/// Android 字符串池（AXML 与 resources.arsc 通用）。
#[derive(Debug, Clone)]
struct StringPool {
    utf8: bool,
    data: Vec<u8>,
    offsets: Vec<u32>,
}

impl StringPool {
    /// 解析以 `0x0001` 开头的字符串池块（传入块起始切片）。
    fn parse(data: &[u8]) -> Option<Self> {
        if u16_at(data, 0)? != 0x0001 {
            return None;
        }
        let header_size = u16_at(data, 2)? as usize;
        let chunk_size = u32_at(data, 4)? as usize;
        if header_size < 28 || chunk_size > data.len() || chunk_size < header_size {
            return None;
        }
        let chunk = &data[..chunk_size];
        let string_count = u32_at(chunk, 8)? as usize;
        let flags = u32_at(chunk, 16)?;
        let strings_start = u32_at(chunk, 20)? as usize;
        let offsets_end = header_size.checked_add(string_count.checked_mul(4)?)?;
        if offsets_end > chunk_size || strings_start > chunk_size {
            return None;
        }
        let mut offsets = Vec::with_capacity(string_count);
        for i in 0..string_count {
            offsets.push(u32_at(chunk, header_size + i * 4)?);
        }
        Some(Self {
            utf8: flags & 0x100 != 0,
            data: chunk[strings_start..].to_vec(),
            offsets,
        })
    }

    fn get(&self, idx: usize) -> Option<String> {
        let off = *self.offsets.get(idx)? as usize;
        if off >= self.data.len() {
            return None;
        }
        if self.utf8 {
            let mut p = off;
            let _utf16_len = read_len8(&self.data, &mut p)?;
            let byte_len = read_len8(&self.data, &mut p)?;
            let end = p.checked_add(byte_len)?;
            let bytes = self.data.get(p..end)?;
            Some(String::from_utf8_lossy(bytes).to_string())
        } else {
            let mut p = off;
            let units = read_len16(&self.data, &mut p)?;
            let end = p.checked_add(units.checked_mul(2)?)?;
            let bytes = self.data.get(p..end)?;
            let units: Vec<u16> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| u16::from_le_bytes(*b))
                .collect();
            Some(String::from_utf16_lossy(&units))
        }
    }
}

/// 读取 UTF-8 字符串池长度前缀（1 或 2 字节，高 bit 表示两字节）。
fn read_len8(data: &[u8], p: &mut usize) -> Option<usize> {
    let b0 = *data.get(*p)?;
    *p += 1;
    if b0 & 0x80 != 0 {
        let b1 = *data.get(*p)?;
        *p += 1;
        Some((((b0 & 0x7f) as usize) << 8) | b1 as usize)
    } else {
        Some(b0 as usize)
    }
}

/// 读取 UTF-16 字符串池长度前缀（1 或 2 个 u16）。
fn read_len16(data: &[u8], p: &mut usize) -> Option<usize> {
    let w0 = u16_at(data, *p)?;
    *p += 2;
    if w0 & 0x8000 != 0 {
        let w1 = u16_at(data, *p)?;
        *p += 2;
        Some((((w0 & 0x7fff) as usize) << 16) | w1 as usize)
    } else {
        Some(w0 as usize)
    }
}

// ---- AndroidManifest.xml（二进制 AXML） ----

/// 清单中解析出的图标来源。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IconAttr {
    /// 直接字符串路径（res/...）
    Path(String),
    /// 资源引用 ID（需经 resources.arsc 解析）
    Resource(u32),
}

/// 从二进制 AndroidManifest 解析启动器图标属性：
/// 优先 `<application android:icon>`，缺失时回退首个 `<activity>` /
/// `<activity-alias android:icon>`。找不到返回 None（走兜底图标）。
pub fn parse_manifest_icon(axml: &[u8]) -> Option<IconAttr> {
    if u16_at(axml, 0)? != 0x0003 {
        return None;
    }
    let root_header = u16_at(axml, 2)? as usize;
    let root_size = (u32_at(axml, 4)? as usize).min(axml.len());
    if root_header < 8 || root_header > root_size {
        return None;
    }
    let mut strings: Option<StringPool> = None;
    let mut res_map: Vec<u32> = Vec::new();
    let mut fallback: Option<IconAttr> = None;
    let mut pos = root_header;
    while pos + 8 <= root_size {
        let chunk_type = u16_at(axml, pos)?;
        let header_size = u16_at(axml, pos + 2)? as usize;
        let chunk_size = u32_at(axml, pos + 4)? as usize;
        if chunk_size < 8 || pos.checked_add(chunk_size)? > root_size {
            break;
        }
        let chunk = &axml[pos..pos + chunk_size];
        match chunk_type {
            0x0001 => {
                if strings.is_none() {
                    strings = StringPool::parse(chunk);
                }
            }
            0x0180 => {
                res_map.clear();
                let mut i = header_size.min(chunk.len());
                while i + 4 <= chunk.len() {
                    if let Some(v) = u32_at(chunk, i) {
                        res_map.push(v);
                    }
                    i += 4;
                }
            }
            0x0102 => {
                if let Some(pool) = &strings {
                    if let Some((name, attr)) = parse_start_element(chunk, pool, &res_map) {
                        if name == "application" && attr.is_some() {
                            return attr;
                        }
                        if attr.is_some()
                            && fallback.is_none()
                            && matches!(name.as_str(), "activity" | "activity-alias")
                        {
                            fallback = attr;
                        }
                    }
                }
            }
            _ => {}
        }
        pos += chunk_size;
    }
    fallback
}

/// 解析一个 StartElement 块，返回 `(元素名, 图标属性)`。
fn parse_start_element(
    chunk: &[u8],
    pool: &StringPool,
    res_map: &[u32],
) -> Option<(String, Option<IconAttr>)> {
    // ResXMLTree_node: chunk header 8 + lineNumber 4 + comment 4 = 16
    // ResXMLTree_attrExt: ns 4 + name 4 + attributeStart 2 + attributeSize 2
    //   + attributeCount 2 + idIndex 2 + classIndex 2 + styleIndex 2 = 20
    if chunk.len() < 36 {
        return None;
    }
    let ext = &chunk[16..];
    let name_idx = u32_at(ext, 4)? as usize;
    let name = pool.get(name_idx)?;
    let attr_start = u16_at(ext, 8)? as usize;
    let attr_size = u16_at(ext, 10)? as usize;
    let attr_count = u16_at(ext, 12)? as usize;
    if attr_size < 20 {
        return None;
    }
    let base = 16usize.checked_add(attr_start)?;
    let mut icon = None;
    for i in 0..attr_count {
        let off = base.checked_add(i.checked_mul(attr_size)?)?;
        if off + 20 > chunk.len() {
            break;
        }
        let attr_name_idx = u32_at(chunk, off + 4)? as usize;
        let raw_value = u32_at(chunk, off + 8)?;
        let data_type = *chunk.get(off + 15)?;
        let data = u32_at(chunk, off + 16)?;
        let attr_name = pool.get(attr_name_idx).unwrap_or_default();
        let is_icon = attr_name == "icon" || res_map.get(attr_name_idx) == Some(&ANDROID_ATTR_ICON);
        if !is_icon {
            continue;
        }
        match data_type {
            0x03 => {
                // TYPE_STRING：data 为字符串池索引
                if let Some(path) = pool.get(data as usize) {
                    if !path.is_empty() {
                        icon = Some(IconAttr::Path(path));
                    }
                }
            }
            0x01 | 0x07 => {
                // TYPE_REFERENCE / TYPE_DYNAMIC_REFERENCE：资源 ID
                if data != 0 {
                    icon = Some(IconAttr::Resource(data));
                }
            }
            _ => {
                // 其它类型：raw_value 若为合法字符串索引则兜底当作路径
                if raw_value != u32::MAX {
                    if let Some(path) = pool.get(raw_value as usize) {
                        if !path.is_empty() {
                            icon = Some(IconAttr::Path(path));
                        }
                    }
                }
            }
        }
        if icon.is_some() {
            break;
        }
    }
    Some((name, icon))
}

// ---- resources.arsc（ResTable） ----

/// 从 resources.arsc 解析指定资源 ID 对应的图标候选路径，按推荐优先级
/// 排序（高密度光栅图优先；跳过 anydpi XML、.9.png 与矢量/自适应 XML）。
/// 资源别名（REFERENCE）递归展开（上限 4 层）。找不到返回空 Vec。
pub fn resolve_icon_paths(arsc: &[u8], res_id: u32) -> Vec<String> {
    let mut candidates: Vec<(String, u16)> = Vec::new();
    let mut visited: Vec<u32> = Vec::new();
    collect_icon_candidates(arsc, res_id, 0, &mut candidates, &mut visited);
    let mut paths: Vec<(String, u16)> = candidates
        .into_iter()
        .filter(|(path, _)| is_raster_icon_path(path))
        .collect();
    // density 越大越优先；同密度保持发现顺序（稳定排序）
    paths.sort_by_key(|(_, density)| std::cmp::Reverse(density_score(*density)));
    let mut out: Vec<String> = Vec::new();
    for (path, _) in paths {
        if !out.contains(&path) {
            out.push(path);
        }
    }
    out
}

/// 是否为可解码的光栅图标路径（PNG/WebP/JPEG；排除 9-patch 与 XML）。
pub fn is_raster_icon_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".9.png") {
        return false;
    }
    lower.ends_with(".png")
        || lower.ends_with(".webp")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
}

fn density_score(density: u16) -> u16 {
    match density {
        0xfffe | 0xffff => 0, // anydpi / nodpi
        0 => 160,             // 默认密度
        other => other,
    }
}

fn collect_icon_candidates(
    arsc: &[u8],
    res_id: u32,
    depth: usize,
    out: &mut Vec<(String, u16)>,
    visited: &mut Vec<u32>,
) {
    if depth > 4 || out.len() > 64 || visited.contains(&res_id) {
        return;
    }
    visited.push(res_id);
    if u16_at(arsc, 0) != Some(0x0002) {
        return;
    }
    let Some(root_header) = u16_at(arsc, 2).map(|v| v as usize) else { return };
    let Some(root_size) = u32_at(arsc, 4).map(|v| v as usize) else { return };
    let end = root_size.min(arsc.len());
    if root_header < 12 || root_header > end {
        return;
    }
    let want_pkg = ((res_id >> 24) & 0xff) as u8;
    let want_type = ((res_id >> 16) & 0xff) as u8;
    let want_entry = (res_id & 0xffff) as usize;
    let mut value_pool: Option<StringPool> = None;
    let mut pos = root_header;
    while pos + 8 <= end {
        let chunk_type = u16_at(arsc, pos).unwrap_or(0);
        let chunk_size = u32_at(arsc, pos + 4).unwrap_or(0) as usize;
        if chunk_size < 8 || pos.checked_add(chunk_size).map(|e| e > end).unwrap_or(true) {
            break;
        }
        let chunk = &arsc[pos..pos + chunk_size];
        match chunk_type {
            0x0001 => {
                if value_pool.is_none() {
                    value_pool = StringPool::parse(chunk);
                }
            }
            0x0200 => {
                if let Some(pool) = &value_pool {
                    parse_package_chunk(
                        arsc, pool, chunk, want_pkg, want_type, want_entry, depth, out, visited,
                    );
                }
            }
            _ => {}
        }
        pos += chunk_size;
    }
}

#[allow(clippy::too_many_arguments)]
fn parse_package_chunk(
    arsc: &[u8],
    pool: &StringPool,
    pkg: &[u8],
    want_pkg: u8,
    want_type: u8,
    want_entry: usize,
    depth: usize,
    out: &mut Vec<(String, u16)>,
    visited: &mut Vec<u32>,
) {
    if pkg.len() < 284 {
        return;
    }
    let pkg_id = u32_at(pkg, 8).unwrap_or(0) as u8;
    if want_pkg != 0 && pkg_id != want_pkg {
        return;
    }
    let header_size = u16_at(pkg, 2).unwrap_or(0) as usize;
    if header_size < 284 || header_size > pkg.len() {
        return;
    }
    let mut pos = header_size;
    while pos + 8 <= pkg.len() {
        let chunk_type = u16_at(pkg, pos).unwrap_or(0);
        let chunk_size = u32_at(pkg, pos + 4).unwrap_or(0) as usize;
        if chunk_size < 8
            || pos
                .checked_add(chunk_size)
                .map(|e| e > pkg.len())
                .unwrap_or(true)
        {
            break;
        }
        if chunk_type == 0x0201 {
            let sub = &pkg[pos..pos + chunk_size];
            parse_type_chunk(
                arsc, pool, sub, want_type, want_entry, depth, out, visited,
            );
        }
        pos += chunk_size;
    }
}

#[allow(clippy::too_many_arguments)]
fn parse_type_chunk(
    arsc: &[u8],
    pool: &StringPool,
    chunk: &[u8],
    want_type: u8,
    want_entry: usize,
    depth: usize,
    out: &mut Vec<(String, u16)>,
    visited: &mut Vec<u32>,
) {
    if chunk.len() < 20 {
        return;
    }
    let type_id = *chunk.get(8).unwrap_or(&0);
    if type_id != want_type {
        return;
    }
    let flags = *chunk.get(9).unwrap_or(&0);
    let Some(entry_count) = u32_at(chunk, 12).map(|v| v as usize) else { return };
    let Some(entries_start) = u32_at(chunk, 16).map(|v| v as usize) else { return };
    let Some(header_size) = u16_at(chunk, 2).map(|v| v as usize) else { return };
    // ResTable_config.density：config 从 chunk+20 开始，density 在 config+14
    let density = u16_at(chunk, 34).unwrap_or(0);

    let entry_off = if flags & 0x01 != 0 {
        // FLAG_SPARSE：header 后紧跟 entry_count 个 (u16 idx, u16 offset/4)
        let mut found = None;
        if header_size + entry_count * 4 <= chunk.len() {
            for i in 0..entry_count {
                let idx = u16_at(chunk, header_size + i * 4).unwrap_or(0xffff) as usize;
                let off = u16_at(chunk, header_size + i * 4 + 2).unwrap_or(0) as usize * 4;
                if idx == want_entry {
                    found = Some(off);
                    break;
                }
            }
        }
        found
    } else if flags & 0x02 != 0 {
        // FLAG_OFFSET16：u16 偏移（*4；0xFFFF = 空）
        if want_entry >= entry_count || header_size + (want_entry + 1) * 2 > chunk.len() {
            None
        } else {
            let v = u16_at(chunk, header_size + want_entry * 2).unwrap_or(0xffff);
            if v == 0xffff {
                None
            } else {
                Some(v as usize * 4)
            }
        }
    } else if want_entry >= entry_count || header_size + (want_entry + 1) * 4 > chunk.len() {
        None
    } else {
        let v = u32_at(chunk, header_size + want_entry * 4).unwrap_or(u32::MAX);
        if v == u32::MAX {
            None
        } else {
            Some(v as usize)
        }
    };
    let Some(entry_off) = entry_off else { return };
    let Some(entry_pos) = entries_start.checked_add(entry_off) else { return };
    if entry_pos + 16 > chunk.len() {
        return;
    }
    let Some(entry_size) = u16_at(chunk, entry_pos).map(|v| v as usize) else { return };
    let entry_flags = u16_at(chunk, entry_pos + 2).unwrap_or(0);
    if entry_flags & 0x0001 != 0 {
        return; // FLAG_COMPLEX（bag/adaptive icon/vector 等）：跳过走兜底
    }
    let Some(val_pos) = entry_pos.checked_add(entry_size) else { return };
    if val_pos + 8 > chunk.len() {
        return;
    }
    let data_type = chunk[val_pos + 3];
    let data = u32_at(chunk, val_pos + 4).unwrap_or(0);
    match data_type {
        0x03 => {
            if let Some(path) = pool.get(data as usize) {
                if !path.is_empty() {
                    out.push((path, density));
                }
            }
        }
        0x01 | 0x07 => {
            // TYPE_REFERENCE / TYPE_DYNAMIC_REFERENCE：资源别名递归解析
            if data != 0 && data != u32::MAX {
                collect_icon_candidates(arsc, data, depth + 1, out, visited);
            }
        }
        _ => {}
    }
}

// ---- 图标格式 ----

/// 支持解码的图标位图格式（映射到 gpui ImageFormat 由 UI 层负责）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconFormat {
    Png,
    Webp,
    Jpeg,
}

impl IconFormat {
    /// 按文件路径扩展名判断格式。
    pub fn from_path(path: &str) -> Option<Self> {
        let lower = path.to_ascii_lowercase();
        if lower.ends_with(".png") {
            Some(Self::Png)
        } else if lower.ends_with(".webp") {
            Some(Self::Webp)
        } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
            Some(Self::Jpeg)
        } else {
            None
        }
    }

    /// 按魔数识别位图格式（防扩展名与实际内容不符）。
    pub fn detect(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
            Some(Self::Png)
        } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
            Some(Self::Webp)
        } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Some(Self::Jpeg)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 构造 UTF-8 字符串池块（type=0x0001，flags=0x100）。
    fn build_utf8_pool(strings: &[&str]) -> Vec<u8> {
        let mut data = Vec::new();
        let mut offsets = Vec::new();
        for s in strings {
            offsets.push(data.len() as u32);
            let bytes = s.as_bytes();
            for len in [s.encode_utf16().count(), bytes.len()] {
                if len >= 0x80 {
                    data.push(0x80 | ((len >> 8) as u8));
                    data.push((len & 0xff) as u8);
                } else {
                    data.push(len as u8);
                }
            }
            data.extend_from_slice(bytes);
            data.push(0);
        }
        let header_size = 28usize;
        let strings_start = header_size + strings.len() * 4;
        while !(strings_start + data.len()).is_multiple_of(4) {
            data.push(0);
        }
        let size = strings_start + data.len();
        let mut out = Vec::with_capacity(size);
        out.extend_from_slice(&0x0001u16.to_le_bytes());
        out.extend_from_slice(&(header_size as u16).to_le_bytes());
        out.extend_from_slice(&(size as u32).to_le_bytes());
        out.extend_from_slice(&(strings.len() as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes()); // styleCount
        out.extend_from_slice(&0x100u32.to_le_bytes()); // UTF8
        out.extend_from_slice(&(strings_start as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes()); // stylesStart
        for off in &offsets {
            out.extend_from_slice(&off.to_le_bytes());
        }
        out.extend_from_slice(&data);
        out
    }

    fn push_chunk_header(out: &mut Vec<u8>, ctype: u16, header_size: u16, size: u32) {
        out.extend_from_slice(&ctype.to_le_bytes());
        out.extend_from_slice(&header_size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
    }

    /// 构造只含 `<application icon=...>` 的 AXML（UTF-8 字符串池）。
    fn build_manifest_axml(data_type: u8, data: u32) -> Vec<u8> {
        // 字符串池：0=application, 1=icon, 2=android
        let pool = build_utf8_pool(&["application", "icon", "android"]);
        // 资源映射：icon 字符串索引 1 → android:icon 资源 ID
        let mut res_map = Vec::new();
        push_chunk_header(&mut res_map, 0x0180, 8, (8 + 3 * 4) as u32);
        res_map.extend_from_slice(&0u32.to_le_bytes());
        res_map.extend_from_slice(&ANDROID_ATTR_ICON.to_le_bytes());
        res_map.extend_from_slice(&0u32.to_le_bytes());

        // StartElement：node 头 16 + attrExt 20 + 1 个属性 20
        let mut elem = Vec::new();
        push_chunk_header(&mut elem, 0x0102, 16, 56);
        elem.extend_from_slice(&0u32.to_le_bytes()); // lineNumber
        elem.extend_from_slice(&u32::MAX.to_le_bytes()); // comment
        elem.extend_from_slice(&u32::MAX.to_le_bytes()); // ns
        elem.extend_from_slice(&0u32.to_le_bytes()); // name = application
        elem.extend_from_slice(&20u16.to_le_bytes()); // attributeStart
        elem.extend_from_slice(&20u16.to_le_bytes()); // attributeSize
        elem.extend_from_slice(&1u16.to_le_bytes()); // attributeCount
        elem.extend_from_slice(&0u16.to_le_bytes()); // idIndex
        elem.extend_from_slice(&0u16.to_le_bytes()); // classIndex
        elem.extend_from_slice(&0u16.to_le_bytes()); // styleIndex
        // 属性：ns=android(2)、name=icon(1)
        elem.extend_from_slice(&2u32.to_le_bytes());
        elem.extend_from_slice(&1u32.to_le_bytes());
        elem.extend_from_slice(&u32::MAX.to_le_bytes()); // rawValue
        elem.extend_from_slice(&8u16.to_le_bytes()); // typed.size
        elem.push(0); // res0
        elem.push(data_type);
        elem.extend_from_slice(&data.to_le_bytes());

        let total = 8 + pool.len() + res_map.len() + elem.len();
        let mut out = Vec::new();
        push_chunk_header(&mut out, 0x0003, 8, total as u32);
        out.extend_from_slice(&pool);
        out.extend_from_slice(&res_map);
        out.extend_from_slice(&elem);
        out
    }

    /// 构造单个 ResTable_type 块（1 个条目，简单字符串值）。
    fn build_type_chunk(
        type_id: u8,
        density: u16,
        string_idx: u32,
    ) -> Vec<u8> {
        let config_size = 16usize;
        let header_size = 20 + config_size;
        let entry_count = 1usize;
        let entries_start = header_size + entry_count * 4;
        let entry_size = 16usize; // ResTable_entry 8 + Res_value 8
        let size = entries_start + entry_size;
        let mut out = Vec::new();
        push_chunk_header(&mut out, 0x0201, header_size as u16, size as u32);
        out.push(type_id);
        out.push(0); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // reserved
        out.extend_from_slice(&(entry_count as u32).to_le_bytes());
        out.extend_from_slice(&(entries_start as u32).to_le_bytes());
        // ResTable_config
        out.extend_from_slice(&(config_size as u32).to_le_bytes());
        out.extend_from_slice(&[0u8; 10]); // mcc/mnc/language/country/orientation/touchscreen
        out.extend_from_slice(&density.to_le_bytes()); // density at config+14
        debug_assert_eq!(out.len(), header_size);
        // offsets[0] = 0
        out.extend_from_slice(&0u32.to_le_bytes());
        debug_assert_eq!(out.len(), entries_start);
        // 简单条目：size=8, flags=0, key=0
        out.extend_from_slice(&8u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        // Res_value：size=8, res0=0, dataType=STRING(0x03), data=string_idx
        out.extend_from_slice(&8u16.to_le_bytes());
        out.push(0);
        out.push(0x03);
        out.extend_from_slice(&string_idx.to_le_bytes());
        out
    }

    /// 构造最小 resources.arsc（全局值池 + 1 个 package + 多个 type 块）。
    fn build_arsc(value_strings: &[&str], type_chunks: &[Vec<u8>], extra_pkg_chunks: &[Vec<u8>]) -> Vec<u8> {
        let pool = build_utf8_pool(value_strings);
        let mut pkg_body = Vec::new();
        for c in extra_pkg_chunks {
            pkg_body.extend_from_slice(c);
        }
        for c in type_chunks {
            pkg_body.extend_from_slice(c);
        }
        let pkg_header_size = 288usize;
        let pkg_size = pkg_header_size + pkg_body.len();
        let mut pkg = Vec::with_capacity(pkg_size);
        push_chunk_header(&mut pkg, 0x0200, pkg_header_size as u16, pkg_size as u32);
        pkg.extend_from_slice(&0x7fu32.to_le_bytes()); // id（字节 8：0x7f）
        pkg.resize(pkg_header_size, 0);
        pkg.extend_from_slice(&pkg_body);
        let total = 12 + pool.len() + pkg.len();
        let mut out = Vec::new();
        push_chunk_header(&mut out, 0x0002, 12, total as u32);
        out.extend_from_slice(&1u32.to_le_bytes()); // packageCount
        out.extend_from_slice(&pool);
        out.extend_from_slice(&pkg);
        out
    }

    #[test]
    #[allow(non_snake_case)]
    fn zip_尾部定位与中央目录解析() {
        // 中央目录：单个条目 AndroidManifest.xml，本地头偏移 0，store
        let name = b"AndroidManifest.xml";
        let mut cd = Vec::new();
        cd.extend_from_slice(b"PK\x01\x02");
        cd.extend_from_slice(&[0u8; 4]); // version made/needed
        cd.extend_from_slice(&0u16.to_le_bytes()); // flags
        cd.extend_from_slice(&0u16.to_le_bytes()); // method=0 store
        cd.extend_from_slice(&[0u8; 4]); // time/date
        cd.extend_from_slice(&0u32.to_le_bytes()); // crc
        cd.extend_from_slice(&6u32.to_le_bytes()); // compressed
        cd.extend_from_slice(&6u32.to_le_bytes()); // uncompressed
        cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes()); // extra
        cd.extend_from_slice(&0u16.to_le_bytes()); // comment
        cd.extend_from_slice(&0u16.to_le_bytes()); // disk
        cd.extend_from_slice(&0u16.to_le_bytes()); // internal attr
        cd.extend_from_slice(&0u32.to_le_bytes()); // external attr
        cd.extend_from_slice(&0u32.to_le_bytes()); // local header offset
        cd.extend_from_slice(name);

        let mut eocd = Vec::new();
        eocd.extend_from_slice(b"PK\x05\x06");
        eocd.extend_from_slice(&[0u8; 8]); // disk/entries 四字段
        eocd.extend_from_slice(&(cd.len() as u32).to_le_bytes());
        eocd.extend_from_slice(&0u32.to_le_bytes()); // cd_offset
        eocd.extend_from_slice(&0u16.to_le_bytes()); // comment len

        let (cd_off, cd_size) = find_eocd(&eocd).unwrap();
        assert_eq!(cd_off, 0);
        assert_eq!(cd_size as usize, cd.len());
        let entries = parse_central_directory(&cd);
        assert_eq!(entries.len(), 1);
        let entry = &entries[0];
        assert_eq!(entry.name, "AndroidManifest.xml");
        assert_eq!(entry.method, ZIP_METHOD_STORE);
        assert_eq!(entry.compressed_size, 6);
        assert_eq!(entry.uncompressed_size, 6);
        assert_eq!(entry.name_len as usize, name.len());

        // 本地文件头 + 数据：store 直接切出
        let mut local = Vec::new();
        local.extend_from_slice(b"PK\x03\x04");
        local.extend_from_slice(&[0u8; 22]);
        local.extend_from_slice(&(name.len() as u16).to_le_bytes());
        local.extend_from_slice(&0u16.to_le_bytes()); // extra len = 0
        local.extend_from_slice(name);
        local.extend_from_slice(b"ABCDEF");
        let payload = local_entry_payload(&local, entry).unwrap();
        assert_eq!(payload, b"ABCDEF");
        // 缓冲不足返回 None（调用方补读）
        assert!(local_entry_payload(&local[..local.len() - 1], entry).is_none());

        // deflate 解压：用 flate2 压缩源数据再解压回来
        use flate2::write::DeflateEncoder;
        use std::io::Write as _;
        let source = b"hello-icon-payload";
        let mut encoder = DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(source).unwrap();
        let compressed = encoder.finish().unwrap();
        let out = decompress_entry(
            ZIP_METHOD_DEFLATE,
            &compressed,
            source.len() as u64,
            1024,
        )
        .unwrap();
        assert_eq!(out, source);
        assert!(decompress_entry(ZIP_METHOD_DEFLATE, &compressed, 10, 4).is_err());
        assert!(decompress_entry(ZIP_METHOD_STORE, source, source.len() as u64, 4).is_err());
        assert!(decompress_entry(99, source, source.len() as u64, 1024).is_err());
    }

    #[test]
    #[allow(non_snake_case)]
    fn 清单解析_图标资源引用与字符串路径() {
        // 资源引用
        let axml = build_manifest_axml(0x01, 0x7f01_0000);
        assert_eq!(parse_manifest_icon(&axml), Some(IconAttr::Resource(0x7f01_0000)));
        // 直接字符串路径：data 为字符串池索引（增加字符串池条目较繁琐，
        // 这里用索引 1 → "icon"，非空字符串即可被解析为 Path）
        let axml_path = build_manifest_axml(0x03, 1);
        assert_eq!(parse_manifest_icon(&axml_path), Some(IconAttr::Path("icon".into())));
        // 资源 ID 不匹配/损坏数据返回 None
        assert_eq!(parse_manifest_icon(b"not-axml"), None);
        let mut broken = build_manifest_axml(0x01, 0x7f01_0000);
        broken.truncate(20);
        assert_eq!(parse_manifest_icon(&broken), None);
    }

    #[test]
    #[allow(non_snake_case)]
    fn arsc解析_多密度挑选与跳过xml() {
        // 值池：0=mdpi png, 1=xxhdpi png, 2=anydpi xml, 3=hdpi webp
        let arsc = build_arsc(
            &[
                "res/mipmap-mdpi-v4/ic_launcher.png",
                "res/mipmap-xxhdpi-v4/ic_launcher.png",
                "res/mipmap-anydpi-v26/ic_launcher.xml",
                "res/drawable-hdpi-v4/ic_launcher.webp",
            ],
            &[
                build_type_chunk(1, 160, 0),
                build_type_chunk(1, 480, 1),
                build_type_chunk(1, 0xfffe, 2),
                build_type_chunk(1, 240, 3),
            ],
            &[],
        );
        let paths = resolve_icon_paths(&arsc, 0x7f01_0000);
        assert_eq!(
            paths,
            vec![
                "res/mipmap-xxhdpi-v4/ic_launcher.png".to_string(),
                "res/drawable-hdpi-v4/ic_launcher.webp".to_string(),
                "res/mipmap-mdpi-v4/ic_launcher.png".to_string(),
            ],
            "高密度优先，XML 跳过"
        );
        // 只有 XML 图标：返回空（UI 走兜底）
        let only_xml = build_arsc(
            &["res/mipmap-anydpi-v26/ic_launcher.xml"],
            &[build_type_chunk(1, 0xfffe, 0)],
            &[],
        );
        assert!(resolve_icon_paths(&only_xml, 0x7f01_0000).is_empty());
        // package id / type id 不匹配：返回空
        assert!(resolve_icon_paths(&arsc, 0x7e01_0000).is_empty());
        assert!(resolve_icon_paths(&arsc, 0x7f02_0000).is_empty());
        // 资源别名（REFERENCE）递归解析：0x7f020000（type 2）→ 0x7f010000
        let arsc_alias = build_arsc(
            &["res/mipmap-xxxhdpi-v4/ic_launcher.png"],
            &[build_type_chunk(1, 640, 0)],
            &[build_type_chunk_ref(2, 0, 0x7f01_0000)],
        );
        assert_eq!(
            resolve_icon_paths(&arsc_alias, 0x7f02_0000),
            vec!["res/mipmap-xxxhdpi-v4/ic_launcher.png".to_string()],
            "资源别名应递归解析到实际图标"
        );
    }

    /// 构造 REFERENCE 类型条目（保留用于后续扩展别名测试）。
    fn build_type_chunk_ref(type_id: u8, density: u16, target_res_id: u32) -> Vec<u8> {
        let mut chunk = build_type_chunk(type_id, density, 0);
        // 覆盖最后一个条目的 dataType/data（Res_value 位于块末 5..9）
        let len = chunk.len();
        chunk[len - 5] = 0x01; // dataType = REFERENCE
        chunk[len - 4..].copy_from_slice(&target_res_id.to_le_bytes());
        chunk
    }

    #[test]
    #[allow(non_snake_case)]
    fn 图标格式识别() {
        assert_eq!(IconFormat::from_path("a/b/ic.PNG"), Some(IconFormat::Png));
        assert_eq!(IconFormat::from_path("a/ic.webp"), Some(IconFormat::Webp));
        assert_eq!(IconFormat::from_path("a/ic.jpeg"), Some(IconFormat::Jpeg));
        assert_eq!(IconFormat::from_path("a/ic.xml"), None);
        assert_eq!(IconFormat::detect(&[0x89, 0x50, 0x4E, 0x47, 0, 0]), Some(IconFormat::Png));
        assert_eq!(
            IconFormat::detect(b"RIFF\x00\x00\x00\x00WEBPVP8 "),
            Some(IconFormat::Webp)
        );
        assert_eq!(IconFormat::detect(&[0xFF, 0xD8, 0xFF, 0xE0]), Some(IconFormat::Jpeg));
        assert_eq!(IconFormat::detect(b"<xml/>"), None);
        assert!(!is_raster_icon_path("res/ic.9.png"));
        assert!(is_raster_icon_path("res/ic.png"));
    }
}
