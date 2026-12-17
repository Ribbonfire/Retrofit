//! A preview image's address, as Steam gives it for an item: `https://<host>/ugc/<number>/<SHA-1>/`. Only Steam's own
//! image hosts and that form are accepted, so no other server is ever contacted, and the hash, which names the image's
//! content, names its files too.

use crate::http::url::Url;

/// Steam's image host, and the host it used before for the same files.
const HOSTS: [&str; 2] = [
    "images.steamusercontent.com",
    "steamuserimages-a.akamaihd.net",
];
const HTTPS_PORT: u16 = 443;
const HASH_LEN: usize = 40;

#[derive(Debug, PartialEq, Eq)]
pub struct Address {
    pub folder: Url,
    /// The image in the folder: its hash as Steam writes it, with the slash it ends in.
    pub name: String,
    /// The hash in lower case.
    pub hash: String,
}

impl Address {
    pub fn parse(preview: &str) -> Result<Self, String> {
        let bad = || format!("the preview address '{preview}' is not one of Steam's");
        let mut folder = Url::parse(preview).map_err(|_| bad())?;
        // `Url` accepts plain HTTP only for this PC, which is none of these hosts.
        let steams = folder.port == HTTPS_PORT && HOSTS.contains(&folder.host.as_str());
        let parts: Vec<&str> = folder.path.split('/').collect();
        let &["", "ugc", number, hash, ""] = &parts[..] else {
            return Err(bad());
        };
        let formed = !number.is_empty()
            && number.bytes().all(|byte| byte.is_ascii_digit())
            && hash.len() == HASH_LEN
            && hash.bytes().all(|byte| byte.is_ascii_hexdigit());
        if !(steams && formed) {
            return Err(bad());
        }
        let (path, name, hash) = (
            format!("/ugc/{number}/"),
            format!("{hash}/"),
            hash.to_ascii_lowercase(),
        );
        folder.path = path;
        Ok(Self { folder, name, hash })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "0B984E8AED388E7132FC41504D84DA9F13972F97";

    #[test]
    fn steams_address_splits_into_the_folder_and_the_image() {
        for host in HOSTS {
            let address =
                Address::parse(&format!("https://{host}/ugc/10046465540391830296/{HASH}/"))
                    .expect("Steam's");
            assert_eq!(address.folder.host, host);
            assert_eq!(address.folder.path, "/ugc/10046465540391830296/");
            assert_eq!(address.name, format!("{HASH}/"));
            assert_eq!(address.hash, HASH.to_ascii_lowercase());
        }
    }

    #[test]
    fn any_other_address_is_refused() {
        let host = HOSTS[0];
        for other in [
            String::new(),
            format!("http://{host}/ugc/1/{HASH}/"),
            format!("http://{host}:443/ugc/1/{HASH}/"),
            format!("https://{host}:8443/ugc/1/{HASH}/"),
            format!("https://{host}.example.org/ugc/1/{HASH}/"),
            format!("https://example.org/ugc/1/{HASH}/"),
            format!("https://example.org@{host}/ugc/1/{HASH}/"),
            format!("https://{host}/ugc/1/{HASH}"),
            format!("https://{host}/ugc/1/{HASH}/?imw=64"),
            format!("https://{host}/ugc/1/{HASH}/more/"),
            format!("https://{host}/other/1/{HASH}/"),
            format!("https://{host}/ugc//{HASH}/"),
            format!("https://{host}/ugc/x1/{HASH}/"),
            format!("https://{host}/ugc/1/{}/", &HASH[1..]),
            format!("https://{host}/ugc/1/{}../", &HASH[2..]),
            format!("https://{host}/ugc/1/{}G/", &HASH[1..]),
        ] {
            let why = Address::parse(&other).expect_err(&other);
            assert!(why.ends_with("is not one of Steam's"), "{why}");
        }
    }
}
