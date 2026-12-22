// TLS ClientHello 探测（第十一阶段 M4）：被动抓包遇到 TLS 流时，
// 不解密（红线：绝不把加密数据伪装成明文），只从明文握手段解析 SNI
// 与目标，生成 TlsMeta 记录（decrypt=NotViaProxy：未经过代理的直连
// HTTPS，代理模式看不到的部分在 Root 模式下如实可见）。
//
// ClientHello 结构（RFC 8446）：
//   handshake: type(1)=0x01 | length(3) | version(2) | random(32) |
//   session_id(1+n) | cipher_suites(2+n) | compression(1+n) |
//   extensions(2+n)；extension: type(2) | length(2) | data；
//   SNI extension type=0：list_len(2) | name_type(1)=0 | name_len(2) | name。
// 纯函数无 gpui 依赖，可独立单测。

/// 从 TCP 载荷探测 TLS ClientHello，返回 (SNI, ALPN 协议列表)。
/// 非 TLS 握手（明文 HTTP 等）返回 None。
pub fn probe_client_hello(data: &[u8]) -> Option<ClientHelloInfo> {
    // record 层：ContentType=handshake(0x16) | version(2) | length(2)
    if data.len() < 6 || data[0] != 0x16 {
        return None;
    }
    // handshake: type(1)=ClientHello(0x01) | length(3)
    let hs = &data[5..];
    if hs.len() < 4 || hs[0] != 0x01 {
        return None;
    }
    let hs_len = ((hs[1] as usize) << 16) | ((hs[2] as usize) << 8) | hs[3] as usize;
    let body = hs.get(4..(4 + hs_len).min(hs.len()))?;

    // version(2) + random(32)
    let mut pos = 34;
    // session_id
    let sid_len = *body.get(pos)? as usize;
    pos += 1 + sid_len;
    // cipher_suites
    if pos + 2 > body.len() {
        return None;
    }
    let cs_len = u16::from_be_bytes([body[pos], body[pos + 1]]) as usize;
    pos += 2 + cs_len;
    // compression_methods
    let comp_len = *body.get(pos)? as usize;
    pos += 1 + comp_len;
    // extensions
    if pos + 2 > body.len() {
        return Some(ClientHelloInfo { sni: None, alpn: Vec::new() });
    }
    let ext_total = u16::from_be_bytes([body[pos], body[pos + 1]]) as usize;
    pos += 2;
    let ext_end = (pos + ext_total).min(body.len());

    let mut sni = None;
    let mut alpn = Vec::new();
    while pos + 4 <= ext_end {
        let ext_type = u16::from_be_bytes([body[pos], body[pos + 1]]);
        let ext_len = u16::from_be_bytes([body[pos + 2], body[pos + 3]]) as usize;
        pos += 4;
        let ext_data = &body[pos..(pos + ext_len).min(ext_end)];
        match ext_type {
            0 => sni = parse_sni_extension(ext_data),
            16 => alpn = parse_alpn_extension(ext_data),
            _ => {}
        }
        pos += ext_len;
    }
    Some(ClientHelloInfo { sni, alpn })
}

/// ClientHello 探测结果。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ClientHelloInfo {
    /// Server Name Indication（host_name 类型）
    pub sni: Option<String>,
    /// ALPN 协议列表（如 ["h2","http/1.1"]——h2 先行提示 HTTP/2 流量）
    pub alpn: Vec<String>,
}

fn parse_sni_extension(data: &[u8]) -> Option<String> {
    // server_name_list_length(2)
    if data.len() < 5 {
        return None;
    }
    let list_len = u16::from_be_bytes([data[0], data[1]]) as usize;
    let list = data.get(2..(2 + list_len).min(data.len()))?;
    // name_type(1)=host_name(0) | length(2) | name
    if list.len() < 3 || list[0] != 0 {
        return None;
    }
    let name_len = u16::from_be_bytes([list[1], list[2]]) as usize;
    let name = list.get(3..3 + name_len)?;
    Some(String::from_utf8_lossy(name).into_owned())
}

fn parse_alpn_extension(data: &[u8]) -> Vec<String> {
    // protocol_name_list_length(2) | (len(1) | name)*
    if data.len() < 2 {
        return Vec::new();
    }
    let list_len = u16::from_be_bytes([data[0], data[1]]) as usize;
    let Some(list) = data.get(2..(2 + list_len).min(data.len())) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < list.len() {
        let n = list[pos] as usize;
        pos += 1;
        if pos + n > list.len() {
            break;
        }
        out.push(String::from_utf8_lossy(&list[pos..pos + n]).into_owned());
        pos += n;
    }
    out
}

