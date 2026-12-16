//! Strict, redirect-disabled HoYoverse `getGachaLog` URL reconstructor & validator.
//!
//! Security guarantees:
//! - Anti-SSRF: ONLY connects to hardcoded `ALLOWED_GACHA_API_HOSTS`
//!   (`public-operation-hk4e-sg.hoyoverse.com` / `public-operation-hk4e.mihoyo.com`)
//!   with `reqwest::redirect::Policy::none()` (no open-redirect token leakage).
//! - Preserves raw percent-encoding of `authkey` (`%2B`, `%2F`, `%3D`) verbatim.
//! - Retains ONLY allowlisted query keys and discards raw `uid` from API payloads.
//! - Never logs or writes any wish URL or `authkey`.

use reqwest::redirect;
use serde_json::Value;
use std::collections::HashSet;
use std::io::Read;
use std::time::Duration;

pub const ALLOWED_GACHA_API_HOSTS: &[&str] = &[
    "public-operation-hk4e-sg.hoyoverse.com",
    "public-operation-hk4e.mihoyo.com",
];

const ALLOWLISTED_QUERY_KEYS: &[&str] = &[
    "authkey_ver",
    "sign_type",
    "auth_appid",
    "init_type",
    "gacha_id",
    "lang",
    "device_type",
    "game_version",
    "plat_type",
    "region",
    "authkey",
    "game_biz",
];

const VALIDATION_TIMEOUT_SECS: u64 = 8;
const MAX_GACHA_RESPONSE_BYTES: u64 = 128 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GachaApiStatus {
    Ok { region: Option<String> },
    AuthkeyExpired,
    RateLimited,
    ApiError(i64),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WishValidationOutcome {
    pub valid: bool,
    pub expired: bool,
    pub rate_limited: bool,
    pub network_error: bool,
    pub region: Option<String>,
    pub canonical_url: Option<String>,
}

fn is_allowed_api_host(host: &str) -> bool {
    ALLOWED_GACHA_API_HOSTS.contains(&host)
}

fn is_safe_query_value(raw: &str) -> bool {
    !raw.is_empty()
        && raw.len() <= 4096
        && raw.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b'%' | b'+' | b'/' | b'=')
        })
}

fn collect_sanitized_pairs(
    raw_query_pairs: &[(String, String)],
    omit_keys: &[&str],
) -> Option<Vec<(String, String)>> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut has_authkey = false;

    for (k, v) in raw_query_pairs {
        let kl = k.trim().to_ascii_lowercase();
        if !ALLOWLISTED_QUERY_KEYS.contains(&kl.as_str()) {
            continue;
        }
        if !is_safe_query_value(v) {
            return None;
        }
        if kl == "authkey" {
            if v.len() < 16 {
                return None;
            }
            has_authkey = true;
        }
        if omit_keys.contains(&kl.as_str()) {
            continue;
        }
        if seen.insert(kl.clone()) {
            out.push((kl, v.clone()));
        }
    }

    if !has_authkey {
        return None;
    }
    Some(out)
}

fn join_raw_query(pairs: &[(String, String)]) -> String {
    let mut out = String::new();
    for (idx, (k, v)) in pairs.iter().enumerate() {
        if idx > 0 {
            out.push('&');
        }
        out.push_str(k);
        out.push('=');
        out.push_str(v);
    }
    out
}

