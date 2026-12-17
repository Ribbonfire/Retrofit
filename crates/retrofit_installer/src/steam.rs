//! Finds where Steam keeps a game, the way Steam itself records it: Steam's folder from the registry, the libraries
//! listed in its `libraryfolders.vdf`, and the game's folder name from that library's `appmanifest_<app>.acf`.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::ptr;

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW,
};
use windows_sys::core::PCWSTR;
use windows_sys::w;

// Steam keeps the list in steamapps; older clients kept it in config.
const LIBRARY_LISTS: [&str; 2] = [
    r"steamapps\libraryfolders.vdf",
    r"config\libraryfolders.vdf",
];

/// Every Steam library on this PC, Steam's own folder first, each once. Empty when Steam is not installed.
pub fn libraries() -> Vec<PathBuf> {
    let Some(steam) = steam_folder() else {
        return Vec::new();
    };
    let list = LIBRARY_LISTS
        .iter()
        .find_map(|list| std::fs::read_to_string(steam.join(list)).ok())
        .unwrap_or_default();
    let mut found = vec![steam];
    for library in library_paths(&list) {
        if !found.iter().any(|known| same_folder(known, &library)) {
            found.push(library);
        }
    }
    found
}

/// The folder `library` installed `app` into, as its appmanifest names it.
pub fn app_folder(library: &Path, app: u32) -> Option<PathBuf> {
    let steamapps = library.join("steamapps");
    let manifest =
        std::fs::read_to_string(steamapps.join(format!("appmanifest_{app}.acf"))).ok()?;
    let folder = install_dir(&manifest)?;
    Some(steamapps.join("common").join(folder))
}

