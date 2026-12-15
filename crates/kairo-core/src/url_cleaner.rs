// SPDX-License-Identifier: GPL-3.0-or-later

use url::Url;

const EXACT_TRACKING_PARAMS: &[&str] = &[
    "fbclid",
    "gclid",
    "dclid",
    "gbraid",
    "wbraid",
    "msclkid",
    "mc_cid",
    "mc_eid",
    "igshid",
    "si",
    "yclid",
    "_hsenc",
    "_hsmi",
    "hsctatracking",
    "mkt_tok",
    "oly_enc_id",
    "oly_anon_id",
    "vero_id",
    "__s",
    "ref_src",
    "ref_url",
    "rb_clickid",
    "s_kwcid",
    "wickedid",
    "twclid",
    "ttclid",
    "scid",
    "epik",
    "irclickid",
    "icid",
    "_branch_match_id",
    "_branch_referrer",
    "spm",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanedUrl {
    pub original: String,
    pub cleaned: String,
    pub removed_params: Vec<String>,
}

pub fn looks_like_http_url(input: &str) -> bool {
    let trimmed = input.trim();
    !trimmed.contains('\n') && (trimmed.starts_with("https://") || trimmed.starts_with("http://"))
}

pub fn clean_url(input: &str) -> Option<CleanedUrl> {
    let trimmed = input.trim();
    if !looks_like_http_url(trimmed) {
        return None;
    }

    let mut parsed = Url::parse(trimmed).ok()?;
    let mut kept: Vec<(String, String)> = Vec::new();
    let mut removed: Vec<String> = Vec::new();

    for (key, value) in parsed.query_pairs() {
        let lower = key.to_ascii_lowercase();
        let is_tracking = lower.starts_with("utm_")
            || lower.starts_with("ga_")
            || lower.starts_with("pk_")
            || lower.starts_with("mtm_")
            || EXACT_TRACKING_PARAMS.contains(&lower.as_str());
        if is_tracking {
            removed.push(key.into_owned());
        } else {
            kept.push((key.into_owned(), value.into_owned()));
        }
    }

    if removed.is_empty() {
        return None;
    }

    if kept.is_empty() {
        parsed.set_query(None);
    } else {
        let mut ser = parsed.query_pairs_mut();
        ser.clear();
        for (k, v) in kept {
            ser.append_pair(&k, &v);
        }
    }

    Some(CleanedUrl {
        original: trimmed.to_string(),
        cleaned: parsed.to_string(),
        removed_params: removed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_tracking_params_but_preserves_meaningful_ones() {
        let res = clean_url(
            "https://example.com/watch?v=abc123&utm_source=x&utm_medium=social&si=secret#t=10",
        )
        .unwrap();
        assert_eq!(res.cleaned, "https://example.com/watch?v=abc123#t=10");
        assert_eq!(res.removed_params, vec!["utm_source", "utm_medium", "si"]);
    }

    #[test]
    fn returns_none_when_url_already_clean() {
        assert!(clean_url("https://github.com/AbuShyedHemel/kairo").is_none());
        assert!(clean_url("plain text not a url").is_none());
    }
}
