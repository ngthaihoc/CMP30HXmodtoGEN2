use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::error::{CmpError, CmpResult};
use crate::platform::{HttpClient, HttpResponse};

pub const DEFAULT_RELEASES_API_URL: &str =
    "https://api.github.com/repos/ngthaihoc/CMP30HXmodtoGEN2/releases?per_page=100";
pub const DEFAULT_UPDATE_TIMEOUT_MS: u64 = 5_000;
pub const MAX_UPDATE_PAGE_BYTES: usize = 2 << 20; // 2 MiB per page
pub const MAX_UPDATE_PAGES: usize = 20;

const MAX_DISMISSED_FILE_BYTES: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest_version: Option<String>,
    #[serde(default)]
    pub is_prerelease: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct GithubRelease {
    pub tag_name: String,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
}

/// Declaration order matches release precedence within a single version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ReleaseStage {
    Alpha(u64),
    Rc(u64),
    Stable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ParsedVersion {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub stage: ReleaseStage,
}

fn parse_canonical_uint(s: &str, allow_zero: bool) -> Option<u64> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if s.len() > 1 && s.starts_with('0') {
        return None;
    }
    let val = s.parse::<u64>().ok()?;
    if !allow_zero && val == 0 {
        return None;
    }
    Some(val)
}

/// Accept vX.Y.Z, Cargo-style alpha.N and rc.N, and the existing rcN tags.
pub fn parse_release_tag(tag: &str) -> Option<ParsedVersion> {
    let rest = tag.strip_prefix('v')?;
    let (core, stage) = match rest.split_once('-') {
        Some((core, suffix)) => {
            let stage = if let Some(n) = suffix.strip_prefix("alpha.") {
                ReleaseStage::Alpha(parse_canonical_uint(n, false)?)
            } else {
                let rc = suffix.strip_prefix("rc")?;
                let n = rc.strip_prefix('.').unwrap_or(rc);
                ReleaseStage::Rc(parse_canonical_uint(n, false)?)
            };
            (core, stage)
        }
        None => (rest, ReleaseStage::Stable),
    };
    let mut parts = core.split('.');
    let major = parse_canonical_uint(parts.next()?, true)?;
    let minor = parse_canonical_uint(parts.next()?, true)?;
    let patch = parse_canonical_uint(parts.next()?, true)?;
    if parts.next().is_some() {
        return None;
    }
    Some(ParsedVersion {
        major,
        minor,
        patch,
        stage,
    })
}

/// Compare the numeric version first, then the release stage and its number.
pub fn compare_versions(a: ParsedVersion, b: ParsedVersion) -> Ordering {
    a.cmp(&b)
}

/// Selects the newest eligible release newer than both `current_tag` and `dismissed_tag`.
pub fn select_update_release(
    current_tag: &str,
    dismissed_tag: &str,
    releases: &[GithubRelease],
) -> UpdateCheckResult {
    let mut res = UpdateCheckResult {
        current_version: current_tag.to_string(),
        available: false,
        latest_version: None,
        is_prerelease: false,
    };
    let Some(current_ver) = parse_release_tag(current_tag) else {
        return res;
    };
    let dismissed_ver = parse_release_tag(dismissed_tag);

    let mut best: Option<(ParsedVersion, &str)> = None;
    for rel in releases {
        if rel.draft {
            continue;
        }
        let Some(cand_ver) = parse_release_tag(&rel.tag_name) else {
            continue;
        };
        if rel.prerelease != (cand_ver.stage != ReleaseStage::Stable) {
            continue;
        }
        // Stable and RC users should never be offered a less mature channel.
        if matches!(current_ver.stage, ReleaseStage::Stable) && rel.prerelease
            || matches!(current_ver.stage, ReleaseStage::Rc(_))
                && matches!(cand_ver.stage, ReleaseStage::Alpha(_))
        {
            continue;
        }
        if compare_versions(cand_ver, current_ver) != Ordering::Greater {
            continue;
        }
        if let Some(d_ver) = dismissed_ver {
            if compare_versions(cand_ver, d_ver) != Ordering::Greater {
                continue;
            }
        }
        if best
            .map(|(best_ver, _)| compare_versions(cand_ver, best_ver) == Ordering::Greater)
            .unwrap_or(true)
        {
            best = Some((cand_ver, rel.tag_name.as_str()));
        }
    }

    if let Some((best_ver, best_tag)) = best {
        res.available = true;
        res.latest_version = Some(best_tag.to_string());
        res.is_prerelease = best_ver.stage != ReleaseStage::Stable;
    }
    res
}