// Steam's folder: HKCU's SteamPath, which the client writes at every start, else the installer's InstallPath.
fn steam_folder() -> Option<PathBuf> {
    let candidates: [(HKEY, PCWSTR, PCWSTR); 3] = [
        (
            HKEY_CURRENT_USER,
            w!(r"Software\Valve\Steam"),
            w!("SteamPath"),
        ),
        (
            HKEY_LOCAL_MACHINE,
            w!(r"SOFTWARE\WOW6432Node\Valve\Steam"),
            w!("InstallPath"),
        ),
        (
            HKEY_LOCAL_MACHINE,
            w!(r"SOFTWARE\Valve\Steam"),
            w!("InstallPath"),
        ),
    ];
    candidates
        .into_iter()
        .find_map(|(root, key, value)| registry_text(root, key, value))
        .map(|text| PathBuf::from(text.replace('/', r"\")))
}

fn registry_text(root: HKEY, key: PCWSTR, value: PCWSTR) -> Option<String> {
    let mut bytes = 0u32;
    // SAFETY: a size query: `key` and `value` are terminated wide strings, no data buffer, the size goes to `bytes`.
    let sized = unsafe {
        RegGetValueW(
            root,
            key,
            value,
            RRF_RT_REG_SZ,
            ptr::null_mut(),
            ptr::null_mut(),
            &mut bytes,
        )
    };
    if sized != ERROR_SUCCESS {
        return None;
    }
    let mut text = vec![0u16; (bytes as usize).div_ceil(2)];
    // SAFETY: `text` holds `bytes` bytes, the size the query returned; RegGetValueW terminates the string within it.
    let read = unsafe {
        RegGetValueW(
            root,
            key,
            value,
            RRF_RT_REG_SZ,
            ptr::null_mut(),
            text.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if read != ERROR_SUCCESS {
        return None;
    }
    let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
    let text = OsString::from_wide(&text[..end])
        .to_string_lossy()
        .into_owned();
    (!text.is_empty()).then_some(text)
}

fn same_folder(a: &Path, b: &Path) -> bool {
    let normal = |path: &Path| path.to_string_lossy().trim_end_matches('\\').to_lowercase();
    normal(a) == normal(b)
}

// The `"path"` values of `libraryfolders.vdf`, a Valve KeyValues text whose strings escape `\` and `"`.
fn library_paths(vdf: &str) -> Vec<PathBuf> {
    vdf.lines()
        .filter_map(|line| match quoted(line).as_slice() {
            [key, value] if key.eq_ignore_ascii_case("path") => Some(PathBuf::from(value)),
            _ => None,
        })
        .collect()
}

// The appmanifest's `"installdir"`. It must be a single folder name; a value that would escape `steamapps\common` is
// refused.
fn install_dir(acf: &str) -> Option<String> {
    let folder = acf.lines().find_map(|line| match quoted(line).as_slice() {
        [key, value] if key.eq_ignore_ascii_case("installdir") => Some(value.clone()),
        _ => None,
    })?;
    let plain =
        !folder.is_empty() && folder != "." && folder != ".." && !folder.contains(['\\', '/', ':']);
    plain.then_some(folder)
}

// The quoted strings of one KeyValues line, unescaped.
fn quoted(line: &str) -> Vec<String> {
    let mut strings = Vec::new();
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut text = String::new();
        while let Some(c) = chars.next() {
            match c {
                '"' => break,
                '\\' => text.extend(chars.next()),
                _ => text.push(c),
            }
        }
        strings.push(text);
    }
    strings
}

#[cfg(test)]
mod tests {
    use retrofit_testfolder::TestFolder;

    use super::*;

    const VDF: &str = r#""libraryfolders"
{
	"0"
	{
		"path"		"C:\\Program Files (x86)\\Steam"
		"label"		""
		"apps"
		{
			"228980"		"0"
		}
	}
	"1"
	{
		"path"		"E:\\Games \"old\"\\SteamLibrary"
		"apps"
		{
			"387990"		"9876543210"
		}
	}
}
"#;

    #[test]
    fn every_library_path_is_read_and_unescaped() {
        assert_eq!(
            library_paths(VDF),
            [
                PathBuf::from(r"C:\Program Files (x86)\Steam"),
                PathBuf::from(r#"E:\Games "old"\SteamLibrary"#),
            ]
        );
        assert!(library_paths("").is_empty());
    }

    #[test]
    fn a_line_splits_into_its_quoted_strings() {
        assert_eq!(quoted(r#"	"path"		"D:\\S""#), ["path", r"D:\S"]);
        assert_eq!(quoted(r#""libraryfolders""#), ["libraryfolders"]);
        assert!(quoted("{").is_empty());
        assert_eq!(quoted(r#""cut"#), ["cut"]);
    }

    #[test]
    fn the_install_dir_is_one_plain_folder_name() {
        let acf = |dir: &str| {
            format!(
                "\"AppState\"\n{{\n\t\"appid\"\t\t\"387990\"\n\t\"installdir\"\t\t\"{dir}\"\n}}\n"
            )
        };
        assert_eq!(
            install_dir(&acf("Scrap Mechanic")).as_deref(),
            Some("Scrap Mechanic")
        );
        for refused in ["", ".", "..", r"..\\..\\Windows", "a/b", "C:x"] {
            assert_eq!(install_dir(&acf(refused)), None, "{refused:?}");
        }
        assert_eq!(install_dir("\"AppState\"\n{\n}\n"), None);
    }

    #[test]
    fn the_app_folder_comes_from_the_libraries_appmanifest() {
        let library = TestFolder::new("steam");
        let steamapps = library.join("steamapps");
        std::fs::create_dir_all(&steamapps).expect("a temp library");
        std::fs::write(
            steamapps.join("appmanifest_387990.acf"),
            "\"AppState\"\n{\n\t\"installdir\"\t\t\"Scrap Mechanic Renamed\"\n}\n",
        )
        .expect("a stand-in appmanifest");
        let found = app_folder(&library, 387990);
        let missing = app_folder(&library, 1);
        assert_eq!(
            found,
            Some(steamapps.join("common").join("Scrap Mechanic Renamed"))
        );
        assert_eq!(missing, None);
    }

    #[test]
    fn a_library_is_the_same_folder_whatever_its_case_or_last_slash() {
        assert!(same_folder(Path::new(r"D:\Steam"), Path::new(r"d:\steam\")));
        assert!(!same_folder(
            Path::new(r"D:\Steam"),
            Path::new(r"D:\Steam2")
        ));
    }
}
