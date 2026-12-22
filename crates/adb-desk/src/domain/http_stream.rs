// HTTP 流解析（第十一阶段 M4：被动抓包方向的增量解析）。
//
// 与代理模式（proxy_service 的请求-响应转发环）不同，被动捕获拿到的是
// TCP 重组后的单向字节流（上行流 = 客户端发出的一个或多个请求；下行流 =
// 服务端响应），需要独立的增量解析器：
// - keep-alive 多报文：同一流上连续解析（粘包）；
// - 分片：报文跨多次 feed 到达（拆包）；
// - **中途接入重同步**（真机取证确认的核心场景）：tcpdump 启动时连接
//   早已建立，流首可能是半个报文——扫描已知报文起始特征（请求方法 /
//   "HTTP/1."）重新同步，跳过的字节计数如实可观测，不伪装完整。
//
// 复用 net_capture 的 httparse 头解析与 ChunkedDecoder（单一实现，
// 总指令 1.8）。纯函数无 gpui 依赖，可独立单测。

use crate::domain::net_capture::{
    header_get, is_chunked, parse_request_head, parse_response_head, ChunkedDecoder, HeaderList,
    REQUEST_HEAD_LIMIT,
};

/// EOF 界定响应体的累积上限（无 Content-Length 时防失控；被动抓包
/// 可能多流并发，比代理 MAX_BODY 收紧一档）。
const MAX_EOF_BODY: usize = 8 * 1024 * 1024;

/// 解析出的 HTTP 报文（请求/响应统一容器，服务层按流配对）。
#[derive(Debug, Clone, PartialEq)]
pub enum HttpStreamMessage {
    Request {
        method: String,
        /// 请求目标（被动捕获恒为 origin-form path?query）
        target: String,
        headers: HeaderList,
        /// 请求体（原始字节；解码展示由记录层 decode_http_body 统一处理）
        body: Vec<u8>,
    },
    Response {
        status: u16,
        headers: HeaderList,
        body: Vec<u8>,
        /// body 以 EOF/FIN 界定（无 Content-Length 且非 chunked；服务层
        /// 在流关闭时调 finish() 才产出该报文）
        eof_delimited: bool,
    },
}

/// 流角色（决定 head 解析与重同步特征）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpStreamRole {
    /// 上行流：解析请求（特征 = 已知方法前缀）
    Request,
    /// 下行流：解析响应（特征 = "HTTP/1."）
    Response,
}

/// 请求方法前缀特征（重同步扫描用；覆盖 HTTP 常用方法）。
const METHOD_PREFIXES: &[&str] = &[
    "GET ", "POST ", "PUT ", "DELETE ", "HEAD ", "PATCH ", "OPTIONS ", "TRACE ", "CONNECT ",
];

/// 单向 HTTP 流增量解析器。
#[derive(Debug)]
pub struct HttpStreamParser {
    role: HttpStreamRole,
    buf: Vec<u8>,
    /// 是否已同步到有效报文起点（false 时持续扫描特征）
    synced: bool,
    /// 重同步跳过的字节数（中途接入的可观测量）
    pub resync_skips: u64,
    /// EOF 界定的响应暂存（等待 finish()）
    eof_pending: Option<(u16, HeaderList, Vec<u8>)>,
    /// 解析放弃（重同步失败次数过多/缓冲超限；流不再可用）
    abandoned: bool,
}

impl HttpStreamParser {
    pub fn new(role: HttpStreamRole) -> Self {
        Self {
            role,
            buf: Vec::new(),
            synced: false,
            resync_skips: 0,
            eof_pending: None,
            abandoned: false,
        }
    }

    /// 喂入重组后的有序字节，返回本次解析出的完整报文（可能多条=keep-alive）。
    pub fn feed(&mut self, data: &[u8]) -> Vec<HttpStreamMessage> {
        if self.abandoned {
            return Vec::new();
        }
        // EOF 界定模式：响应 head 已解析，body 持续累积到 finish()
        // （EOF 界定 = connection close 语义，必是流上最后一个报文）
        if let Some((_status, _headers, body)) = self.eof_pending.as_mut() {
            if body.len() < MAX_EOF_BODY {
                let take = (MAX_EOF_BODY - body.len()).min(data.len());
                body.extend_from_slice(&data[..take]);
            }
            return Vec::new();
        }
        self.buf.extend_from_slice(data);
        let mut out = Vec::new();
        loop {
            if !self.synced && !self.try_sync() {
                break;
            }
            match self.try_parse_one() {
                Step::Message(msg, consumed) => {
                    self.buf.drain(..consumed);
                    out.push(msg);
                }
                Step::EofPending(status, headers, consumed) => {
                    // 无长度界定的响应：head 已消费，剩余 buf 是 body 前缀，
                    // 转入 EOF 累积模式（后续 feed 只追加，finish() 产出）
                    self.buf.drain(..consumed);
                    let body_prefix = std::mem::take(&mut self.buf);
                    self.eof_pending = Some((status, headers, body_prefix));
                    break;
                }
                Step::NeedMore => break,
                Step::Invalid => {
                    // head 解析失败：失去同步，重新扫描
                    self.synced = false;
                    if !self.buf.is_empty() {
                        self.buf.remove(0);
                        self.resync_skips += 1;
                    }
                    if self.resync_skips > REQUEST_HEAD_LIMIT as u64 {
                        self.abandoned = true;
                        break;
                    }
                }
            }
        }
        out
    }

