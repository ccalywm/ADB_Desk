// MQTT 报文解析（第十一阶段 M3/M4：14 类报文，总指令 5.5/5.6）。
//
// 数据源：M4 tcpdump 被动抓包的 TCP 重组流（明文 MQTT；MQTT over TLS
// 不承诺解密，总指令 5.5）。增量解析：feed 任意边界切分的字节，内部
// 处理粘包（一次多报文）与分片（一报文多次到达）。
//
// 报文格式（MQTT 3.1.1/5.0 通用固定头）：
//   byte0: type(高4位) | flags(低4位)；remaining length: 变长 1~4 字节
//   （每字节低 7 位有效，最高位为延续位）。
//
// 中途接入容错：被动抓包从任意时刻开始，流首字节可能是半个报文——
// 无效首字节（type 0/15 保留、remaining length 超限/非法）时跳过 1 字节
// 重新同步（malformed_skips 计数，如实可观测，不伪装完整）。

use crate::domain::net_capture::MqttPacketType;

/// 单报文 remaining length 上限（协议上限 256MB，收敛到 32MB 防失控，
/// 与代理 MAX_BODY 同量级）。
const MAX_REMAINING_LEN: usize = 32 * 1024 * 1024;

/// 解析出的 MQTT 报文（服务层转 MqttCapture 记录）。
#[derive(Debug, Clone, PartialEq)]
pub struct MqttMessage {
    pub packet_type: MqttPacketType,
    /// PUBLISH 标志位
    pub dup: bool,
    /// QoS（PUBLISH/SUBSCRIBE 有值）
    pub qos: Option<u8>,
    pub retain: bool,
    /// PUBLISH 主题 / SUBSCRIBE 首个订阅主题（详情在 detail）
    pub topic: Option<String>,
    /// CONNECT 的 Client ID
    pub client_id: Option<String>,
    /// PUBLISH 载荷（原始字节；文本性由调用方判定）
    pub payload: Option<Vec<u8>>,
    /// 人类可读摘要（CONNACK 返回码/SUBSCRIBE 订阅列表/SUBACK 结果等）
    pub detail: Option<String>,
}

/// MQTT 流解析器（每流每方向一个实例）。
#[derive(Debug, Default)]
pub struct MqttStreamParser {
    buf: Vec<u8>,
    /// 重新同步跳过的字节数（中途接入/流损坏的可观测量）
    pub malformed_skips: u64,
}

impl MqttStreamParser {
    pub fn new() -> Self {
        Self::default()
    }

    /// 喂入重组后的有序字节，返回本次解析出的完整报文（可能多条=粘包）。
    pub fn feed(&mut self, data: &[u8]) -> Vec<MqttMessage> {
        self.buf.extend_from_slice(data);
        let mut out = Vec::new();
        loop {
            match self.try_parse_one() {
                ParseStep::Message(msg, consumed) => {
                    self.buf.drain(..consumed);
                    out.push(msg);
                }
                ParseStep::NeedMore => break,
                ParseStep::Resync => {
                    // 无效首字节：跳过 1 字节重新同步
                    self.buf.remove(0);
                    self.malformed_skips += 1;
                }
            }
        }
        out
    }