/// Builds a minimal `size=1` HoYoverse `getGachaLog` probe URL strictly on an allowlisted host,
/// preserving exact raw percent-encoding of `authkey`.
pub fn build_validation_url(
    api_host: &str,
    raw_query_pairs: &[(String, String)],
    gacha_type: u32,
) -> Option<String> {
    if !is_allowed_api_host(api_host) {
        return None;
    }
    let mut pairs = collect_sanitized_pairs(
        raw_query_pairs,
        &["gacha_type", "size", "page", "end_id", "lang"],
    )?;
    if !pairs.iter().any(|(k, _)| k == "auth_appid") {
        pairs.push(("auth_appid".to_owned(), "webview_gacha".to_owned()));
    }
    pairs.push(("gacha_type".to_owned(), gacha_type.to_string()));
    pairs.push(("size".to_owned(), "1".to_owned()));
    pairs.push(("page".to_owned(), "1".to_owned()));
    pairs.push(("end_id".to_owned(), "0".to_owned()));
    pairs.push(("lang".to_owned(), "en".to_owned()));

    Some(format!(
        "https://{api_host}/gacha_info/api/getGachaLog?{}",
        join_raw_query(&pairs)
    ))
}

/// Reconstructs a clean canonical HoYoverse `getGachaLog` URL suitable for Paimon.moe,
/// preserving exact raw `authkey` encoding while stripping non-allowlisted query keys.
pub fn build_canonical_paimon_url(
    api_host: &str,
    raw_query_pairs: &[(String, String)],
) -> Option<String> {
    if !is_allowed_api_host(api_host) {
        return None;
    }
    let mut pairs = collect_sanitized_pairs(raw_query_pairs, &[])?;
    if !pairs.iter().any(|(k, _)| k == "auth_appid") {
        pairs.push(("auth_appid".to_owned(), "webview_gacha".to_owned()));
    }
    Some(format!(
        "https://{api_host}/gacha_info/api/getGachaLog?{}",
        join_raw_query(&pairs)
    ))
}