    /// 流关闭（FIN/RST/抓包停止）：冲刷 EOF 界定的暂存响应。
    pub fn finish(&mut self) -> Vec<HttpStreamMessage> {
        let mut out = Vec::new();
        if let Some((status, headers, body)) = self.eof_pending.take() {
            out.push(HttpStreamMessage::Response {
                status,
                headers,
                body,
                eof_delimited: true,
            });
        }
        out
    }

    /// 重同步：扫描 buf 中首个有效报文特征，跳过之前的字节。
    /// 返回是否已同步（false = 特征未出现，等更多数据或放弃）。
    fn try_sync(&mut self) -> bool {
        let text = String::from_utf8_lossy(&self.buf[..self.buf.len().min(64)]);
        let found = match self.role {
            HttpStreamRole::Request => METHOD_PREFIXES.iter().any(|m| text.starts_with(m)),
            HttpStreamRole::Response => text.starts_with("HTTP/1."),
        };
        if found {
            self.synced = true;
            return true;
        }
        // 特征不在开头：逐字节前扫（限定扫描窗口，防大缓冲全扫 O(n²)）
        let scan_limit = self.buf.len().min(REQUEST_HEAD_LIMIT);
        for i in 1..scan_limit {
            let t = String::from_utf8_lossy(&self.buf[i..(i + 16).min(self.buf.len())]);
            let hit = match self.role {
                HttpStreamRole::Request => METHOD_PREFIXES.iter().any(|m| t.starts_with(m)),
                HttpStreamRole::Response => t.starts_with("HTTP/1."),
            };
            if hit {
                self.resync_skips += i as u64;
                self.buf.drain(..i);
                self.synced = true;
                return true;
            }
        }
        // 整个窗口都没有特征：若缓冲已超上限则放弃，否则等待更多数据
        if self.buf.len() > REQUEST_HEAD_LIMIT {
            self.resync_skips += self.buf.len() as u64;
            self.buf.clear();
            self.abandoned = true;
        }
        false
    }

    fn try_parse_one(&self) -> Step {
        match self.role {
            HttpStreamRole::Request => self.try_parse_request(),
            HttpStreamRole::Response => self.try_parse_response(),
        }
    }

    fn try_parse_request(&self) -> Step {
        if self.buf.len() > REQUEST_HEAD_LIMIT {
            return Step::Invalid;
        }
        let Some(head) = parse_request_head(&self.buf) else {
            // 不完整：需更多数据；但若缓冲超头限仍未完整则失效
            return if self.buf.len() > REQUEST_HEAD_LIMIT {
                Step::Invalid
            } else {
                Step::NeedMore
            };
        };
        let body_region = &self.buf[head.head_len..];
        match body_extent(&head.headers, body_region) {
            BodyExtent::Complete(len) => {
                if body_region.len() < len {
                    return Step::NeedMore;
                }
                Step::Message(
                    HttpStreamMessage::Request {
                        method: head.method,
                        target: head.target,
                        headers: head.headers,
                        body: body_region[..len].to_vec(),
                    },
                    head.head_len + len,
                )
            }
            BodyExtent::Chunked => {
                let mut d = ChunkedDecoder::new();
                d.advance(body_region);
                if !d.is_finished() {
                    return Step::NeedMore;
                }
                let payload = d.payload().map(|p| p.to_vec()).unwrap_or_default();
                // 精确消费位置（帧结束后的 pipelined 数据留给下一轮解析）
                Step::Message(
                    HttpStreamMessage::Request {
                        method: head.method,
                        target: head.target,
                        headers: head.headers,
                        body: payload,
                    },
                    head.head_len + d.consumed_len(),
                )
            }
            BodyExtent::Eof => {
                // 请求无长度声明视为无体（请求必有长度或无体；EOF 语义
                // 只属于响应）
                Step::Message(
                    HttpStreamMessage::Request {
                        method: head.method,
                        target: head.target,
                        headers: head.headers,
                        body: Vec::new(),
                    },
                    head.head_len,
                )
            }
            BodyExtent::Malformed => Step::Invalid,
        }
    }