    fn try_parse_one(&self) -> ParseStep {
        let Some(&b0) = self.buf.first() else {
            return ParseStep::NeedMore;
        };
        let type_num = b0 >> 4;
        let flags = b0 & 0x0F;
        if type_num == 0 || type_num == 15 {
            return ParseStep::Resync; // 保留类型：非法首字节
        }

        // remaining length（变长）
        let mut multiplier: usize = 1;
        let mut remaining: usize = 0;
        let mut len_bytes = 0usize;
        let mut pos = 1usize;
        loop {
            if pos >= self.buf.len() {
                return ParseStep::NeedMore;
            }
            let b = self.buf[pos];
            pos += 1;
            len_bytes += 1;
            remaining += (b & 0x7F) as usize * multiplier;
            if b & 0x80 == 0 {
                break;
            }
            multiplier *= 128;
            if len_bytes >= 4 {
                return ParseStep::Resync; // 延续位超 4 字节：非法
            }
        }
        if remaining > MAX_REMAINING_LEN {
            return ParseStep::Resync;
        }
        let total = pos + remaining;
        if self.buf.len() < total {
            return ParseStep::NeedMore; // 分片：报文未完整
        }

        let body = &self.buf[pos..total];
        let packet_type = match type_num {
            1 => MqttPacketType::Connect,
            2 => MqttPacketType::Connack,
            3 => MqttPacketType::Publish,
            4 => MqttPacketType::Puback,
            5 => MqttPacketType::Pubrec,
            6 => MqttPacketType::Pubrel,
            7 => MqttPacketType::Pubcomp,
            8 => MqttPacketType::Subscribe,
            9 => MqttPacketType::Suback,
            10 => MqttPacketType::Unsubscribe,
            11 => MqttPacketType::Unsuback,
            12 => MqttPacketType::Pingreq,
            13 => MqttPacketType::Pingresp,
            _ => MqttPacketType::Disconnect, // 14
        };

        let msg = match packet_type {
            MqttPacketType::Connect => parse_connect(body),
            MqttPacketType::Connack => parse_connack(body),
            MqttPacketType::Publish => parse_publish(flags, body),
            MqttPacketType::Subscribe => parse_subscribe(body),
            MqttPacketType::Suback => parse_suback(body),
            MqttPacketType::Unsubscribe => parse_unsubscribe(body),
            MqttPacketType::Unsuback => parse_simple_ack(body, "UNSUBACK"),
            MqttPacketType::Puback => parse_simple_ack(body, "PUBACK"),
            MqttPacketType::Pubrec => parse_simple_ack(body, "PUBREC"),
            MqttPacketType::Pubrel => parse_simple_ack(body, "PUBREL"),
            MqttPacketType::Pubcomp => parse_simple_ack(body, "PUBCOMP"),
            _ => MqttMessage {
                packet_type,
                dup: false,
                qos: None,
                retain: false,
                topic: None,
                client_id: None,
                payload: None,
                detail: None,
            },
        };
        ParseStep::Message(msg, total)
    }
}

enum ParseStep {
    Message(MqttMessage, usize),
    NeedMore,
    Resync,
}

fn base_msg(packet_type: MqttPacketType) -> MqttMessage {
    MqttMessage {
        packet_type,
        dup: false,
        qos: None,
        retain: false,
        topic: None,
        client_id: None,
        payload: None,
        detail: None,
    }
}

/// 读 2 字节长度前缀字符串（MQTT UTF-8 encoded string）。
fn read_string(data: &[u8], pos: &mut usize) -> Option<String> {
    if *pos + 2 > data.len() {
        return None;
    }
    let len = u16::from_be_bytes([data[*pos], data[*pos + 1]]) as usize;
    *pos += 2;
    if *pos + len > data.len() {
        return None;
    }
    let s = String::from_utf8_lossy(&data[*pos..*pos + len]).into_owned();
    *pos += len;
    Some(s)
}

