//! HTTP client contract for local `xiaomi-OCR-0` service (`docs/ocr-api.md`).

use crate::settings::AppSettings;
use serde::{Deserialize, Serialize};
use url::Url;

pub const NOT_DEPLOYED_MESSAGE: &str = "OCR 尚未部署";
pub const SERVICE_NAME: &str = "xiaomi-OCR-0";

#[derive(Debug, Clone, PartialEq)]
pub struct OcrLine {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub confidence: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OcrResult {
    pub success: bool,
    pub text: Option<String>,
    pub error: Option<String>,
    pub lines: Vec<OcrLine>,
}

impl OcrResult {
    pub fn ok(text: String, lines: Vec<OcrLine>) -> Self {
        Self {
            success: true,
            text: Some(text),
            error: None,
            lines,
        }
    }

    pub fn fail(error: impl Into<String>) -> Self {
        Self {
            success: false,
            text: None,
            error: Some(error.into()),
            lines: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OcrHealth {
    pub available: bool,
    pub message: String,
    pub service_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedEndpoint {
    pub base_url: String,
    pub is_https: bool,
    pub host: String,
    pub port: u16,
    pub base_path: String,
}

pub fn normalize_base_url(input: Option<&str>) -> Result<Option<ParsedEndpoint>, String> {
    let raw = input.unwrap_or("").trim();
    if raw.is_empty() {
        return Ok(None);
    }

    let parsed = Url::parse(raw).map_err(|_| "OCR 地址需要以 http:// 或 https:// 开头".to_string())?;
    let scheme = parsed.scheme();
    if scheme != "http" && scheme != "https" {
        return Err("OCR 地址需要以 http:// 或 https:// 开头".to_string());
    }

    let host = parsed
        .host_str()
        .filter(|h| !h.is_empty())
        .ok_or_else(|| "OCR 地址缺少主机名".to_string())?
        .to_string();
    let is_https = scheme == "https";
    let port = parsed
        .port_or_known_default()
        .unwrap_or(if is_https { 443 } else { 80 });
    let trimmed_path = parsed.path().trim_end_matches('/').to_string();
    let authority_port = parsed
        .port()
        .map(|p| format!(":{p}"))
        .unwrap_or_default();
    let host_repr = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.clone()
    };
    let base_url = format!("{scheme}://{host_repr}{authority_port}{trimmed_path}");

    Ok(Some(ParsedEndpoint {
        base_url,
        is_https,
        host: host.trim_matches(|c| c == '[' || c == ']').to_string(),
        port,
        base_path: trimmed_path,
    }))
}

pub fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OcrWireRequest<'a> {
    image_base64: String,
    language: &'a str,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OcrWireHealth {
    #[allow(dead_code)]
    name: Option<String>,
    status: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OcrWireResponse {
    ok: bool,
    text: Option<String>,
    error: Option<String>,
    lines: Option<Vec<OcrWireLine>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OcrWireLine {
    text: Option<String>,
    #[serde(default)]
    x: f64,
    #[serde(default)]
    y: f64,
    #[serde(default)]
    width: f64,
    #[serde(default)]
    height: f64,
    confidence: Option<f64>,
}

pub fn build_ocr_request_json(image_png: &[u8], language: &str) -> String {
    let lang = if language.trim().is_empty() {
        "zh-CN"
    } else {
        language.trim()
    };
    let req = OcrWireRequest {
        image_base64: encode_base64(image_png),
        language: lang,
    };
    serde_json::to_string(&req).unwrap_or_else(|_| "{}".to_string())
}

pub fn parse_health_response(status_code: u16, body: &str) -> OcrHealth {
    if status_code == 404 || status_code == 501 {
        return OcrHealth {
            available: false,
            message: NOT_DEPLOYED_MESSAGE.to_string(),
            service_name: Some(SERVICE_NAME.to_string()),
        };
    }
    if !(200..300).contains(&status_code) {
        return OcrHealth {
            available: false,
            message: format!("OCR 服务返回 {status_code}"),
            service_name: Some(SERVICE_NAME.to_string()),
        };
    }

    if !body.trim().is_empty() {
        if let Ok(parsed) = serde_json::from_str::<OcrWireHealth>(body) {
            if let Some(status) = parsed.status {
                if !status.eq_ignore_ascii_case("ok") && !status.eq_ignore_ascii_case("healthy") {
                    return OcrHealth {
                        available: false,
                        message: format!("OCR 服务未就绪：{status}"),
                        service_name: Some(SERVICE_NAME.to_string()),
                    };
                }
            }
        }
    }

    OcrHealth {
        available: true,
        message: "OCR 服务可用".to_string(),
        service_name: Some(SERVICE_NAME.to_string()),
    }
}

pub fn parse_ocr_response(status_code: u16, body: &str) -> OcrResult {
    if status_code == 404 || status_code == 501 {
        return OcrResult::fail(NOT_DEPLOYED_MESSAGE);
    }
    if !(200..300).contains(&status_code) {
        return OcrResult::fail(format!("OCR 服务返回 {status_code}"));
    }
    if body.trim().is_empty() {
        return OcrResult::fail("OCR 服务返回了空内容");
    }

    let Ok(parsed) = serde_json::from_str::<OcrWireResponse>(body) else {
        return OcrResult::fail("OCR 服务返回了无法解析的内容");
    };

    if !parsed.ok {
        let msg = parsed
            .error
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("OCR 服务识别失败");
        return OcrResult::fail(msg);
    }

    let Some(text) = parsed.text else {
        return OcrResult::fail("OCR 服务未返回文本");
    };

    let mut lines = Vec::new();
    if let Some(raw_lines) = parsed.lines {
        for line in raw_lines {
            if let Some(line_text) = line.text {
                if !line_text.is_empty() {
                    lines.push(OcrLine {
                        text: line_text,
                        x: line.x,
                        y: line.y,
                        width: line.width,
                        height: line.height,
                        confidence: line.confidence,
                    });
                }
            }
        }
    }

    OcrResult::ok(text, lines)
}

#[derive(Debug, Clone)]
pub enum OcrClient {
    Stub,
    Http {
        endpoint: ParsedEndpoint,
        timeout_ms: i32,
    },
}

impl OcrClient {
    pub fn from_settings(settings: &AppSettings) -> Self {
        let mut normalized = settings.clone();
        normalized.normalize();
        match normalize_base_url(Some(&normalized.ocr_base_url)) {
            Ok(Some(endpoint)) => Self::Http {
                endpoint,
                timeout_ms: normalized.ocr_timeout_seconds * 1000,
            },
            _ => Self::Stub,
        }
    }

    pub fn is_configured(&self) -> bool {
        matches!(self, Self::Http { .. })
    }

    pub fn check_health(&self) -> OcrHealth {
        match self {
            Self::Stub => OcrHealth {
                available: false,
                message: NOT_DEPLOYED_MESSAGE.to_string(),
                service_name: Some(SERVICE_NAME.to_string()),
            },
            Self::Http {
                endpoint,
                timeout_ms,
            } => {
                let path = format!("{}/v1/health", endpoint.base_path);
                match http_request(endpoint, *timeout_ms, "GET", &path, None) {
                    Ok((status, body)) => parse_health_response(status, &body),
                    Err(err) => OcrHealth {
                        available: false,
                        message: err,
                        service_name: Some(SERVICE_NAME.to_string()),
                    },
                }
            }
        }
    }

    pub fn recognize(&self, image_png: &[u8], language: &str) -> OcrResult {
        match self {
            Self::Stub => OcrResult::fail(NOT_DEPLOYED_MESSAGE),
            Self::Http {
                endpoint,
                timeout_ms,
            } => {
                if image_png.is_empty() {
                    return OcrResult::fail("没有可识别的图像");
                }
                let payload = build_ocr_request_json(image_png, language);
                let path = format!("{}/v1/ocr", endpoint.base_path);
                match http_request(
                    endpoint,
                    *timeout_ms,
                    "POST",
                    &path,
                    Some(payload.as_bytes()),
                ) {
                    Ok((status, body)) => parse_ocr_response(status, &body),
                    Err(err) => OcrResult::fail(err),
                }
            }
        }
    }
}

#[cfg(windows)]
fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn http_request(
    endpoint: &ParsedEndpoint,
    timeout_ms: i32,
    method: &str,
    path: &str,
    body: Option<&[u8]>,
) -> Result<(u16, String), String> {
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::Networking::WinHttp::*;

    struct HandleGuard(*mut core::ffi::c_void);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: valid WinHTTP handle opened by WinHttpOpen/Connect/OpenRequest.
                unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }

    let ua = to_wide_null("xPrtSc/0.1.0");
    // SAFETY: WinHttpOpen takes valid wide strings or null.
    let session = HandleGuard(unsafe {
        WinHttpOpen(
            ua.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            std::ptr::null(),
            std::ptr::null(),
            0,
        )
    });
    if session.0.is_null() {
        return Err(format!("无法初始化网络请求（错误码 {}）", unsafe {
            GetLastError()
        }));
    }

    let t = timeout_ms.max(1000);
    unsafe { WinHttpSetTimeouts(session.0, t, t, t, t) };

    let host_w = to_wide_null(&endpoint.host);
    let connect = HandleGuard(unsafe {
        WinHttpConnect(session.0, host_w.as_ptr(), endpoint.port, 0)
    });
    if connect.0.is_null() {
        return Err(format!("无法连接 OCR 服务（错误码 {}）", unsafe {
            GetLastError()
        }));
    }

    let method_w = to_wide_null(method);
    let path_w = to_wide_null(if path.is_empty() { "/" } else { path });
    let flags = if endpoint.is_https {
        WINHTTP_FLAG_SECURE
    } else {
        0
    };
    let request = HandleGuard(unsafe {
        WinHttpOpenRequest(
            connect.0,
            method_w.as_ptr(),
            path_w.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            flags,
        )
    });
    if request.0.is_null() {
        return Err(format!("无法创建 OCR 请求（错误码 {}）", unsafe {
            GetLastError()
        }));
    }

    let headers = to_wide_null("Accept: application/json\r\nContent-Type: application/json\r\n");
    let (data_ptr, data_len) = match body {
        Some(bytes) => (bytes.as_ptr() as *const core::ffi::c_void, bytes.len() as u32),
        None => (std::ptr::null(), 0),
    };

    let sent = unsafe {
        WinHttpSendRequest(
            request.0,
            headers.as_ptr(),
            u32::MAX,
            data_ptr as *mut _,
            data_len,
            data_len,
            0,
        )
    };
    if sent == 0 {
        let code = unsafe { GetLastError() };
        if code == ERROR_WINHTTP_TIMEOUT {
            return Err("OCR 请求超时".to_string());
        }
        return Err(format!("无法连接 OCR 服务（错误码 {code}）"));
    }

    let received = unsafe { WinHttpReceiveResponse(request.0, std::ptr::null_mut()) };
    if received == 0 {
        let code = unsafe { GetLastError() };
        if code == ERROR_WINHTTP_TIMEOUT {
            return Err("OCR 请求超时".to_string());
        }
        return Err(format!("无法连接 OCR 服务（错误码 {code}）"));
    }

    let mut status_code: u32 = 0;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let ok_status = unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            &mut status_code as *mut u32 as *mut _,
            &mut size,
            std::ptr::null_mut(),
        )
    };
    if ok_status == 0 {
        return Err("无法读取 OCR 响应状态码".to_string());
    }

    let mut out = Vec::new();
    loop {
        let mut avail: u32 = 0;
        if unsafe { WinHttpQueryDataAvailable(request.0, &mut avail) } == 0 {
            return Err("读取 OCR 响应失败".to_string());
        }
        if avail == 0 {
            break;
        }
        let mut chunk = vec![0u8; avail as usize];
        let mut read: u32 = 0;
        if unsafe {
            WinHttpReadData(
                request.0,
                chunk.as_mut_ptr() as *mut _,
                avail,
                &mut read,
            )
        } == 0
        {
            return Err("读取 OCR 响应数据失败".to_string());
        }
        if read == 0 {
            break;
        }
        out.extend_from_slice(&chunk[..read as usize]);
    }

    Ok((
        status_code as u16,
        String::from_utf8_lossy(&out).into_owned(),
    ))
}

#[cfg(not(windows))]
fn http_request(
    _endpoint: &ParsedEndpoint,
    _timeout_ms: i32,
    _method: &str,
    _path: &str,
    _body: Option<&[u8]>,
) -> Result<(u16, String), String> {
    Err("仅支持 Windows".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stub_is_not_configured_and_does_not_invent_text() {
        let client = OcrClient::Stub;
        assert!(!client.is_configured());
        let health = client.check_health();
        assert!(!health.available);
        assert_eq!(health.message, NOT_DEPLOYED_MESSAGE);

        let result = client.recognize(&[1, 2, 3], "zh-CN");
        assert!(!result.success);
        assert!(result.text.is_none());
        assert_eq!(result.error.as_deref(), Some(NOT_DEPLOYED_MESSAGE));
        assert!(result.lines.is_empty());
    }

    #[test]
    fn empty_url_creates_stub() {
        let client = OcrClient::from_settings(&AppSettings {
            ocr_base_url: "  ".to_string(),
            ..Default::default()
        });
        assert!(!client.is_configured());
    }

    #[test]
    fn invalid_urls_are_rejected() {
        for input in ["ftp://127.0.0.1/ocr", "not a url", "/tmp/ocr"] {
            assert!(normalize_base_url(Some(input)).is_err(), "{input} should fail");
        }
    }

    #[test]
    fn valid_url_normalizes_trailing_slash() {
        let ep = normalize_base_url(Some(" http://127.0.0.1:18765/ "))
            .unwrap()
            .unwrap();
        assert_eq!(ep.base_url, "http://127.0.0.1:18765");
        assert_eq!(ep.host, "127.0.0.1");
        assert_eq!(ep.port, 18765);
        assert!(!ep.is_https);
    }

    #[test]
    fn request_and_success_response_match_contract() {
        let payload = build_ocr_request_json(&[9, 8, 7], "zh-CN");
        assert!(payload.contains("imageBase64"));
        assert!(payload.contains("zh-CN"));

        let json = r#"{"ok":true,"text":"你好","lines":[{"text":"你好","x":1,"y":2,"width":10,"height":8,"confidence":0.9}]}"#;
        let result = parse_ocr_response(200, json);
        assert!(result.success);
        assert_eq!(result.text.as_deref(), Some("你好"));
        assert_eq!(result.lines.len(), 1);
        assert_eq!(result.lines[0].text, "你好");
    }

    #[test]
    fn server_error_does_not_adopt_fake_text() {
        let res = parse_ocr_response(500, r#"{"ok":false,"text":"不要采用这段文字"}"#);
        assert!(!res.success);
        assert!(res.text.is_none());
        assert!(res.error.as_deref().unwrap().contains("500"));
    }

    #[test]
    fn not_found_is_reported_as_not_deployed() {
        let res = parse_ocr_response(404, "");
        assert!(!res.success);
        assert_eq!(res.error.as_deref(), Some(NOT_DEPLOYED_MESSAGE));
    }

    #[test]
    fn garbage_json_is_error_without_text() {
        let res = parse_ocr_response(200, "not-json");
        assert!(!res.success);
        assert!(res.text.is_none());
        assert_eq!(res.error.as_deref(), Some("OCR 服务返回了无法解析的内容"));
    }
}