    fn try_parse_response(&self) -> Step {
        if self.buf.len() > REQUEST_HEAD_LIMIT {
            return Step::Invalid;
        }
        let Some(head) = parse_response_head(&self.buf) else {
            return if self.buf.len() > REQUEST_HEAD_LIMIT {
                Step::Invalid
            } else {
                Step::NeedMore
            };
        };
        let body_region = &self.buf[head.head_len..];
        // 204/304/1xx 无体
        let no_body_status = head.status == 204 || head.status == 304 || (100..200).contains(&head.status);
        if no_body_status {
            return Step::Message(
                HttpStreamMessage::Response {
                    status: head.status,
                    headers: head.headers,
                    body: Vec::new(),
                    eof_delimited: false,
                },
                head.head_len,
            );
        }
        match body_extent(&head.headers, body_region) {
            BodyExtent::Complete(len) => {
                if body_region.len() < len {
                    return Step::NeedMore;
                }
                Step::Message(
                    HttpStreamMessage::Response {
                        status: head.status,
                        headers: head.headers,
                        body: body_region[..len].to_vec(),
                        eof_delimited: false,
                    },
                    head.head_len + len,
                )
            }
            BodyExtent::Chunked => {
                let mut d = ChunkedDecoder::new();
                d.advance(body_region);
                if !d.is_finished() {
                    return Step::NeedMore;
                }
                let payload = d.payload().map(|p| p.to_vec()).unwrap_or_default();
                Step::Message(
                    HttpStreamMessage::Response {
                        status: head.status,
                        headers: head.headers,
                        body: payload,
                        eof_delimited: false,
                    },
                    head.head_len + d.consumed_len(),
                )
            }
            BodyExtent::Eof => Step::EofPending(head.status, head.headers, head.head_len),
            BodyExtent::Malformed => Step::Invalid,
        }
    }
}

enum Step {
    Message(HttpStreamMessage, usize),
    /// 响应 head 已解析但 body 以 EOF 界定（feed 不产出，finish() 冲刷）
    EofPending(u16, HeaderList, usize),
    NeedMore,
    Invalid,
}

/// body 范围判定（复用 net_capture 的头工具，单一实现）。
enum BodyExtent {
    /// Content-Length 界定（长度）
    Complete(usize),
    /// chunked 界定
    Chunked,
    /// 无长度声明（EOF/FIN 界定）
    Eof,
    /// 头非法（如 Content-Length 非数字）
    Malformed,
}