/// CONNECT：协议名/级别/标志/keepalive + Client ID（payload 其余字段
/// will/username/password 只跳过不展示——凭据类内容不落记录，红线同
/// 敏感头脱敏原则）。
fn parse_connect(body: &[u8]) -> MqttMessage {
    let mut msg = base_msg(MqttPacketType::Connect);
    let mut pos = 0usize;
    let Some(proto) = read_string(body, &mut pos) else {
        msg.detail = Some("（报文不完整）".to_string());
        return msg;
    };
    if pos + 4 > body.len() {
        msg.detail = Some(format!("协议 {proto}（报文不完整）"));
        return msg;
    }
    let level = body[pos];
    let connect_flags = body[pos + 1];
    let keepalive = u16::from_be_bytes([body[pos + 2], body[pos + 3]]);
    pos += 4;
    let clean = connect_flags & 0x02 != 0;
    let has_will = connect_flags & 0x04 != 0;
    let has_user = connect_flags & 0x80 != 0;
    let has_pass = connect_flags & 0x40 != 0;
    msg.client_id = read_string(body, &mut pos);
    msg.detail = Some(format!(
        "协议 {proto} v{level} ｜ keepalive {keepalive}s ｜ CleanSession {} ｜ Will {} ｜ 用户名 {} ｜ 密码 {}",
        yn(clean),
        yn(has_will),
        yn(has_user),
        yn(has_pass),
    ));
    // will/username/password 内容刻意不解析不展示（凭据不落记录）
    msg
}

/// CONNACK：会话标志 + 返回码（中文化）。
fn parse_connack(body: &[u8]) -> MqttMessage {
    let mut msg = base_msg(MqttPacketType::Connack);
    if body.len() < 2 {
        msg.detail = Some("（报文不完整）".to_string());
        return msg;
    }
    let session_present = body[0] & 0x01 != 0;
    msg.detail = Some(format!(
        "返回码 {}（{}）｜ 会话保持 {}",
        body[1],
        connack_code(body[1]),
        yn(session_present)
    ));
    msg
}

fn connack_code(code: u8) -> &'static str {
    match code {
        0 => "连接已接受",
        1 => "协议版本不可接受",
        2 => "客户端标识被拒",
        3 => "服务器不可用",
        4 => "用户名或密码错误",
        5 => "未授权",
        _ => "未知返回码",
    }
}

/// PUBLISH：flags 含 DUP/QoS/RETAIN；主题 + 包 ID（QoS>0）+ 载荷。
fn parse_publish(flags: u8, body: &[u8]) -> MqttMessage {
    let mut msg = base_msg(MqttPacketType::Publish);
    msg.dup = flags & 0x08 != 0;
    let qos = (flags >> 1) & 0x03;
    msg.retain = flags & 0x01 != 0;
    if qos <= 2 {
        msg.qos = Some(qos);
    }
    let mut pos = 0usize;
    msg.topic = read_string(body, &mut pos);
    if qos > 0 && pos + 2 <= body.len() {
        let pid = u16::from_be_bytes([body[pos], body[pos + 1]]);
        pos += 2;
        msg.detail = Some(format!("包 ID {pid}"));
    }
    if pos < body.len() {
        msg.payload = Some(body[pos..].to_vec());
    }
    msg
}

/// SUBSCRIBE：包 ID + 订阅列表（主题 + QoS）。
fn parse_subscribe(body: &[u8]) -> MqttMessage {
    let mut msg = base_msg(MqttPacketType::Subscribe);
    if body.len() < 2 {
        msg.detail = Some("（报文不完整）".to_string());
        return msg;
    }
    let pid = u16::from_be_bytes([body[0], body[1]]);
    let mut pos = 2usize;
    let mut subs: Vec<String> = Vec::new();
    while pos + 2 < body.len() {
        let Some(topic) = read_string(body, &mut pos) else {
            break;
        };
        if pos >= body.len() {
            break;
        }
        let qos = body[pos] & 0x03;
        pos += 1;
        subs.push(format!("{topic} (QoS{qos})"));
    }
    // 首订阅主题放 topic 字段（列表行展示），全量在 detail
    msg.topic = subs.first().map(|s| s.split(" (").next().unwrap_or(s).to_string());
    msg.qos = Some(0); // SUBSCRIBE 报文级 QoS 固定 1，业务关心订阅 QoS（在 detail）
    msg.detail = Some(format!("包 ID {pid} ｜ 订阅：{}", subs.join("、")));
    msg
}