fn split_origin(raw: &str) -> Option<(&str, &str)> {
    let (scheme, after) = raw.split_once("://")?;
    if !matches!(scheme.to_ascii_lowercase().as_str(), "https" | "http") {
        return None;
    }
    let end = after.find(['/', '?', '#']).unwrap_or(after.len());
    let authority = &after[..end];
    if authority.is_empty()
        || authority.contains('@')
        || authority.bytes().any(|b| b.is_ascii_whitespace())
    {
        return None;
    }
    Some((scheme, authority))
}

/// Extracts `rel="next"` from a GitHub `Link` header, enforcing identical scheme and host.
pub fn parse_next_release_url(link_header: &str, base_url: &str) -> CmpResult<Option<String>> {
    if link_header.trim().is_empty() {
        return Ok(None);
    }
    let (base_scheme, base_auth) = split_origin(base_url)
        .ok_or_else(|| CmpError::Http("invalid releases base URL".to_string()))?;

    for part in link_header.split(',') {
        let mut segments = part.split(';');
        let Some(url_part) = segments.next() else {
            continue;
        };
        let is_next = segments.any(|seg| {
            let s = seg.trim();
            s.eq_ignore_ascii_case("rel=\"next\"") || s.eq_ignore_ascii_case("rel=next")
        });
        if !is_next {
            continue;
        }
        let raw = url_part
            .trim()
            .strip_prefix('<')
            .and_then(|s| s.strip_suffix('>'))
            .map(str::trim)
            .ok_or_else(|| CmpError::Http("invalid pagination next link".to_string()))?;
        let (next_scheme, next_auth) = split_origin(raw)
            .ok_or_else(|| CmpError::Http("invalid pagination next link".to_string()))?;
        if !next_scheme.eq_ignore_ascii_case(base_scheme)
            || !next_auth.eq_ignore_ascii_case(base_auth)
        {
            return Err(CmpError::Http(
                "cross-origin pagination next link".to_string(),
            ));
        }
        return Ok(Some(raw.to_string()));
    }
    Ok(None)
}

fn find_header<'a>(headers: &'a BTreeMap<String, String>, name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

/// Fetches all release pages via `Link: <...>; rel="next"` with strict page and byte caps.
pub fn fetch_all_github_releases(
    client: &dyn HttpClient,
    start_url: &str,
    timeout_ms: u64,
) -> CmpResult<Vec<GithubRelease>> {
    if split_origin(start_url).is_none() {
        return Err(CmpError::Http("invalid releases URL".to_string()));
    }
    let timeout = if timeout_ms == 0 {
        DEFAULT_UPDATE_TIMEOUT_MS
    } else {
        timeout_ms
    };

    let mut all = Vec::new();
    let mut next_url = start_url.to_string();

    for _page in 0..MAX_UPDATE_PAGES {
        let resp = client.get(&next_url, timeout)?;
        if resp.status != 200 {
            return Err(CmpError::Http(format!(
                "releases fetch returned HTTP {}",
                resp.status
            )));
        }
        if resp.body.len() > MAX_UPDATE_PAGE_BYTES {
            return Err(CmpError::Http(
                "releases response exceeded size limit".to_string(),
            ));
        }
        let page_releases: Vec<GithubRelease> =
            serde_json::from_slice(&resp.body).map_err(CmpError::Json)?;
        all.extend(page_releases);

        let link = find_header(&resp.headers, "Link").unwrap_or("");
        match parse_next_release_url(link, start_url)? {
            Some(url) => next_url = url,
            None => return Ok(all),
        }
    }

    Err(CmpError::Http("releases pagination incomplete".to_string()))
}

