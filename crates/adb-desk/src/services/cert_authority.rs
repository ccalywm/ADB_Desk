// CertAuthority：HTTPS MITM 本地证书颁发机构（第十一阶段 M2，D-032）。
//
// 职责（总指令 5.4）：
// - 本地根 CA 生成（rcgen + ring 后端，ECDSA P-256，与项目 rustls 同栈）；
//   首次运行生成并持久化到 config_dir/adb-desk-ca.{crt,key}（PEM），
//   重启复用（同一 CA，设备无需重复安装）；
// - 按域名（SNI）动态签发叶子证书，LRU 缓存（避免每连接重复签发）；
// - 导出 CA 证书 PEM/DER（供设备安装引导，总指令 5.4「证书导出」）；
// - 实现 rustls ResolvesServerCert：MITM 服务端按 ClientHello 的 SNI
//   实时返回对应叶子证书链（叶子 + CA）。
//
// 隐私/安全（总指令 5.2/5.9）：
// - CA 私钥仅本地保存，绝不上传（约束 3.5-5）；
// - 本 CA 仅用于本工具的 MITM 解密，UI 明确告知用户风险并需手动安装；
// - 不绕过 Certificate Pinning（Pinning 的 app 会握手失败，如实归类为
//   PinningFailed/HandshakeFailed，总指令 5.4）。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;

/// CA 主题名（固定常量——重启重建 Issuer 时必须与已签发证书一致，
/// 否则叶子证书的 AuthorityKeyIdentifier 不匹配）。
const CA_COMMON_NAME: &str = "ADB Desk Network Monitor CA";
const CA_ORG: &str = "ADB Desk";

/// 叶子证书缓存上限（LRU 简化为容量上限，超出清空——域名数量有限，
/// 清空代价低且防无界增长，约束 3.4-7）。
const LEAF_CACHE_LIMIT: usize = 256;

/// CA 加载/生成错误。
#[derive(Debug, thiserror::Error)]
pub enum CaError {
    #[error("生成 CA 密钥对失败：{0}")]
    KeyGen(String),
    #[error("生成 CA 证书失败：{0}")]
    CertGen(String),
    #[error("读取 CA 私钥失败：{0}")]
    LoadKey(String),
    #[error("写入 CA 文件失败：{0}")]
    Persist(String),
}

/// 本地根 CA（持有 Issuer 用于签发叶子证书）。
pub struct CertAuthority {
    /// 签发器（owns CA params + 私钥；'static 因 params 被 Cow::Owned 持有）
    issuer: Issuer<'static, KeyPair>,
    /// CA 证书 DER（构建叶子证书链时用）
    ca_der: CertificateDer<'static>,
    /// CA 证书 PEM（导出给设备安装）
    ca_pem: String,
    /// 叶子证书缓存：域名 → (证书链 DER, PKCS8 私钥 DER)
    leaf_cache: Mutex<HashMap<String, Arc<CertifiedKey>>>,
}

impl CertAuthority {
    /// 从指定目录加载 CA；不存在则生成并持久化。
    /// 文件：`<dir>/adb-desk-ca.crt`（PEM 证书）+ `<dir>/adb-desk-ca.key`（PEM 私钥）。
    pub fn load_or_create(dir: &Path) -> Result<Arc<Self>, CaError> {
        let cert_path = dir.join("adb-desk-ca.crt");
        let key_path = dir.join("adb-desk-ca.key");
        if cert_path.is_file() && key_path.is_file() {
            match Self::load(&cert_path, &key_path) {
                Ok(ca) => {
                    tracing::info!("已加载本地 CA：{}", cert_path.display());
                    return Ok(Arc::new(ca));
                }
                Err(err) => {
                    // 加载失败（文件损坏等）：重新生成覆盖，不阻塞功能
                    tracing::warn!("加载本地 CA 失败（{err}），将重新生成");
                }
            }
        }
        let ca = Self::generate()?;
        ca.persist(&cert_path, &key_path)?;
        tracing::info!("已生成本地 CA：{}", cert_path.display());
        Ok(Arc::new(ca))
    }