/// 是否 TLS 记录层起始（record type 0x14-0x17 + 合法版本字节 0x03）——
/// 用于把 TLS 流从 HTTP 解析分流（避免重同步扫描浪费与误报）。
pub fn looks_like_tls(data: &[u8]) -> bool {
    data.len() >= 3 && (0x14..=0x17).contains(&data[0]) && data[1] == 0x03
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 构造带 SNI/ALPN 的最小 ClientHello（record+handshake 封装）。
    fn build_client_hello(sni: &str, alpn: &[&str]) -> Vec<u8> {
        let mut exts = Vec::new();
        // SNI extension (type 0)
        let name = sni.as_bytes();
        let mut sni_data = Vec::new();
        sni_data.extend_from_slice(&((name.len() + 3) as u16).to_be_bytes()); // list len
        sni_data.push(0); // host_name
        sni_data.extend_from_slice(&(name.len() as u16).to_be_bytes());
        sni_data.extend_from_slice(name);
        exts.extend_from_slice(&0u16.to_be_bytes());
        exts.extend_from_slice(&(sni_data.len() as u16).to_be_bytes());
        exts.extend_from_slice(&sni_data);
        // ALPN extension (type 16)
        if !alpn.is_empty() {
            let mut alpn_data = Vec::new();
            let mut list = Vec::new();
            for p in alpn {
                list.push(p.len() as u8);
                list.extend_from_slice(p.as_bytes());
            }
            alpn_data.extend_from_slice(&(list.len() as u16).to_be_bytes());
            alpn_data.extend_from_slice(&list);
            exts.extend_from_slice(&16u16.to_be_bytes());
            exts.extend_from_slice(&(alpn_data.len() as u16).to_be_bytes());
            exts.extend_from_slice(&alpn_data);
        }

        let mut body = Vec::new();
        body.extend_from_slice(&[0x03, 0x03]); // client version TLS1.2
        body.extend_from_slice(&[0u8; 32]); // random
        body.push(0); // session_id len 0
        body.extend_from_slice(&2u16.to_be_bytes()); // cipher suites len
        body.extend_from_slice(&[0x13, 0x01]); // TLS_AES_128_GCM
        body.push(1); // compression len
        body.push(0); // null
        body.extend_from_slice(&(exts.len() as u16).to_be_bytes());
        body.extend_from_slice(&exts);

        let mut hs = Vec::new();
        hs.push(0x01); // ClientHello
        hs.push((body.len() >> 16) as u8);
        hs.push((body.len() >> 8) as u8);
        hs.push(body.len() as u8);
        hs.extend_from_slice(&body);

        let mut rec = Vec::new();
        rec.push(0x16); // handshake
        rec.extend_from_slice(&[0x03, 0x01]); // record version
        rec.extend_from_slice(&(hs.len() as u16).to_be_bytes());
        rec.extend_from_slice(&hs);
        rec
    }

    #[test]
    fn sni与alpn解析() {
        let wire = build_client_hello("log.doubao.com", &["h2", "http/1.1"]);
        let info = probe_client_hello(&wire).expect("应识别 ClientHello");
        assert_eq!(info.sni.as_deref(), Some("log.doubao.com"));
        assert_eq!(info.alpn, vec!["h2".to_string(), "http/1.1".to_string()]);
        assert!(looks_like_tls(&wire));
    }

    #[test]
    fn 无扩展的hello() {
        // 手工构造无 extensions 字段的 hello（老客户端）：compression 后直接结束
        let mut body = Vec::new();
        body.extend_from_slice(&[0x03, 0x03]);
        body.extend_from_slice(&[0u8; 32]);
        body.push(0);
        body.extend_from_slice(&2u16.to_be_bytes());
        body.extend_from_slice(&[0x00, 0xff]);
        body.push(1);
        body.push(0);
        let mut hs = vec![0x01, 0x00, ((body.len()) >> 8) as u8, (body.len() & 0xff) as u8];
        hs.extend_from_slice(&body);
        let mut rec = vec![0x16, 0x03, 0x01];
        rec.extend_from_slice(&(hs.len() as u16).to_be_bytes());
        rec.extend_from_slice(&hs);
        let info = probe_client_hello(&rec).expect("应解析");
        assert_eq!(info.sni, None);
        assert!(info.alpn.is_empty());
    }

    #[test]
    fn 非tls返回none() {
        assert!(probe_client_hello(b"GET / HTTP/1.1\r\n\r\n").is_none());
        assert!(probe_client_hello(b"").is_none());
        assert!(!looks_like_tls(b"GET / HTTP/1.1"));
        // MQTT CONNECT 首字节 0x10 也不误判
        assert!(!looks_like_tls(&[0x10, 0x0e, 0x00, 0x04]));
        // TLS 应用数据（0x17）不是 ClientHello 但 looks_like_tls 命中
        assert!(looks_like_tls(&[0x17, 0x03, 0x03, 0x00, 0x10]));
        assert!(probe_client_hello(&[0x17, 0x03, 0x03, 0x00, 0x10]).is_none());
    }
}
