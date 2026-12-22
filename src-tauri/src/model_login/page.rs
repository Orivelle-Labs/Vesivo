//! The callback response is selected only by outcome. No request fields,
//! credentials or provider error strings are interpolated into the page.
use base64::{Engine, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};

pub(super) enum Page {
    Success,
    Incomplete,
    Invalid,
}

fn success() -> (String, String) {
    // CSS is hashed as parsed by HTML, including on CRLF checkouts.
    let css = include_str!("success.css").replace("\r\n", "\n");
    let digest = STANDARD.encode(Sha256::digest(css.as_bytes()));
    let mark = include_str!("../../../client/assets/vesivo-mark.svg").trim();
    // The page applies its own fade. Move the SVG's one inline style into
    // the approved stylesheet so the callback never needs unsafe-inline.
    let lake = include_str!("../../../client/assets/overview-lake.svg")
        .trim()
        .replace("mask=\"url(#fading)\"", "")
        .replace("style=\"mix-blend-mode:multiply\"", "class=\"paper-grain\"");
    let body = include_str!("success.html")
        .replace("<!--CSS-->", &css)
        .replace("<!--MARK-->", mark)
        .replace("<!--LAKE-->", &lake);
    (body, format!("; style-src 'sha256-{digest}'"))
}

impl Page {
    pub(super) fn response(self) -> String {
        let notice = |text: &str| {
            format!(
                "<!doctype html><html lang=\"zh-CN\"><meta charset=utf-8><title>Vesivo</title><main><h2>Vesivo</h2><p>{text}</p></main></html>"
            )
        };
        let (status, body, style) = match self {
            Self::Success => {
                let (body, style) = success();
                ("200 OK", body, style)
            }
            Self::Incomplete => (
                "200 OK",
                notice("授权未完成，请返回 Vesivo。"),
                String::new(),
            ),
            Self::Invalid => (
                "400 Bad Request",
                notice("请从 Vesivo 发起登录。"),
                String::new(),
            ),
        };
        format!(
            "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
             Cache-Control: no-store\r\nContent-Security-Policy: default-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'{style}\r\n\
             Referrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_verified_success_serves_the_self_contained_page_with_its_exact_style_hash() {
        let wire = Page::Success.response();
        let (headers, html) = wire.split_once("\r\n\r\n").unwrap();
        assert!(headers.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(headers.contains(&format!("Content-Length: {}\r\n", html.len())));
        for value in [
            "Cache-Control: no-store",
            "Referrer-Policy: no-referrer",
            "default-src 'none'",
            "frame-ancestors 'none'",
            "base-uri 'none'",
            "form-action 'none'",
        ] {
            assert!(headers.contains(value));
        }
        let css = html
            .split_once("<style>")
            .unwrap()
            .1
            .split_once("</style>")
            .unwrap()
            .0;
        let hash = STANDARD.encode(Sha256::digest(css.as_bytes()));
        assert!(headers.contains(&format!("style-src 'sha256-{hash}'\r\n")));
        assert!(!headers.contains("unsafe-inline"));
        assert!(html.contains("<h1>ChatGPT 授权成功</h1>"));
        assert!(html.contains("返回 Vesivo 选择模型并保存"));
        assert!(html.contains("class=\"success-mark\""));
        assert!(html.contains("class=\"paper-grain\""));
        assert_eq!(html.matches("<svg ").count(), 3);
        for forbidden in [
            "<!--",
            "<script",
            "<form",
            " style=",
            " src=",
            "href=\"http",
            "url(http",
            "@import",
            "code=",
            "state=",
            "access_token",
        ] {
            assert!(!html.contains(forbidden), "{forbidden}");
        }
        for (page, status, text) in [
            (Page::Invalid, "400 Bad Request", "请从 Vesivo 发起登录"),
            (Page::Incomplete, "200 OK", "授权未完成"),
        ] {
            let wire = page.response();
            assert!(wire.starts_with(&format!("HTTP/1.1 {status}\r\n")));
            assert!(wire.contains(text));
            assert!(!wire.contains("授权成功") && !wire.contains("style-src"));
        }
    }
}
