//! Link and image source checks shared by the rndr projectors and HTML.
//!
//! `Link` stays on rndr's `http` / `https` / `mailto` allowlist. Markdown in
//! the HTML document may also use a same-document path or fragment. Image
//! `src` is a filesystem path or an `http` / `https` URL.

use rndr_core::{OpenUrlError, check_url};

/// A destination that can be written as `href`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Href {
    /// Checked, scheme-lowercased URL, or a relative path.
    pub url: String,
    /// `http` or `https`. Those are the links that navigate a browsing context.
    pub external: bool,
}

/// `Link` href. Relative paths are refused; rndr opens only the allowlist.
#[cfg(test)]
pub(crate) fn link_href(raw: &str) -> Result<Href, String> {
    check_url(raw)
        .map(href_from_checked)
        .map_err(|err| err.to_string())
}

/// HTML `Link` href. Accepts the `http` / `https` / `mailto` allowlist plus
/// same-site root-relative paths (`/…`) and fragments (`#…`).
///
/// Refused schemes (`javascript:`, `data:`, `file:`) and protocol-relative
/// `//host` URLs still fail with an error.
pub(crate) fn html_link_href(raw: &str) -> Result<Href, String> {
    let trimmed = raw.trim();
    match check_url(trimmed) {
        Ok(url) => Ok(href_from_checked(url)),
        Err(OpenUrlError::UnsupportedScheme(scheme)) => {
            Err(OpenUrlError::UnsupportedScheme(scheme).to_string())
        }
        Err(err) => {
            if (trimmed.starts_with('/') || trimmed.starts_with('#'))
                && let Some(href) = relative_href(trimmed)
            {
                return Ok(href);
            }
            Err(err.to_string())
        }
    }
}

/// Markdown destination. The allowlist, plus a relative path or fragment.
///
/// A refused scheme (`javascript:`, `data:`, `file:`) and a protocol-relative
/// `//host` are `None`, so the label is text and not an anchor.
pub(crate) fn markdown_href(raw: &str) -> Option<Href> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    match check_url(raw) {
        Ok(url) => Some(href_from_checked(url)),
        Err(OpenUrlError::UnsupportedScheme(_)) => None,
        Err(_) => relative_href(raw),
    }
}

fn href_from_checked(url: String) -> Href {
    let external = url.starts_with("http:") || url.starts_with("https:");
    Href { url, external }
}

/// Host of a canonical URL (`grapheme-lang.org` from `https://grapheme-lang.org/`).
pub(crate) fn site_host(canonical: Option<&str>) -> Option<String> {
    url_host(canonical?)
}

/// `true` when `url` is http(s) and its host is not `site_host`.
///
/// No site host means the page did not name a canonical origin, so nothing
/// is marked as leaving the site.
pub(crate) fn is_offsite(url: &str, site_host: Option<&str>) -> bool {
    let Some(site) = site_host else {
        return false;
    };
    match url_host(url) {
        Some(host) => !host.eq_ignore_ascii_case(site),
        None => false,
    }
}

fn url_host(url: &str) -> Option<String> {
    let lower = url.trim().to_ascii_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))?;
    let hostport = rest.split(['/', '?', '#']).next().unwrap_or("");
    let hostport = hostport.rsplit('@').next().unwrap_or("");
    let host = if let Some(rest) = hostport.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        hostport.split(':').next().unwrap_or("")
    };
    if host.is_empty() {
        None
    } else {
        Some(host.to_string())
    }
}

fn relative_href(url: &str) -> Option<Href> {
    if url.starts_with("//")
        || url.chars().any(|ch| {
            ch.is_whitespace()
                || ch.is_control()
                || matches!(ch, '\\' | '"' | '\'' | '<' | '>' | '`')
        })
    {
        return None;
    }
    if let Some((scheme, _)) = url.split_once(':')
        && !scheme.is_empty()
        && scheme.chars().all(|ch| ch.is_ascii_alphabetic())
    {
        return None;
    }
    Some(Href {
        url: url.to_string(),
        external: false,
    })
}