    /// 从 PEM 文件加载（证书 DER 经 pem 解析，私钥经 rcgen from_pem）。
    fn load(cert_path: &Path, key_path: &Path) -> Result<Self, CaError> {
        let cert_pem = std::fs::read_to_string(cert_path)
            .map_err(|err| CaError::LoadKey(format!("读取证书：{err}")))?;
        let key_pem = std::fs::read_to_string(key_path)
            .map_err(|err| CaError::LoadKey(format!("读取私钥：{err}")))?;
        Self::from_pem(&cert_pem, &key_pem)
    }

    /// 从 PEM 字符串重建（证书 DER 用于链，私钥重建 Issuer）。
    fn from_pem(cert_pem: &str, key_pem: &str) -> Result<Self, CaError> {
        // 解析证书 PEM → DER（不依赖 x509-parser feature，用 pem crate 已在 rcgen 传递引入；
        // 这里手工提取 PEM body 避免额外依赖——CA 证书是本工具自己生成的固定格式）
        let ca_der = pem_to_der(cert_pem, "CERTIFICATE")
            .ok_or_else(|| CaError::LoadKey("证书 PEM 解析失败".to_string()))?;
        let key_pair =
            KeyPair::from_pem(key_pem).map_err(|err| CaError::LoadKey(err.to_string()))?;
        // 重建 Issuer：DN/key_usages 用与生成时相同的确定性常量，
        // 保证新签发叶子的 AKI 与已安装 CA 一致
        let issuer = Issuer::new(build_ca_params(), key_pair);
        Ok(Self {
            issuer,
            ca_der: CertificateDer::from(ca_der),
            ca_pem: cert_pem.to_string(),
            leaf_cache: Mutex::new(HashMap::new()),
        })
    }

    /// 生成新 CA（ECDSA P-256，自签，有效期取 rcgen 默认 1975–4096）。
    fn generate() -> Result<Self, CaError> {
        let key_pair =
            KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)
                .map_err(|err| CaError::KeyGen(err.to_string()))?;
        // 同一份 params 先自签出证书（借 &self），再 move 进 Issuer——
        // 保证 CA 证书的 DN/key_usages 与后续签发叶子的 Issuer 完全一致
        let params = build_ca_params();
        let cert = params
            .self_signed(&key_pair)
            .map_err(|err| CaError::CertGen(err.to_string()))?;
        let ca_der = cert.der().clone();
        let ca_pem = cert.pem();
        let issuer = Issuer::new(params, key_pair);
        Ok(Self {
            issuer,
            ca_der,
            ca_pem,
            leaf_cache: Mutex::new(HashMap::new()),
        })
    }

    /// 持久化 CA 到磁盘（PEM 证书 + PEM 私钥；私钥仅本地，约束 3.5-5）。
    fn persist(&self, cert_path: &Path, key_path: &Path) -> Result<(), CaError> {
        if let Some(parent) = cert_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| CaError::Persist(format!("创建目录：{err}")))?;
        }
        std::fs::write(cert_path, self.ca_pem.as_bytes())
            .map_err(|err| CaError::Persist(format!("写证书：{err}")))?;
        let key_pem = self.issuer.key().serialize_pem();
        std::fs::write(key_path, key_pem.as_bytes())
            .map_err(|err| CaError::Persist(format!("写私钥：{err}")))?;
        Ok(())
    }

    /// CA 证书 PEM（设备安装引导用；Android「安装 CA 证书」接受 PEM/.crt）。
    pub fn ca_cert_pem(&self) -> &str {
        &self.ca_pem
    }

    /// 为域名签发叶子证书（缓存命中直接返回）。
    /// 返回 rustls CertifiedKey（证书链 [叶子, CA] + PKCS8 私钥）。
    fn cert_for(&self, server_name: &str) -> Option<Arc<CertifiedKey>> {
        // 缓存命中
        if let Ok(cache) = self.leaf_cache.lock() {
            if let Some(hit) = cache.get(server_name) {
                return Some(hit.clone());
            }
        }
        // 未命中：签发
        let certified = self.sign_leaf(server_name).ok()?;
        // 写缓存（超上限清空，防无界）
        if let Ok(mut cache) = self.leaf_cache.lock() {
            if cache.len() >= LEAF_CACHE_LIMIT {
                cache.clear();
            }
            cache.insert(server_name.to_string(), certified.clone());
        }
        Some(certified)
    }

    /// 实际签发叶子证书 + 组装 rustls CertifiedKey。
    fn sign_leaf(&self, server_name: &str) -> Result<Arc<CertifiedKey>, CaError> {
        let mut params = CertificateParams::new(vec![server_name.to_string()])
            .map_err(|err| CaError::CertGen(err.to_string()))?;
        params
            .distinguished_name
            .push(DnType::CommonName, server_name);
        params.use_authority_key_identifier_extension = true;
        params.key_usages.push(KeyUsagePurpose::DigitalSignature);
        params
            .extended_key_usages
            .push(ExtendedKeyUsagePurpose::ServerAuth);

        let leaf_key = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)
            .map_err(|err| CaError::KeyGen(err.to_string()))?;
        let leaf_cert = params
            .signed_by(&leaf_key, &self.issuer)
            .map_err(|err| CaError::CertGen(err.to_string()))?;

        // 证书链：叶子 + CA（rustls 要求首个为 end-entity）
        let chain = vec![leaf_cert.der().clone(), self.ca_der.clone()];
        let key_der = leaf_key.serialize_der();
        let private_key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key_der));

        // 用默认 provider（ring，启动时已 install_default）构建 CertifiedKey
        let provider = rustls::crypto::CryptoProvider::get_default().cloned().ok_or_else(|| {
            CaError::CertGen("rustls 默认加密后端未安装（应先于 CA 使用初始化）".to_string())
        })?;
        CertifiedKey::from_der(chain, private_key, &provider)
            .map(Arc::new)
            .map_err(|err| CaError::CertGen(format!("组装 rustls 证书失败：{err}")))
    }
}

