//! Tells who made a DLL from its version resource. The loader slot can hold Microsoft's runtime, SM-DLL-Injector or
//! another loader, and only the resource tells them apart. A list of hashes cannot: the injector's own installer
//! writes a build of its own, and a copy installed that way matched no published release asset.

use std::path::Path;
use std::ptr;

use retrofit_update::disk;
use windows_sys::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};

const INJECTOR_PRODUCT: &str = "SM-DLL-Injector";
const MICROSOFT: &str = "Microsoft Corporation";
// US English in Unicode and in Windows-1252: what a resource without a translation table usually carries.
const FALLBACK_TRANSLATIONS: [(u16, u16); 2] = [(0x0409, 0x04b0), (0x0409, 0x04e4)];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Identity {
    /// A Microsoft file: in the slot, the C runtime the game ships.
    Microsoft,
    /// QuestionableM's SM-DLL-Injector, the loader of `DLLModules`.
    Injector,
    /// Anything else, with its product name when it has one.
    Other(Option<String>),
}

/// The identity of the DLL at `path`.
pub fn identify(path: &Path) -> Identity {
    let mut strings = VersionStrings::read(path);
    let product = strings.as_mut().and_then(|s| s.get("ProductName"));
    let company = strings.as_mut().and_then(|s| s.get("CompanyName"));
    if product.as_deref() == Some(INJECTOR_PRODUCT) {
        Identity::Injector
    } else if company.as_deref() == Some(MICROSOFT) {
        Identity::Microsoft
    } else {
        Identity::Other(product)
    }
}

struct VersionStrings {
    block: Vec<u8>,
}

impl VersionStrings {
    fn read(path: &Path) -> Option<Self> {
        let wide = disk::wide(path);
        let mut ignored = 0u32;
        // SAFETY: `wide` is a terminated wide path; the call only sizes the resource.
        let size = unsafe { GetFileVersionInfoSizeW(wide.as_ptr(), &mut ignored) };
        if size == 0 {
            return None;
        }
        let mut block = vec![0u8; size as usize];
        // SAFETY: `block` holds the `size` bytes the call was told it may write.
        let read =
            unsafe { GetFileVersionInfoW(wide.as_ptr(), 0, size, block.as_mut_ptr().cast()) };
        (read != 0).then_some(Self { block })
    }

    // The string `name` in the first translation that has it.
    fn get(&mut self, name: &str) -> Option<String> {
        self.translations()
            .into_iter()
            .find_map(|(language, code_page)| {
                let query = format!(r"\StringFileInfo\{language:04x}{code_page:04x}\{name}");
                let units = self.value(&query)?;
                let text: Vec<u16> = units
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|&pair| u16::from_le_bytes(pair))
                    .take_while(|&unit| unit != 0)
                    .collect();
                let text = String::from_utf16_lossy(&text).trim().to_owned();
                (!text.is_empty()).then_some(text)
            })
    }

    fn translations(&mut self) -> Vec<(u16, u16)> {
        let mut found: Vec<(u16, u16)> = self
            .value(r"\VarFileInfo\Translation")
            .map(|bytes| {
                bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|&[a, b, c, d]| (u16::from_le_bytes([a, b]), u16::from_le_bytes([c, d])))
                    .collect()
            })
            .unwrap_or_default();
        found.extend(FALLBACK_TRANSLATIONS);
        found
    }

    // The bytes of one value in the block. For a string the length VerQueryValueW gives is in characters.
    fn value(&mut self, query: &str) -> Option<&[u8]> {
        let wide: Vec<u16> = query.encode_utf16().chain([0]).collect();
        let mut pointer = ptr::null_mut();
        let mut length = 0u32;
        // SAFETY: `block` is the resource GetFileVersionInfoW filled, `wide` a terminated query; the pointer it returns
        // points into `block`. The pointer is mutable because the call may write converted strings into the room
        // GetFileVersionInfoW left at the block's end.
        let found = unsafe {
            VerQueryValueW(
                self.block.as_mut_ptr().cast(),
                wide.as_ptr(),
                &mut pointer,
                &mut length,
            )
        };
        if found == 0 || pointer.is_null() {
            return None;
        }
        let bytes = if query.starts_with(r"\StringFileInfo") {
            length as usize * 2
        } else {
            length as usize
        };
        let start = (pointer as usize).checked_sub(self.block.as_ptr() as usize)?;
        let end = start.checked_add(bytes)?.min(self.block.len());
        self.block.get(start..end)
    }
}

#[cfg(test)]
mod tests {
    use retrofit_testfolder::TestFolder;

    use super::*;

    fn system32(file: &str) -> std::path::PathBuf {
        let root = std::env::var_os("SystemRoot").expect("SystemRoot is set");
        Path::new(&root).join("System32").join(file)
    }

    #[test]
    fn a_windows_dll_is_microsofts() {
        assert_eq!(identify(&system32("kernel32.dll")), Identity::Microsoft);
    }

    #[test]
    fn a_dll_deeper_than_max_path_is_still_read() {
        let root = TestFolder::new("version-long");
        let deep = (0..6).fold(root.to_path_buf(), |path, at| {
            path.join(format!("{at}{}", "x".repeat(50)))
        });
        std::fs::create_dir_all(&deep).expect("a deep folder");
        let dll = deep.join("vcruntime140_1.dll");
        std::fs::copy(system32("kernel32.dll"), &dll).expect("a copy");
        // The setup works with the final path, which keeps its \\?\ prefix beyond MAX_PATH.
        let named = crate::pinned::final_path(&dll).expect("its final path");
        let identity = identify(&named);
        assert!(named.as_os_str().len() > 260);
        assert_eq!(identity, Identity::Microsoft);
    }

    #[test]
    fn a_file_without_a_version_resource_is_other_without_a_name() {
        let folder = TestFolder::new("version");
        let file = folder.join("x.dll");
        std::fs::write(&file, b"MZ not a real DLL").expect("a stand-in DLL");
        let identity = identify(&file);
        assert_eq!(identity, Identity::Other(None));
        assert_eq!(
            identify(Path::new(r"Z:\no such folder\x.dll")),
            Identity::Other(None)
        );
    }
}