/// Pure JSON parser for HoYoverse `getGachaLog` responses. Never reads or stores `uid`.
pub fn parse_gacha_log_response(body: &str) -> GachaApiStatus {
    let Ok(val) = serde_json::from_str::<Value>(body) else {
        return GachaApiStatus::ApiError(-9999);
    };
    let retcode = val.get("retcode").and_then(Value::as_i64).unwrap_or(-9999);
    if retcode == 0 {
        let region = val
            .get("data")
            .and_then(|d| d.get("region"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        return GachaApiStatus::Ok { region };
    }
    let msg_lower = val
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    if retcode == -110 || msg_lower.contains("too frequently") {
        return GachaApiStatus::RateLimited;
    }
    if retcode == -101 || msg_lower.contains("authkey") {
        return GachaApiStatus::AuthkeyExpired;
    }
    GachaApiStatus::ApiError(retcode)
}

fn send_probe_request(
    client: &reqwest::blocking::Client,
    url: &str,
) -> Result<GachaApiStatus, ()> {
    let resp = client.get(url).send().map_err(|_| ())?;
    if !resp.status().is_success() {
        return Err(());
    }
    let mut limited = resp.take(MAX_GACHA_RESPONSE_BYTES);
    let mut body = String::new();
    limited.read_to_string(&mut body).map_err(|_| ())?;
    Ok(parse_gacha_log_response(&body))
}

/// Validates a candidate wish URL against HoYoverse's `getGachaLog` API without following redirects.
pub fn validate_wish_url_blocking(
    api_host: &str,
    raw_query_pairs: &[(String, String)],
    fallback_region: Option<&str>,
) -> WishValidationOutcome {
    let Some(probe_301) = build_validation_url(api_host, raw_query_pairs, 301) else {
        return WishValidationOutcome::default();
    };
    let Some(canonical) = build_canonical_paimon_url(api_host, raw_query_pairs) else {
        return WishValidationOutcome::default();
    };

    let Ok(client) = reqwest::blocking::Client::builder()
        .redirect(redirect::Policy::none())
        .timeout(Duration::from_secs(VALIDATION_TIMEOUT_SECS))
        .build()
    else {
        return WishValidationOutcome {
            network_error: true,
            ..Default::default()
        };
    };

    let mut status = match send_probe_request(&client, &probe_301) {
        Ok(s) => s,
        Err(()) => {
            return WishValidationOutcome {
                network_error: true,
                ..Default::default()
            };
        }
    };

    if matches!(status, GachaApiStatus::RateLimited) {
        std::thread::sleep(Duration::from_millis(650));
        match send_probe_request(&client, &probe_301) {
            Ok(s) => status = s,
            Err(()) => {
                return WishValidationOutcome {
                    network_error: true,
                    ..Default::default()
                };
            }
        }
    }

    match status {
        GachaApiStatus::Ok { mut region } => {
            if region.is_none()
                && fallback_region.is_none()
                && let Some(probe_200) = build_validation_url(api_host, raw_query_pairs, 200)
                && let Ok(GachaApiStatus::Ok { region: r2 }) =
                    send_probe_request(&client, &probe_200)
                && r2.is_some()
            {
                region = r2;
            }
            let resolved_region = region.or_else(|| {
                fallback_region
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
            });
            WishValidationOutcome {
                valid: true,
                region: resolved_region,
                canonical_url: Some(canonical),
                ..Default::default()
            }
        }
        GachaApiStatus::AuthkeyExpired => WishValidationOutcome {
            expired: true,
            ..Default::default()
        },
        GachaApiStatus::RateLimited => WishValidationOutcome {
            rate_limited: true,
            ..Default::default()
        },
        GachaApiStatus::ApiError(_) => WishValidationOutcome::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_urls_reject_untrusted_hosts_and_preserve_raw_authkey() {
        let pairs = vec![
            ("authkey_ver".to_owned(), "1".to_owned()),
            ("auth_appid".to_owned(), "webview_gacha".to_owned()),
            ("authkey".to_owned(), "ABC%2BDEF%2FGHI%3D%3D12345".to_owned()),
            ("game_biz".to_owned(), "hk4e_global".to_owned()),
        ];

        assert!(build_validation_url("evil.example.com", &pairs, 301).is_none());
        assert!(build_canonical_paimon_url("evil.example.com", &pairs).is_none());

        let probe = build_validation_url("public-operation-hk4e-sg.hoyoverse.com", &pairs, 301)
            .expect("probe url");
        assert!(probe.starts_with(
            "https://public-operation-hk4e-sg.hoyoverse.com/gacha_info/api/getGachaLog?"
        ));
        assert!(probe.contains("authkey=ABC%2BDEF%2FGHI%3D%3D12345"));
        assert!(probe.contains("gacha_type=301"));
        assert!(probe.contains("size=1"));

        let canonical =
            build_canonical_paimon_url("public-operation-hk4e.mihoyo.com", &pairs).expect("canon");
        assert!(canonical.starts_with(
            "https://public-operation-hk4e.mihoyo.com/gacha_info/api/getGachaLog?"
        ));
        assert!(canonical.contains("authkey=ABC%2BDEF%2FGHI%3D%3D12345"));
    }

    #[test]
    fn gacha_log_json_parser_handles_success_expired_rate_limit_and_invalid() {
        let ok_body = r#"{"retcode":0,"message":"OK","data":{"page":"1","size":"1","list":[],"region":"os_asia"}}"#;
        assert_eq!(
            parse_gacha_log_response(ok_body),
            GachaApiStatus::Ok {
                region: Some("os_asia".to_owned())
            }
        );

        let ok_empty_reg = r#"{"retcode":0,"message":"OK","data":{"list":[],"region":""}}"#;
        assert_eq!(
            parse_gacha_log_response(ok_empty_reg),
            GachaApiStatus::Ok { region: None }
        );

        let exp_body = r#"{"retcode":-101,"message":"authkey timeout","data":null}"#;
        assert_eq!(
            parse_gacha_log_response(exp_body),
            GachaApiStatus::AuthkeyExpired
        );

        let rate_body = r#"{"retcode":-110,"message":"visit too frequently","data":null}"#;
        assert_eq!(
            parse_gacha_log_response(rate_body),
            GachaApiStatus::RateLimited
        );

        assert_eq!(
            parse_gacha_log_response("not json"),
            GachaApiStatus::ApiError(-9999)
        );
    }
}