pub fn default_dismissed_update_path(local_app_data: &Path) -> PathBuf {
    local_app_data
        .join("40HXUnlock")
        .join("dismissed_update.txt")
}

pub fn read_dismissed_update_tag(path: &Path) -> Option<String> {
    if path.as_os_str().is_empty() {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    if bytes.is_empty() || bytes.len() > MAX_DISMISSED_FILE_BYTES {
        return None;
    }
    let text = std::str::from_utf8(&bytes).ok()?;
    let clean = text
        .trim_start_matches('\u{feff}')
        .trim_matches(|c| matches!(c, ' ' | '\t' | '\r' | '\n'));
    parse_release_tag(clean)?;
    Some(clean.to_string())
}

pub fn save_dismissed_update_tag(path: &Path, tag: &str) -> CmpResult<()> {
    let clean = tag.trim();
    if parse_release_tag(clean).is_none() {
        return Err(CmpError::Other(format!(
            "invalid dismissed update tag: {tag:?}"
        )));
    }
    if path.as_os_str().is_empty() {
        return Err(CmpError::Other(
            "empty dismissed update file path".to_string(),
        ));
    }
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir)?;

    let tmp_path = dir.join(format!(
        ".dismissed_update.{}.{}.tmp",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));

    let res = (|| -> CmpResult<()> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        file.write_all(format!("{clean}\n").as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp_path, path)?;
        Ok(())
    })();

    if res.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    res
}

/// Offline-safe update check that never auto-downloads and never returns network errors.
pub fn check_for_update(
    client: &dyn HttpClient,
    current_tag: &str,
    releases_url: &str,
    dismissed_path: &Path,
    timeout_ms: u64,
) -> UpdateCheckResult {
    let fallback = UpdateCheckResult {
        current_version: current_tag.to_string(),
        available: false,
        latest_version: None,
        is_prerelease: false,
    };
    if parse_release_tag(current_tag).is_none() {
        return fallback;
    }
    let target = if releases_url.trim().is_empty() {
        DEFAULT_RELEASES_API_URL
    } else {
        releases_url
    };
    let Ok(releases) = fetch_all_github_releases(client, target, timeout_ms) else {
        return fallback;
    };
    let dismissed = read_dismissed_update_tag(dismissed_path).unwrap_or_default();
    select_update_release(current_tag, &dismissed, &releases)
}

/// Scriptable mock HTTP client for offline unit/integration testing.
#[derive(Default)]
pub struct MockHttpClient {
    responses: Mutex<BTreeMap<String, Result<HttpResponse, String>>>,
    calls: Mutex<Vec<String>>,
}

impl MockHttpClient {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_response(&self, url: &str, response: HttpResponse) {
        self.responses
            .lock()
            .unwrap()
            .insert(url.to_string(), Ok(response));
    }

    pub fn set_error(&self, url: &str, message: &str) {
        self.responses
            .lock()
            .unwrap()
            .insert(url.to_string(), Err(message.to_string()));
    }

    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

impl HttpClient for MockHttpClient {
    fn get(&self, url: &str, _timeout_ms: u64) -> CmpResult<HttpResponse> {
        self.calls.lock().unwrap().push(url.to_string());
        match self.responses.lock().unwrap().get(url).cloned() {
            Some(Ok(resp)) => Ok(resp),
            Some(Err(msg)) => Err(CmpError::Http(msg)),
            None => Err(CmpError::Http(format!("unmocked URL: {url}"))),
        }
    }
}

#[cfg(windows)]
pub struct WinHttpClient;

#[cfg(windows)]
mod win_http {
    use super::*;
    use std::ffi::c_void;
    use windows::core::PCWSTR;
    use windows::Win32::Networking::WinHttp::{
        WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
        WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
        WinHttpSendRequest, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
        WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS, WINHTTP_QUERY_CUSTOM,
        WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    };

    struct HInternetGuard(*mut c_void);