impl ResolvesServerCert for CertAuthority {
    /// rustls 服务端按 ClientHello 的 SNI 动态返回叶子证书（MITM 核心）。
    fn resolve(&self, client_hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        let name = client_hello.server_name()?;
        self.cert_for(name)
    }
}

/// ResolvesServerCert 要求 Debug；Issuer/Mutex 内部无 Debug，手工简实现。
impl std::fmt::Debug for CertAuthority {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let cached = self
            .leaf_cache
            .lock()
            .map(|c| c.len())
            .unwrap_or(usize::MAX);
        f.debug_struct("CertAuthority")
            .field("ca", &CA_COMMON_NAME)
            .field("leaf_cache_len", &cached)
            .finish()
    }
}

/// 构建 CA 证书参数（确定性常量——生成与加载重建必须一致）。
fn build_ca_params() -> CertificateParams {
    let mut params =
        CertificateParams::new(Vec::<String>::new()).expect("空 SAN 的 CA 参数不会出错");
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params
        .distinguished_name
        .push(DnType::CommonName, CA_COMMON_NAME);
    params.distinguished_name.push(DnType::OrganizationName, CA_ORG);
    params.key_usages.push(KeyUsagePurpose::KeyCertSign);
    params.key_usages.push(KeyUsagePurpose::CrlSign);
    params.key_usages.push(KeyUsagePurpose::DigitalSignature);
    params
}

/// 手工解析 PEM（提取 base64 body 解码为 DER），避免引入 pem/x509-parser 依赖。
/// 仅处理本工具自己生成的标准 PEM（单块、BEGIN/END 标记规整）。
fn pem_to_der(pem: &str, label: &str) -> Option<Vec<u8>> {
    let begin = format!("-----BEGIN {label}-----");
    let end = format!("-----END {label}-----");
    let start = pem.find(&begin)? + begin.len();
    let stop = pem[start..].find(&end)? + start;
    let body: String = pem[start..stop]
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    base64_decode(&body)
}

/// Base64 解码（标准字母表；自实现避免新增依赖——编码侧已有 base64_encode）。
fn base64_decode(input: &str) -> Option<Vec<u8>> {
    fn val(c: u8) -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes: Vec<u8> = input.bytes().filter(|&b| b != b'=').collect();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    for chunk in bytes.chunks(4) {
        let mut buf = 0u32;
        let mut bits = 0;
        for &b in chunk {
            buf = (buf << 6) | val(b)? as u32;
            bits += 6;
        }
        // 每 4 个 base64 字符 = 3 字节；不足按剩余 bits 取整字节
        let extra = chunk.len();
        let nbytes = match extra {
            4 => 3,
            3 => 2,
            2 => 1,
            _ => return None,
        };
        let shift = bits - nbytes * 8;
        for i in 0..nbytes {
            out.push(((buf >> (shift + (nbytes - 1 - i) * 8)) & 0xFF) as u8);
        }
    }
    Some(out)
}