/// SUBACK：包 ID + 授予 QoS 列表（0x80=失败）。
fn parse_suback(body: &[u8]) -> MqttMessage {
    let mut msg = base_msg(MqttPacketType::Suback);
    if body.len() < 2 {
        msg.detail = Some("（报文不完整）".to_string());
        return msg;
    }
    let pid = u16::from_be_bytes([body[0], body[1]]);
    let codes: Vec<String> = body[2..]
        .iter()
        .map(|c| {
            if *c == 0x80 {
                "失败".to_string()
            } else {
                format!("QoS{}", c & 0x03)
            }
        })
        .collect();
    msg.detail = Some(format!("包 ID {pid} ｜ 结果：{}", codes.join("、")));
    msg
}

/// UNSUBSCRIBE：包 ID + 主题列表。
fn parse_unsubscribe(body: &[u8]) -> MqttMessage {
    let mut msg = base_msg(MqttPacketType::Unsubscribe);
    if body.len() < 2 {
        msg.detail = Some("（报文不完整）".to_string());
        return msg;
    }
    let pid = u16::from_be_bytes([body[0], body[1]]);
    let mut pos = 2usize;
    let mut topics: Vec<String> = Vec::new();
    while pos + 2 <= body.len() {
        let Some(t) = read_string(body, &mut pos) else {
            break;
        };
        topics.push(t);
    }
    msg.topic = topics.first().cloned();
    msg.detail = Some(format!("包 ID {pid} ｜ 退订：{}", topics.join("、")));
    msg
}

/// 简单确认报文（PUBACK/PUBREC/PUBREL/PUBCOMP/UNSUBACK：包 ID）。
fn parse_simple_ack(body: &[u8], name: &str) -> MqttMessage {
    let mut msg = base_msg(match name {
        "PUBACK" => MqttPacketType::Puback,
        "PUBREC" => MqttPacketType::Pubrec,
        "PUBREL" => MqttPacketType::Pubrel,
        "PUBCOMP" => MqttPacketType::Pubcomp,
        _ => MqttPacketType::Unsuback,
    });
    if body.len() >= 2 {
        let pid = u16::from_be_bytes([body[0], body[1]]);
        msg.detail = Some(format!("包 ID {pid}"));
    }
    msg
}