    impl Drop for HInternetGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    fn to_wide_null(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    struct ParsedUrl {
        secure: bool,
        host: String,
        port: u16,
        path_and_query: String,
    }

    fn parse_http_url(raw: &str) -> CmpResult<ParsedUrl> {
        let (scheme, after) =
            split_origin(raw).ok_or_else(|| CmpError::Http(format!("invalid URL: {raw}")))?;
        let secure = scheme.eq_ignore_ascii_case("https");
        let after_scheme = raw.split_once("://").map(|(_, r)| r).unwrap_or("");
        let path_start = after_scheme.find(['/', '?']).unwrap_or(after_scheme.len());
        let path_and_query = if path_start < after_scheme.len() {
            let p = &after_scheme[path_start..];
            let p = p.split('#').next().unwrap_or(p);
            if p.starts_with('?') {
                format!("/{p}")
            } else {
                p.to_string()
            }
        } else {
            "/".to_string()
        };

        let (host, port) = if let Some((h, p)) = after.rsplit_once(':') {
            if !h.contains(']') || after.starts_with('[') && h.ends_with(']') {
                let port = p
                    .parse::<u16>()
                    .map_err(|_| CmpError::Http(format!("invalid port in URL: {raw}")))?;
                (h.trim_matches(['[', ']']).to_string(), port)
            } else {
                (after.to_string(), if secure { 443 } else { 80 })
            }
        } else {
            (after.to_string(), if secure { 443 } else { 80 })
        };

        Ok(ParsedUrl {
            secure,
            host,
            port,
            path_and_query,
        })
    }

    fn query_link_header(request: *mut c_void) -> Option<String> {
        let name = to_wide_null("Link");
        let mut buf_len: u32 = 0;
        let _ = unsafe {
            WinHttpQueryHeaders(
                request,
                WINHTTP_QUERY_CUSTOM,
                PCWSTR(name.as_ptr()),
                None,
                &mut buf_len,
                std::ptr::null_mut(),
            )
        };
        if buf_len == 0 {
            return None;
        }
        let mut buf = vec![0u16; (buf_len as usize).div_ceil(2) + 1];
        let mut actual_bytes = (buf.len() * 2) as u32;
        unsafe {
            WinHttpQueryHeaders(
                request,
                WINHTTP_QUERY_CUSTOM,
                PCWSTR(name.as_ptr()),
                Some(buf.as_mut_ptr() as *mut c_void),
                &mut actual_bytes,
                std::ptr::null_mut(),
            )
            .ok()?;
        }
        let units = (actual_bytes as usize) / 2;
        let s = String::from_utf16_lossy(&buf[..units.min(buf.len())]);
        Some(s.trim_end_matches('\0').to_string())
    }

    impl HttpClient for WinHttpClient {
        fn get(&self, url: &str, timeout_ms: u64) -> CmpResult<HttpResponse> {
            let parsed = parse_http_url(url)?;
            let timeout = timeout_ms.clamp(1, i32::MAX as u64) as i32;

            let ua = to_wide_null("CMP-Unlock-AIO");
            let session = unsafe {
                WinHttpOpen(
                    PCWSTR(ua.as_ptr()),
                    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                    PCWSTR::null(),
                    PCWSTR::null(),
                    0,
                )
            };
            if session.is_null() {
                return Err(CmpError::Http("WinHttpOpen failed".to_string()));
            }
            let session = HInternetGuard(session);

            unsafe {
                WinHttpSetTimeouts(session.0, timeout, timeout, timeout, timeout)
                    .map_err(|e| CmpError::Http(format!("WinHttpSetTimeouts failed: {e}")))?;
            }

            let host = to_wide_null(&parsed.host);
            let conn = unsafe { WinHttpConnect(session.0, PCWSTR(host.as_ptr()), parsed.port, 0) };
            if conn.is_null() {
                return Err(CmpError::Http("WinHttpConnect failed".to_string()));
            }
            let conn = HInternetGuard(conn);

            let verb = to_wide_null("GET");
            let path = to_wide_null(&parsed.path_and_query);
            let flags = if parsed.secure {
                WINHTTP_FLAG_SECURE
            } else {
                WINHTTP_OPEN_REQUEST_FLAGS(0)
            };
            let req = unsafe {
                WinHttpOpenRequest(
                    conn.0,
                    PCWSTR(verb.as_ptr()),
                    PCWSTR(path.as_ptr()),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    std::ptr::null(),
                    flags,
                )
            };
            if req.is_null() {
                return Err(CmpError::Http("WinHttpOpenRequest failed".to_string()));
            }
            let req = HInternetGuard(req);

            let extra_headers = to_wide_null("Accept: application/vnd.github+json\r\n");
            unsafe {
                WinHttpSendRequest(
                    req.0,
                    Some(&extra_headers[..extra_headers.len() - 1]),
                    None,
                    0,
                    0,
                    0,
                )
                .map_err(|e| CmpError::Http(format!("WinHttpSendRequest failed: {e}")))?;
                WinHttpReceiveResponse(req.0, std::ptr::null_mut())
                    .map_err(|e| CmpError::Http(format!("WinHttpReceiveResponse failed: {e}")))?;
            }

            let mut status_code: u32 = 0;
            let mut status_len = std::mem::size_of::<u32>() as u32;
            unsafe {
                WinHttpQueryHeaders(
                    req.0,
                    WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                    PCWSTR::null(),
                    Some((&mut status_code as *mut u32) as *mut c_void),
                    &mut status_len,
                    std::ptr::null_mut(),
                )
                .map_err(|e| CmpError::Http(format!("WinHttpQueryHeaders status failed: {e}")))?;
            }

            let mut headers = BTreeMap::new();
            if let Some(link) = query_link_header(req.0) {
                headers.insert("link".to_string(), link);
            }

            let mut body = Vec::new();
            let cap = MAX_UPDATE_PAGE_BYTES + 1;
            loop {
                let mut avail: u32 = 0;
                unsafe {
                    WinHttpQueryDataAvailable(req.0, &mut avail).map_err(|e| {
                        CmpError::Http(format!("WinHttpQueryDataAvailable failed: {e}"))
                    })?;
                }
                if avail == 0 {
                    break;
                }
                let to_read = (avail as usize).min(cap.saturating_sub(body.len()));
                if to_read == 0 {
                    break;
                }
                let mut chunk = vec![0u8; to_read];
                let mut read: u32 = 0;
                unsafe {
                    WinHttpReadData(
                        req.0,
                        chunk.as_mut_ptr() as *mut c_void,
                        to_read as u32,
                        &mut read,
                    )
                    .map_err(|e| CmpError::Http(format!("WinHttpReadData failed: {e}")))?;
                }
                if read == 0 {
                    break;
                }
                body.extend_from_slice(&chunk[..read as usize]);
                if body.len() > MAX_UPDATE_PAGE_BYTES {
                    return Err(CmpError::Http(
                        "releases response exceeded size limit".to_string(),
                    ));
                }
            }

            Ok(HttpResponse {
                status: status_code as u16,
                body,
                headers,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok_json(body: &str, link: Option<&str>) -> HttpResponse {
        let mut headers = BTreeMap::new();
        if let Some(l) = link {
            headers.insert("Link".to_string(), l.to_string());
        }
        HttpResponse {
            status: 200,
            body: body.as_bytes().to_vec(),
            headers,
        }
    }

    #[test]
    fn parse_release_tag_accepts_stable_and_rc_and_rejects_invalid() {
        assert_eq!(
            parse_release_tag("v3.5.0"),
            Some(ParsedVersion {
                major: 3,
                minor: 5,
                patch: 0,
                stage: ReleaseStage::Stable,
            })
        );
        assert_eq!(
            parse_release_tag("v3.5.0-rc2"),
            Some(ParsedVersion {
                major: 3,
                minor: 5,
                patch: 0,
                stage: ReleaseStage::Rc(2),
            })
        );
        for bad in [
            "",
            "3.5.0",
            "v03.5.0",
            "v3.05.0",
            "v3.5",
            "v3.5.0-rc0",
            "v3.5.0-rc01",
            "v3.5.0-alpha.0",
            "v3.5.0-alpha.01",
            "v3.5.0-alpha1",
            "v3.5.0 ",
            "v3.5.0-beta1",
        ] {
            assert_eq!(parse_release_tag(bad), None, "expected None for {bad:?}");
        }
    }

    #[test]
    fn alpha_updates_preserve_channel_and_numeric_order() {
        let release = |tag: &str, prerelease| GithubRelease {
            tag_name: tag.into(),
            draft: false,
            prerelease,
        };
        let candidates = [
            release("v4.0.0-alpha.10", true),
            release("v4.0.0-alpha.11", false),
            release("v4.0.0-alpha.3", true),
        ];
        let next = select_update_release("v4.0.0-alpha.2", "", &candidates);
        assert_eq!(next.latest_version.as_deref(), Some("v4.0.0-alpha.10"));
        assert!(next.is_prerelease);
        assert!(!select_update_release("v3.9.0", "", &candidates).available);
        assert!(!select_update_release("v3.9.0-rc1", "", &candidates).available);
        assert!(!select_update_release("v4.0.0-alpha.1", "v4.0.0-alpha.10", &candidates).available);
        let rc = select_update_release("v4.0.0-alpha.10", "", &[release("v4.0.0-rc1", true)]);
        assert_eq!(rc.latest_version.as_deref(), Some("v4.0.0-rc1"));
        assert_eq!(
            parse_release_tag("v4.0.0-rc1"),
            parse_release_tag("v4.0.0-rc.1")
        );
    }

    #[test]
    fn cargo_version_is_accepted_as_the_current_release() {
        assert_eq!(crate::APP_VERSION, env!("CARGO_PKG_VERSION"));
        assert_eq!(crate::APP_VERSION_TAG, format!("v{}", crate::APP_VERSION));
        assert!(parse_release_tag(crate::APP_VERSION_TAG).is_some());
    }

    #[test]
    fn compare_versions_ranks_stable_above_rc() {
        let rc1 = parse_release_tag("v3.5.0-rc1").unwrap();
        let rc2 = parse_release_tag("v3.5.0-rc2").unwrap();
        let stable = parse_release_tag("v3.5.0").unwrap();
        let next_rc = parse_release_tag("v3.5.1-rc1").unwrap();

        assert_eq!(compare_versions(rc1, rc2), Ordering::Less);
        assert_eq!(compare_versions(rc2, stable), Ordering::Less);
        assert_eq!(compare_versions(stable, rc2), Ordering::Greater);
        assert_eq!(compare_versions(stable, next_rc), Ordering::Less);
    }

    #[test]
    fn select_update_release_filters_drafts_invalid_mismatched_and_dismissed() {
        let releases = vec![
            GithubRelease {
                tag_name: "v4.0.0".into(),
                draft: true,
                prerelease: false,
            },
            GithubRelease {
                tag_name: "not-a-tag".into(),
                draft: false,
                prerelease: false,
            },
            GithubRelease {
                tag_name: "v3.6.0-rc1".into(),
                draft: false,
                prerelease: true,
            },
            GithubRelease {
                tag_name: "v3.6.0".into(),
                draft: false,
                prerelease: true, // mismatched flag
            },
            GithubRelease {
                tag_name: "v3.5.1".into(),
                draft: false,
                prerelease: false,
            },
        ];

        // Stable user ignores RC, draft, invalid, and mismatched tags; gets v3.5.1.
        let res = select_update_release("v3.5.0", "", &releases);
        assert!(res.available);
        assert_eq!(res.latest_version.as_deref(), Some("v3.5.1"));
        assert!(!res.is_prerelease);

        // Dismissed v3.5.1 suppresses v3.5.1.
        let dismissed = select_update_release("v3.5.0", "v3.5.1", &releases);
        assert!(!dismissed.available);

        // RC user sees newer RC v3.6.0-rc1 (and ignores draft v4.0.0).
        let rc_res = select_update_release("v3.5.0-rc2", "", &releases);
        assert!(rc_res.available);
        assert_eq!(rc_res.latest_version.as_deref(), Some("v3.6.0-rc1"));
        assert!(rc_res.is_prerelease);

        // RC user upgraded to same stable version sees v3.5.0 > v3.5.0-rc2.
        let rc_to_stable = select_update_release(
            "v3.5.0-rc2",
            "",
            &[GithubRelease {
                tag_name: "v3.5.0".into(),
                draft: false,
                prerelease: false,
            }],
        );
        assert!(rc_to_stable.available);
        assert_eq!(rc_to_stable.latest_version.as_deref(), Some("v3.5.0"));
        assert!(!rc_to_stable.is_prerelease);
    }

    #[test]
    fn pagination_follows_same_origin_and_rejects_cross_origin_or_loop() {
        let base = "https://api.example.test/repos/a/b/releases?per_page=1";
        let page2 = "https://api.example.test/repos/a/b/releases?page=2";
        let mock = MockHttpClient::new();
        mock.set_response(
            base,
            ok_json(
                r#"[{"tag_name":"v3.5.0","draft":false,"prerelease":false}]"#,
                Some(&format!(
                    r#"<{page2}>; rel="next", <https://api.example.test/last>; rel="last""#
                )),
            ),
        );
        mock.set_response(
            page2,
            ok_json(
                r#"[{"tag_name":"v3.5.2","draft":false,"prerelease":false}]"#,
                None,
            ),
        );

        let all = fetch_all_github_releases(&mock, base, 1000).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(mock.calls(), vec![base.to_string(), page2.to_string()]);

        // Cross-origin next link is rejected.
        assert!(parse_next_release_url(
            r#"<https://evil.example.test/releases?page=2>; rel="next""#,
            base
        )
        .is_err());

        // Infinite pagination stops at MAX_UPDATE_PAGES.
        let loop_mock = MockHttpClient::new();
        loop_mock.set_response(
            base,
            ok_json("[]", Some(&format!(r#"<{base}>; rel="next""#))),
        );
        assert!(fetch_all_github_releases(&loop_mock, base, 1000).is_err());
        assert_eq!(loop_mock.calls().len(), MAX_UPDATE_PAGES);
    }

    #[test]
    fn check_for_update_is_offline_safe_on_http_errors_and_bad_payloads() {
        let url = "https://api.example.test/releases";
        let dir = tempfile::tempdir().unwrap();
        let dismissed = dir.path().join("dismissed_update.txt");

        for status in [403u16, 429u16, 500u16] {
            let mock = MockHttpClient::new();
            mock.set_response(
                url,
                HttpResponse {
                    status,
                    body: b"error".to_vec(),
                    headers: BTreeMap::new(),
                },
            );
            let res = check_for_update(&mock, "v3.5.0", url, &dismissed, 500);
            assert!(!res.available, "status={status}");
        }

        // Timeout / transport error
        let timeout_mock = MockHttpClient::new();
        timeout_mock.set_error(url, "timed out");
        assert!(!check_for_update(&timeout_mock, "v3.5.0", url, &dismissed, 500).available);

        // Bad JSON
        let bad_json = MockHttpClient::new();
        bad_json.set_response(url, ok_json("{not json", None));
        assert!(!check_for_update(&bad_json, "v3.5.0", url, &dismissed, 500).available);

        // Oversized (> 2 MiB) response
        let huge = MockHttpClient::new();
        huge.set_response(
            url,
            HttpResponse {
                status: 200,
                body: vec![b' '; MAX_UPDATE_PAGE_BYTES + 1],
                headers: BTreeMap::new(),
            },
        );
        assert!(!check_for_update(&huge, "v3.5.0", url, &dismissed, 500).available);

        // Dismissed file integration
        save_dismissed_update_tag(&dismissed, "v3.5.1").unwrap();
        assert_eq!(
            read_dismissed_update_tag(&dismissed).as_deref(),
            Some("v3.5.1")
        );
        assert!(save_dismissed_update_tag(&dismissed, "invalid").is_err());

        let ok_mock = MockHttpClient::new();
        ok_mock.set_response(
            url,
            ok_json(
                r#"[{"tag_name":"v3.5.1","draft":false,"prerelease":false}]"#,
                None,
            ),
        );
        assert!(!check_for_update(&ok_mock, "v3.5.0", url, &dismissed, 500).available);
    }
}
