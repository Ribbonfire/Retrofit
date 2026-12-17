//! The address of a folder that files are fetched from: the updater's compiled-in feed, or an item's pictures on
//! Steam's servers. HTTPS only, except in the `local-feed` test build, which also accepts plain HTTP to 127.0.0.1.

use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Url {
    pub secure: bool,
    pub host: String,
    pub port: u16,
    /// Starts and ends with '/', so a file name can be appended directly.
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadUrl(String);

impl fmt::Display for BadUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

// The only host the test build may reach over plain HTTP.
#[cfg(feature = "local-feed")]
const LOCAL_HOST: &str = "127.0.0.1";

impl Url {
    pub fn parse(text: &str) -> Result<Self, BadUrl> {
        let bad = |why: &str| BadUrl(format!("the address '{text}' {why}"));
        let (secure, rest) = if let Some(rest) = text.strip_prefix("https://") {
            (true, rest)
        } else if let Some(rest) = text.strip_prefix("http://") {
            (false, rest)
        } else {
            return Err(bad("is not https://"));
        };
        let (authority, path) = rest
            .find('/')
            .map(|slash| rest.split_at(slash))
            .ok_or_else(|| bad("names no folder"))?;
        let (host, port) = match authority.split_once(':') {
            Some((host, port)) => {
                let port = port
                    .bytes()
                    .all(|b| b.is_ascii_digit())
                    .then(|| port.parse::<u16>().ok())
                    .flatten()
                    .filter(|&port| port != 0)
                    .ok_or_else(|| bad("has a bad port"))?;
                (host, port)
            }
            None => (authority, if secure { 443 } else { 80 }),
        };
        let host_ok = !host.is_empty()
            && host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
        if !host_ok {
            return Err(bad("has a bad host"));
        }
        if !secure && !plain_http_allowed(host) {
            return Err(bad("is not https://"));
        }
        let path_ok = path.ends_with('/')
            && path
                .bytes()
                .all(|b| b.is_ascii_graphic() && !matches!(b, b'?' | b'#' | b'\\' | b'%'));
        if !path_ok {
            return Err(bad("does not end in a plain folder path"));
        }
        Ok(Self {
            secure,
            host: host.to_owned(),
            port,
            path: path.to_owned(),
        })
    }
}

#[cfg(not(feature = "local-feed"))]
fn plain_http_allowed(_host: &str) -> bool {
    false
}

#[cfg(feature = "local-feed")]
fn plain_http_allowed(host: &str) -> bool {
    host == LOCAL_HOST
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_github_release_folder_reads_as_https_on_443() {
        assert_eq!(
            Url::parse("https://github.com/owner/repo/releases/latest/download/"),
            Ok(Url {
                secure: true,
                host: "github.com".to_owned(),
                port: 443,
                path: "/owner/repo/releases/latest/download/".to_owned(),
            })
        );
        assert_eq!(
            Url::parse("https://example.org:8443/feed/").map(|url| url.port),
            Ok(8443)
        );
    }

    #[test]
    fn anything_but_a_plain_https_folder_is_refused() {
        for text in [
            "ftp://example.org/feed/",
            "https://example.org",
            "https://example.org/feed",
            "https://example.org/feed/?x=1/",
            "https://example.org/a b/",
            "https://example.org/%2e%2e/",
            "https://user:pass@example.org/feed/",
            "https://example.org:0/feed/",
            "https://example.org:65536/feed/",
            "https://example.org:+443/feed/",
            "https:///feed/",
            "https://exa_mple.org/feed/",
        ] {
            assert!(Url::parse(text).is_err(), "{text}");
        }
    }

    #[cfg(not(feature = "local-feed"))]
    #[test]
    fn a_release_build_takes_no_plain_http_not_even_local() {
        for text in ["http://127.0.0.1:8765/", "http://example.org/feed/"] {
            assert_eq!(
                Url::parse(text).map_err(|error| error.to_string()),
                Err(format!("the address '{text}' is not https://"))
            );
        }
    }

    #[cfg(feature = "local-feed")]
    #[test]
    fn the_test_build_takes_plain_http_to_the_loopback_address_only() {
        assert_eq!(
            Url::parse("http://127.0.0.1:8765/"),
            Ok(Url {
                secure: false,
                host: "127.0.0.1".to_owned(),
                port: 8765,
                path: "/".to_owned(),
            })
        );
        for text in [
            "http://localhost:8765/",
            "http://127.0.0.2:8765/",
            "http://example.org/feed/",
        ] {
            assert!(Url::parse(text).is_err(), "{text}");
        }
    }
}