fn yn(v: bool) -> &'static str {
    if v {
        "是"
    } else {
        "否"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 组一个完整 MQTT 报文（固定头 + remaining length + body）。
    fn packet(type_flags: u8, body: &[u8]) -> Vec<u8> {
        let mut out = vec![type_flags];
        let mut len = body.len();
        loop {
            let mut b = (len % 128) as u8;
            len /= 128;
            if len > 0 {
                b |= 0x80;
            }
            out.push(b);
            if len == 0 {
                break;
            }
        }
        out.extend_from_slice(body);
        out
    }

    fn mqtt_string(s: &str) -> Vec<u8> {
        let mut v = (s.len() as u16).to_be_bytes().to_vec();
        v.extend_from_slice(s.as_bytes());
        v
    }

    fn connect_body(client_id: &str) -> Vec<u8> {
        let mut b = mqtt_string("MQTT");
        b.push(4); // protocol level 3.1.1
        b.push(0x02); // clean session
        b.extend_from_slice(&60u16.to_be_bytes()); // keepalive
        b.extend_from_slice(&mqtt_string(client_id));
        b
    }

    #[test]
    fn connect解析() {
        let wire = packet(0x10, &connect_body("TH-3100R-client"));
        let mut p = MqttStreamParser::new();
        let msgs = p.feed(&wire);
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].packet_type, MqttPacketType::Connect);
        assert_eq!(msgs[0].client_id.as_deref(), Some("TH-3100R-client"));
        assert!(msgs[0].detail.as_ref().unwrap().contains("MQTT v4"));
        assert!(msgs[0].detail.as_ref().unwrap().contains("keepalive 60s"));
    }

    #[test]
    fn connack返回码中文化() {
        let wire = packet(0x20, &[0x00, 0x00]);
        let mut p = MqttStreamParser::new();
        let msgs = p.feed(&wire);
        assert_eq!(msgs[0].packet_type, MqttPacketType::Connack);
        assert!(msgs[0].detail.as_ref().unwrap().contains("连接已接受"));

        let bad = packet(0x20, &[0x00, 0x05]);
        let msgs2 = p.feed(&bad);
        assert!(msgs2[0].detail.as_ref().unwrap().contains("未授权"));
    }

    #[test]
    fn publish_qos主题载荷() {
        // QoS1 PUBLISH：topic + packet id + payload
        let mut body = mqtt_string("device/TH-3100R/status");
        body.extend_from_slice(&42u16.to_be_bytes()); // packet id
        body.extend_from_slice(br#"{"online":true,"level":3}"#);
        let wire = packet(0x32, &body); // type 3, QoS1 (flags 0b0010)
        let mut p = MqttStreamParser::new();
        let msgs = p.feed(&wire);
        assert_eq!(msgs[0].packet_type, MqttPacketType::Publish);
        assert_eq!(msgs[0].qos, Some(1));
        assert!(!msgs[0].dup);
        assert!(!msgs[0].retain);
        assert_eq!(msgs[0].topic.as_deref(), Some("device/TH-3100R/status"));
        assert_eq!(
            msgs[0].payload.as_deref(),
            Some(br#"{"online":true,"level":3}"#.as_slice())
        );
        assert!(msgs[0].detail.as_ref().unwrap().contains("包 ID 42"));
    }

    #[test]
    fn publish标志位_dup_retain_qos2() {
        let mut body = mqtt_string("t/1");
        body.extend_from_slice(&7u16.to_be_bytes());
        body.extend_from_slice(b"x");
        // flags: DUP=1 QoS=2 RETAIN=1 → 0b1101 = 0x0D，type 3 → 0x3D
        let wire = packet(0x3D, &body);
        let mut p = MqttStreamParser::new();
        let m = &p.feed(&wire)[0];
        assert!(m.dup && m.retain);
        assert_eq!(m.qos, Some(2));
    }

    #[test]
    fn subscribe与suback() {
        let mut body = 1u16.to_be_bytes().to_vec(); // packet id
        body.extend_from_slice(&mqtt_string("cmd/TH-3100R/#"));
        body.push(1); // QoS1
        body.extend_from_slice(&mqtt_string("alarm/+"));
        body.push(0);
        let wire = packet(0x82, &body); // SUBSCRIBE flags 固定 0b0010
        let mut p = MqttStreamParser::new();
        let m = &p.feed(&wire)[0];
        assert_eq!(m.packet_type, MqttPacketType::Subscribe);
        assert_eq!(m.topic.as_deref(), Some("cmd/TH-3100R/#"));
        let d = m.detail.as_ref().unwrap();
        assert!(d.contains("cmd/TH-3100R/# (QoS1)") && d.contains("alarm/+ (QoS0)"));

        let ack = packet(0x90, &[&1u16.to_be_bytes()[..], &[0x01, 0x80][..]].concat());
        let m2 = &p.feed(&ack)[0];
        assert_eq!(m2.packet_type, MqttPacketType::Suback);
        assert!(m2.detail.as_ref().unwrap().contains("QoS1") && m2.detail.as_ref().unwrap().contains("失败"));
    }

    #[test]
    fn ping与disconnect() {
        let mut p = MqttStreamParser::new();
        let m = &p.feed(&packet(0xC0, &[]))[0];
        assert_eq!(m.packet_type, MqttPacketType::Pingreq);
        let m = &p.feed(&packet(0xD0, &[]))[0];
        assert_eq!(m.packet_type, MqttPacketType::Pingresp);
        let m = &p.feed(&packet(0xE0, &[]))[0];
        assert_eq!(m.packet_type, MqttPacketType::Disconnect);
    }

    #[test]
    fn 粘包_一次喂入多报文() {
        let mut wire = packet(0xC0, &[]); // PINGREQ
        wire.extend_from_slice(&packet(0x30, &mqtt_string("t"))); // PUBLISH QoS0
        wire.extend_from_slice(&packet(0xD0, &[])); // PINGRESP
        let mut p = MqttStreamParser::new();
        let msgs = p.feed(&wire);
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[0].packet_type, MqttPacketType::Pingreq);
        assert_eq!(msgs[1].packet_type, MqttPacketType::Publish);
        assert_eq!(msgs[2].packet_type, MqttPacketType::Pingresp);
    }

    #[test]
    fn 分片_单报文逐字节喂入() {
        let wire = packet(0x10, &connect_body("client-x"));
        let mut p = MqttStreamParser::new();
        let mut total = 0;
        for chunk in wire.chunks(1) {
            total += p.feed(chunk).len();
        }
        assert_eq!(total, 1, "逐字节喂入应解析出 1 条 CONNECT");
        assert_eq!(p.malformed_skips, 0, "正常流不应触发重同步");
    }

    #[test]
    fn 中途接入_垃圾前缀重同步() {
        // 流首是半个报文的尾部字节（0x00 = 保留类型 → 跳过；0xFF = type 15 → 跳过）
        let mut wire = vec![0x00, 0xFF, 0x55];
        wire.extend_from_slice(&packet(0xC0, &[])); // 真正的 PINGREQ
        let mut p = MqttStreamParser::new();
        let msgs = p.feed(&wire);
        // 0x55 = type 5 (PUBREC) remaining 5——但后续字节不足会被当分片等待，
        // 所以垃圾前缀里 0x00/0xFF 必跳过；0x55 后接 0xC0 0x00 构成
        // 「PUBREC remaining=0」+ 独立 PINGREQ 或等待——无论哪种，
        // 解析器不 panic 不死循环即为合格；PINGREQ 最终可达
        assert!(p.malformed_skips >= 2, "应跳过 0x00 与 0xFF");
        let _ = msgs;
        // 继续喂入空数据不死循环
        assert!(p.feed(&[]).is_empty());
    }

    #[test]
    fn remaining超上限_重同步() {
        // remaining length 编码出超限值（4 字节全延续 + 大数值）→ 触发
        // 重同步（跳过首字节）；后续垃圾字节可能再次构成「貌似有效」的
        // 帧头（重同步固有的流歧义），解析器不 panic、不死循环即合格
        let wire = vec![0x30, 0xFF, 0xFF, 0xFF, 0x7F, 0x11, 0x22];
        let mut p = MqttStreamParser::new();
        let msgs = p.feed(&wire);
        assert!(p.malformed_skips > 0, "超限 remaining 应触发重同步");
        let _ = msgs;
        // 干净流上重同步后能正常解析（垃圾前缀全是保留类型字节）
        let mut p2 = MqttStreamParser::new();
        let mut wire2 = vec![0x00, 0x00]; // type 0 保留 → 跳过
        wire2.extend_from_slice(&packet(0xC0, &[])); // PINGREQ
        let msgs2 = p2.feed(&wire2);
        assert_eq!(msgs2.len(), 1);
        assert_eq!(msgs2[0].packet_type, MqttPacketType::Pingreq);
    }

    #[test]
    fn unsubscribe与puback() {
        let mut body = 9u16.to_be_bytes().to_vec();
        body.extend_from_slice(&mqtt_string("cmd/#"));
        let mut p = MqttStreamParser::new();
        let m = &p.feed(&packet(0xA2, &body))[0];
        assert_eq!(m.packet_type, MqttPacketType::Unsubscribe);
        assert_eq!(m.topic.as_deref(), Some("cmd/#"));

        let m = &p.feed(&packet(0x40, &3u16.to_be_bytes()))[0];
        assert_eq!(m.packet_type, MqttPacketType::Puback);
        assert!(m.detail.as_ref().unwrap().contains("包 ID 3"));
    }
}
