use crate::Fault;
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs::File, io::Read, path::Path};

const SIGNATURE: Fault = (-32810, "更新签名缺失或无效，已拒绝该文件");
const PACKAGE: Fault = (-32811, "安装包内容、名称或目标平台不匹配");
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: String,
    platform: String,
    filename: String,
    sha256: String,
    size: u64,
}

pub fn verify(path: &Path) -> Result<Value, Fault> {
    let hex = option_env!("FIREM_UPDATE_PUBLIC_KEY")
        .filter(|s| s.len() == 64 && s.is_ascii())
        .ok_or((-32812, "此构建未配置可信发布密钥，无法验证更新"))?;
    let mut key = [0u8; 32];
    for (i, b) in key.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).map_err(|_| SIGNATURE)?;
    }
    let mut sig = path.as_os_str().to_owned();
    sig.push(".sig");
    let mut envelope = Vec::new();
    File::open(sig)
        .and_then(|f| f.take(8193).read_to_end(&mut envelope))
        .map_err(|_| SIGNATURE)?;
    if !(65..=8192).contains(&envelope.len()) {
        return Err(SIGNATURE);
    }
    let (signature, body) = envelope.split_at(64);
    UnparsedPublicKey::new(&ED25519, key)
        .verify(body, signature)
        .map_err(|_| SIGNATURE)?;
    let m: Manifest = serde_json::from_slice(body).map_err(|_| PACKAGE)?;
    let version = semver::Version::parse(&m.version).map_err(|_| PACKAGE)?;
    let current = semver::Version::parse(env!("CARGO_PKG_VERSION")).map_err(|_| PACKAGE)?;
    if m.platform != format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
        || path.file_name().and_then(|s| s.to_str()) != Some(&m.filename)
        || !["setup.exe", "portable.zip"]
            .iter()
            .any(|kind| m.filename == format!("FIREM-{version}-{kind}"))
    {
        return Err(PACKAGE);
    }
    let mut file = File::open(path).map_err(|_| PACKAGE)?;
    if file.metadata().map_err(|_| PACKAGE)?.len() != m.size {
        return Err(PACKAGE);
    }
    let mut hash = Sha256::new();
    std::io::copy(&mut file, &mut hash).map_err(|_| PACKAGE)?;
    if format!("{:x}", hash.finalize()) != m.sha256 {
        return Err(PACKAGE);
    }
    let relation = match version.cmp_precedence(&current) {
        std::cmp::Ordering::Less => "older",
        std::cmp::Ordering::Equal => "same",
        std::cmp::Ordering::Greater => "newer",
    };
    Ok(
        json!({"relation":relation,"platform":m.platform,"size":m.size,"package":if m.filename.ends_with("setup.exe"){"setup"}else{"portable"},"testKey":option_env!("FIREM_SIGNING_MODE")==Some("test"),"version":m.version,"current":current.to_string(),"newer":version.cmp_precedence(&current).is_gt(),"filename":m.filename,"sha256":m.sha256}),
    )
}
