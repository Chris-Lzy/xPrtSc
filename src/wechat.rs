//! WeChat process and window class identifiers for yielding Alt+A cleanly.

pub const PROCESS_NAMES: &[&str] = &[
    "WeChat",
    "Weixin",
    "WeChatApp",
    "WeChatAppEx",
    "WeChatPlayer",
    "WeChatOCR",
    "WeChatUtility",
];

pub const WINDOW_CLASSES: &[&str] = &[
    "WeChatMainWndForPC",
    "WeChatLoginWndForPC",
    "WeChatMiniProgramWnd",
    "WeChatFileListWnd",
    "WeixinMainWndForPC",
];

pub fn normalize_process_name(process_name: Option<&str>) -> String {
    let Some(raw) = process_name else {
        return String::new();
    };
    let trimmed = raw.trim();
    if trimmed.len() >= 4 && trimmed[trimmed.len() - 4..].eq_ignore_ascii_case(".exe") {
        trimmed[..trimmed.len() - 4].to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn is_wechat_process_name(process_name: Option<&str>) -> bool {
    let name = normalize_process_name(process_name);
    if name.is_empty() {
        return false;
    }
    PROCESS_NAMES
        .iter()
        .any(|known| name.eq_ignore_ascii_case(known))
}

pub fn is_wechat_window_class(class_name: Option<&str>) -> bool {
    let Some(raw) = class_name else {
        return false;
    };
    let name = raw.trim();
    if name.is_empty() {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    if lower.starts_with("wechat") || lower.starts_with("weixin") {
        return true;
    }
    WINDOW_CLASSES
        .iter()
        .any(|known| name.eq_ignore_ascii_case(known))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_process_names_match() {
        for name in [
            "WeChat",
            "WeChat.exe",
            "wechat.EXE",
            "Weixin",
            "Weixin.exe",
            "WeChatAppEx",
            "WeChatOCR",
        ] {
            assert!(is_wechat_process_name(Some(name)), "expected match: {name}");
        }
    }

    #[test]
    fn other_process_names_do_not_match() {
        for name in [
            None,
            Some(""),
            Some("   "),
            Some("chrome"),
            Some("WeChatAppEx2"),
            Some("NotWeChat"),
            Some("QQ"),
        ] {
            assert!(!is_wechat_process_name(name), "unexpected match: {name:?}");
        }
    }

    #[test]
    fn wechat_window_classes_match() {
        for cls in [
            "WeChatMainWndForPC",
            "wechatloginwndforpc",
            "WeixinMainWndForPC",
            "WeChatSomethingNew",
        ] {
            assert!(is_wechat_window_class(Some(cls)), "expected match: {cls}");
        }
    }

    #[test]
    fn generic_window_classes_do_not_match() {
        for cls in [
            None,
            Some(""),
            Some("Chrome_WidgetWin_0"),
            Some("Qt51514QWindowIcon"),
            Some("NotWeChatWindow"),
        ] {
            assert!(!is_wechat_window_class(cls), "unexpected match: {cls:?}");
        }
    }
}