/// CA 文件默认目录（config 同目录）。
pub fn default_ca_dir() -> Option<PathBuf> {
    crate::config::AppConfig::config_path().and_then(|p| p.parent().map(|d| d.to_path_buf()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64解码与编码往返() {
        // 标准向量
        assert_eq!(base64_decode("Zm9vYmFy").unwrap(), b"foobar");
        assert_eq!(base64_decode("Zm9v").unwrap(), b"foo");
        assert_eq!(base64_decode("Zm8=").unwrap(), b"fo");
        assert_eq!(base64_decode("Zg==").unwrap(), b"f");
        assert_eq!(base64_decode("").unwrap(), b"");
        // 与 domain::api_debug::base64_encode 往返
        for sample in [b"".as_slice(), b"f", b"fo", b"foo", b"hello world", b"\x00\x01\x02\xff"] {
            let encoded = crate::domain::api_debug::base64_encode(sample);
            assert_eq!(base64_decode(&encoded).unwrap(), sample, "样本 {sample:?}");
        }
        // 非法字符
        assert!(base64_decode("Zm9v!").is_none());
    }

    #[test]
    fn pem转der() {
        let pem = "-----BEGIN CERTIFICATE-----\nMIIB\nabcd\n-----END CERTIFICATE-----\n";
        // base64("MIIBabcd") 可解码（长度 8 → 6 字节）
        let der = pem_to_der(pem, "CERTIFICATE").unwrap();
        assert_eq!(der.len(), 6);
        // 错误 label
        assert!(pem_to_der(pem, "PRIVATE KEY").is_none());
        // 缺结尾标记
        assert!(pem_to_der("-----BEGIN CERTIFICATE-----\nabc", "CERTIFICATE").is_none());
    }

    #[test]
    fn ca生成_持久化_重载往返() {
        // 需要 rustls ring provider（生产由 main.rs/服务安装；测试单独装）
        let _ = rustls::crypto::CryptoProvider::install_default(
            #[allow(deprecated)]
            rustls::crypto::ring::default_provider(),
        );

        let dir = std::env::temp_dir().join(format!("adbdesk_ca_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cert_path = dir.join("adb-desk-ca.crt");
        let key_path = dir.join("adb-desk-ca.key");

        // 生成
        let ca = CertAuthority::generate().unwrap();
        assert!(ca.ca_cert_pem().contains("BEGIN CERTIFICATE"));
        assert!(!ca.ca_der.is_empty());
        ca.persist(&cert_path, &key_path).unwrap();
        assert!(cert_path.is_file() && key_path.is_file());

        // 重载：同一 CA（证书 DER 应一致——由私钥+确定性 params 决定）
        let reloaded = CertAuthority::load(&cert_path, &key_path).unwrap();
        assert_eq!(reloaded.ca_cert_pem(), ca.ca_cert_pem());
        assert_eq!(reloaded.ca_der, ca.ca_der);

        // 签发叶子证书：链 = [叶子, CA]，可构建 rustls CertifiedKey
        let leaf = ca.sign_leaf("api.example.com").unwrap();
        assert_eq!(leaf.cert.len(), 2);
        assert_eq!(leaf.cert[1], ca.ca_der); // 链尾是 CA

        // 缓存命中
        let a = ca.cert_for("cached.test").unwrap();
        let b = ca.cert_for("cached.test").unwrap();
        assert!(Arc::ptr_eq(&a, &b));

        // 不同域名不同证书
        let c = ca.cert_for("other.test").unwrap();
        assert!(!Arc::ptr_eq(&a, &c));

        // 清理
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_or_create_首次生成后复用() {
        let _ = rustls::crypto::CryptoProvider::install_default(
            #[allow(deprecated)]
            rustls::crypto::ring::default_provider(),
        );
        let dir = std::env::temp_dir().join(format!("adbdesk_ca_loc_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let ca1 = CertAuthority::load_or_create(&dir).unwrap();
        let pem1 = ca1.ca_cert_pem().to_string();
        drop(ca1);
        // 第二次加载：复用同一 CA（设备无需重装）
        let ca2 = CertAuthority::load_or_create(&dir).unwrap();
        assert_eq!(ca2.ca_cert_pem(), pem1);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