/// Where an `Image` `src` points.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ImageLoc<'a> {
    /// Blank after trim.
    Empty,
    /// `http` or `https` URL that passed [`check_url`].
    Remote(String),
    /// Filesystem path, including a Windows drive letter.
    Path(&'a str),
    /// A scheme or URL this crate will not put in a document or load.
    Rejected(&'static str),
}

/// Classify `src` without reading the file or the network.
pub(crate) fn locate_image(src: &str) -> ImageLoc<'_> {
    let src = src.trim();
    if src.is_empty() {
        return ImageLoc::Empty;
    }
    let Some((scheme, _)) = src.split_once(':') else {
        return ImageLoc::Path(src);
    };
    if scheme.len() == 1 && scheme.chars().all(|ch| ch.is_ascii_alphabetic()) {
        return ImageLoc::Path(src);
    }
    match scheme.to_ascii_lowercase().as_str() {
        "http" | "https" => match check_url(src) {
            Ok(url) => ImageLoc::Remote(url),
            Err(_) => ImageLoc::Rejected("not a valid image URL"),
        },
        _ => ImageLoc::Rejected("image src must be a filesystem path or an http(s) URL"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_keep_the_scheme_allowlist() {
        let https = link_href(" HTTPS://Example.com/a ").unwrap();
        assert_eq!(https.url, "https://Example.com/a");
        assert!(https.external);
        let mail = link_href("mailto:docs@grapheme-lang.org").unwrap();
        assert!(!mail.external);
        assert!(!is_offsite(
            "https://grapheme-lang.org/docs",
            site_host(Some("https://grapheme-lang.org/")).as_deref()
        ));
        assert!(is_offsite(
            "https://github.com/EntasisLabs/grapheme",
            site_host(Some("https://Grapheme-Lang.org/docs")).as_deref()
        ));
        assert!(!is_offsite("https://github.com/EntasisLabs/grapheme", None));
        assert!(link_href("javascript:alert(1)").is_err());
        assert!(link_href("/docs").is_err());
        assert!(link_href("").is_err());
    }

    #[test]
    fn html_links_allow_root_relative_and_fragments() {
        let docs = html_link_href("/docs/quickstart").unwrap();
        assert_eq!(docs.url, "/docs/quickstart");
        assert!(!docs.external);
        let frag = html_link_href("#install").unwrap();
        assert_eq!(frag.url, "#install");
        assert!(!frag.external);
        assert!(html_link_href("javascript:alert(1)").is_err());
        assert!(html_link_href("data:text/html,hi").is_err());
        assert!(html_link_href("//evil.example/a").is_err());
        assert!(html_link_href("").is_err());
    }

    #[test]
    fn markdown_allows_relative_paths_and_refuses_other_schemes() {
        let path = markdown_href("/docs/quickstart").unwrap();
        assert_eq!(path.url, "/docs/quickstart");
        assert!(!path.external);
        assert!(markdown_href("#install").unwrap().url == "#install");
        assert!(markdown_href("javascript:alert(1)").is_none());
        assert!(markdown_href("//evil.example/a").is_none());
        assert!(markdown_href("data:text/html,hi").is_none());
    }

    #[test]
    fn images_accept_paths_and_http_urls() {
        assert!(matches!(
            locate_image(" mark.png "),
            ImageLoc::Path("mark.png")
        ));
        assert!(matches!(
            locate_image("https://grapheme-lang.org/a.png"),
            ImageLoc::Remote(_)
        ));
        assert!(matches!(
            locate_image("C:/a.png"),
            ImageLoc::Path("C:/a.png")
        ));
        assert!(matches!(
            locate_image("javascript:alert(1)"),
            ImageLoc::Rejected(_)
        ));
        assert!(matches!(locate_image(""), ImageLoc::Empty));
        assert!(matches!(locate_image("https://"), ImageLoc::Rejected(_)));
    }
}
