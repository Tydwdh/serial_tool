//! Ed25519 清单签名与可选验签（基于 `ring`）。
//!
//! 构建期设置公钥环境变量时，客户端对远端清单执行强验签；未设置公钥时保持向后兼容，
//! 仅要求 SHA256 与 HTTPS 白名单校验。

use ring::signature::{ED25519, Ed25519KeyPair, KeyPair as _, UnparsedPublicKey};

fn decode_fixed_hex<const N: usize>(hex: &str, label: &str) -> Result<[u8; N], String> {
    let trimmed = hex.trim();
    if trimmed.len() != N * 2 {
        return Err(format!(
            "{label} 长度必须为 {} 位十六进制（实际 {}）",
            N * 2,
            trimmed.len()
        ));
    }
    let mut out = [0u8; N];
    for (index, slot) in out.iter_mut().enumerate() {
        let pair = &trimmed[index * 2..index * 2 + 2];
        *slot = u8::from_str_radix(pair, 16)
            .map_err(|_| format!("{label} 含非法十六进制字符：{pair:?}"))?;
    }
    Ok(out)
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[usize::from(byte >> 4)] as char);
        out.push(HEX[usize::from(byte & 0x0f)] as char);
    }
    out
}

/// 从 32 字节私钥种子派生 64 位 hex Ed25519 公钥。
pub fn ed25519_public_key_hex_from_seed(seed_hex: &str) -> Result<String, String> {
    let seed = decode_fixed_hex::<32>(seed_hex, "私钥种子")?;
    let pair = Ed25519KeyPair::from_seed_unchecked(&seed)
        .map_err(|_| "构造 Ed25519 密钥对失败".to_owned())?;
    Ok(encode_hex(pair.public_key().as_ref()))
}

/// 使用 32 字节私钥种子对载荷签名，返回 128 位 hex 签名。
pub fn sign_ed25519_hex(seed_hex: &str, payload: &[u8]) -> Result<String, String> {
    let seed = decode_fixed_hex::<32>(seed_hex, "私钥种子")?;
    let pair = Ed25519KeyPair::from_seed_unchecked(&seed)
        .map_err(|_| "构造 Ed25519 密钥对失败".to_owned())?;
    Ok(encode_hex(pair.sign(payload).as_ref()))
}

/// 用 64 位 hex 公钥验证 128 位 hex Ed25519 签名。
pub fn verify_ed25519_hex(
    public_key_hex: &str,
    payload: &[u8],
    signature_hex: &str,
) -> Result<(), String> {
    let public_key = decode_fixed_hex::<32>(public_key_hex, "公钥")?;
    let signature = decode_fixed_hex::<64>(signature_hex, "签名")?;
    UnparsedPublicKey::new(&ED25519, &public_key)
        .verify(payload, &signature)
        .map_err(|_| "Ed25519 签名校验失败".to_owned())
}

/// 若配置了 `configured_public_key`（非空），则强制要求 `signature` 存在且校验通过。
pub fn verify_optional_manifest_signature(
    configured_public_key: Option<&str>,
    payload: &[u8],
    signature: Option<&str>,
    manifest_name: &str,
) -> Result<(), String> {
    let Some(public_key) = configured_public_key
        .map(str::trim)
        .filter(|k| !k.is_empty())
    else {
        return Ok(());
    };
    let Some(signature) = signature.map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(format!("{manifest_name} 缺少发布签名，拒绝信任"));
    };
    verify_ed25519_hex(public_key, payload, signature)
        .map_err(|error| format!("{manifest_name} 验签失败：{error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_SEED: &str = "0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f20";

    #[test]
    fn ed25519_sign_and_verify_round_trips() {
        let public_key = ed25519_public_key_hex_from_seed(TEST_SEED).unwrap();
        let payload = b"hardware-workbench-test-payload";
        let signature = sign_ed25519_hex(TEST_SEED, payload).unwrap();

        assert!(verify_ed25519_hex(&public_key, payload, &signature).is_ok());
        assert!(verify_ed25519_hex(&public_key, b"tampered", &signature).is_err());
    }

    #[test]
    fn optional_manifest_signature_enforces_only_when_key_present() {
        let public_key = ed25519_public_key_hex_from_seed(TEST_SEED).unwrap();
        let payload = b"manifest-body";
        let signature = sign_ed25519_hex(TEST_SEED, payload).unwrap();

        assert!(verify_optional_manifest_signature(None, payload, None, "update.json").is_ok());
        assert!(
            verify_optional_manifest_signature(Some("  "), payload, None, "update.json").is_ok()
        );
        assert!(
            verify_optional_manifest_signature(Some(&public_key), payload, None, "update.json")
                .is_err()
        );
        assert!(
            verify_optional_manifest_signature(
                Some(&public_key),
                payload,
                Some(&signature),
                "update.json"
            )
            .is_ok()
        );
    }
}