fn body_extent(headers: &HeaderList, _body_region: &[u8]) -> BodyExtent {
    if is_chunked(headers) {
        return BodyExtent::Chunked;
    }
    match header_get(headers, "content-length") {
        Some(v) => match v.trim().parse::<usize>() {
            Ok(len) => BodyExtent::Complete(len),
            Err(_) => BodyExtent::Malformed,
        },
        None => BodyExtent::Eof,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 请求解析_完整与keepalive() {
        let mut p = HttpStreamParser::new(HttpStreamRole::Request);
        let msgs = p.feed(b"GET /api/v24/device/getBedNums?data=%7B%7D HTTP/1.1\r\nHost: 172.16.14.170\r\n\r\n");
        assert_eq!(msgs.len(), 1);
        match &msgs[0] {
            HttpStreamMessage::Request { method, target, headers, body } => {
                assert_eq!(method, "GET");
                assert_eq!(target, "/api/v24/device/getBedNums?data=%7B%7D");
                assert!(headers.iter().any(|(n, v)| n == "Host" && v == "172.16.14.170"));
                assert!(body.is_empty());
            }
            _ => panic!("应为请求"),
        }
        // keep-alive 第二个请求（粘包：一次喂入两个）
        let msgs2 = p.feed(
            b"POST /submit HTTP/1.1\r\nContent-Length: 5\r\n\r\nhelloGET /next HTTP/1.1\r\n\r\n",
        );
        assert_eq!(msgs2.len(), 2);
        match &msgs2[0] {
            HttpStreamMessage::Request { method, body, .. } => {
                assert_eq!(method, "POST");
                assert_eq!(body, b"hello");
            }
            _ => panic!(),
        }
        match &msgs2[1] {
            HttpStreamMessage::Request { target, .. } => assert_eq!(target, "/next"),
            _ => panic!(),
        }
    }

    #[test]
    fn 请求分片_跨feed拼接() {
        let mut p = HttpStreamParser::new(HttpStreamRole::Request);
        assert!(p.feed(b"GET /a HTTP/1.1\r\nHost: x\r\nCon").is_empty());
        assert!(p.feed(b"tent-Length: 3\r\n\r\nab").is_empty());
        let msgs = p.feed(b"c");
        assert_eq!(msgs.len(), 1);
        match &msgs[0] {
            HttpStreamMessage::Request { body, .. } => assert_eq!(body, b"abc"),
            _ => panic!(),
        }
    }

    #[test]
    fn 响应解析_长度界定与chunked() {
        let mut p = HttpStreamParser::new(HttpStreamRole::Response);
        let msgs = p.feed(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}");
        assert_eq!(msgs.len(), 1);
        match &msgs[0] {
            HttpStreamMessage::Response { status, body, .. } => {
                assert_eq!(*status, 200);
                assert_eq!(body, b"{}");
            }
            _ => panic!(),
        }
        // chunked 响应
        let msgs2 = p.feed(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n\r\n",
        );
        assert_eq!(msgs2.len(), 1);
        match &msgs2[0] {
            HttpStreamMessage::Response { body, .. } => assert_eq!(body, b"hello"),
            _ => panic!(),
        }
    }

    #[test]
    fn 响应_eof界定_finish冲刷() {
        let mut p = HttpStreamParser::new(HttpStreamRole::Response);
        // 无 Content-Length 非 chunked → EOF 界定，feed 不产出
        assert!(p.feed(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\nbody-part1").is_empty());
        assert!(p.feed(b"-part2").is_empty());
        let msgs = p.finish();
        assert_eq!(msgs.len(), 1);
        match &msgs[0] {
            HttpStreamMessage::Response { body, eof_delimited, .. } => {
                assert_eq!(body, b"body-part1-part2");
                assert!(*eof_delimited);
            }
            _ => panic!(),
        }
    }

    #[test]
    fn 中途接入_垃圾前缀重同步() {
        let mut p = HttpStreamParser::new(HttpStreamRole::Request);
        // 流首是上个报文的 body 尾巴（真机取证：seq 4045721900 中途接入）
        let mut wire = Vec::from(&b"\x1f\x8b\x08\x00garbage-tail\r\n"[..]);
        wire.extend_from_slice(b"GET /real HTTP/1.1\r\nHost: a\r\n\r\n");
        let msgs = p.feed(&wire);
        assert_eq!(msgs.len(), 1);
        match &msgs[0] {
            HttpStreamMessage::Request { target, .. } => assert_eq!(target, "/real"),
            _ => panic!(),
        }
        assert!(p.resync_skips > 0, "应记录跳过字节");
    }

    #[test]
    fn 重同步_响应特征() {
        let mut p = HttpStreamParser::new(HttpStreamRole::Response);
        let mut wire = Vec::from(&b"junk-junk"[..]);
        wire.extend_from_slice(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
        let msgs = p.feed(&wire);
        assert_eq!(msgs.len(), 1);
        match &msgs[0] {
            HttpStreamMessage::Response { status, .. } => assert_eq!(*status, 404),
            _ => panic!(),
        }
    }

    #[test]
    fn 二〇四无体响应() {
        let mut p = HttpStreamParser::new(HttpStreamRole::Response);
        let msgs = p.feed(b"HTTP/1.1 204 No Content\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\nx");
        assert_eq!(msgs.len(), 2);
        match &msgs[0] {
            HttpStreamMessage::Response { status, body, .. } => {
                assert_eq!(*status, 204);
                assert!(body.is_empty());
            }
            _ => panic!(),
        }
    }

    #[test]
    fn 非法头重同步不死循环() {
        let mut p = HttpStreamParser::new(HttpStreamRole::Response);
        // Content-Length 非法 → Invalid → 重同步扫描
        let mut wire = Vec::from(&b"HTTP/1.1 200 OK\r\nContent-Length: abc\r\n\r\n"[..]);
        wire.extend_from_slice(b"HTTP/1.1 500 Err\r\nContent-Length: 0\r\n\r\n");
        let msgs = p.feed(&wire);
        assert!(msgs.iter().any(|m| matches!(m, HttpStreamMessage::Response { status: 500, .. })));
    }

    #[test]
    fn chunked后接pipelined报文不吞() {
        // 回归：chunked 消费长度必须用解码器精确位置（consumed_len），
        // 拿整个缓冲当消费会把后续 pipelined 报文吞掉
        let mut p = HttpStreamParser::new(HttpStreamRole::Response);
        let msgs = p.feed(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n\r\nHTTP/1.1 201 Created\r\nContent-Length: 2\r\n\r\nok",
        );
        assert_eq!(msgs.len(), 2);
        match &msgs[0] {
            HttpStreamMessage::Response { status, body, .. } => {
                assert_eq!(*status, 200);
                assert_eq!(body, b"hello");
            }
            _ => panic!(),
        }
        match &msgs[1] {
            HttpStreamMessage::Response { status, body, .. } => {
                assert_eq!(*status, 201);
                assert_eq!(body, b"ok");
            }
            _ => panic!(),
        }
    }
}
