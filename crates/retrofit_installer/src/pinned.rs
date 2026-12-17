//! Pins the game folder in place while a plan runs, and reads files only when they are plain files.
//!
//! A plan works through path names. Anyone who can write to the game folder (another account, or a program the player
//! runs) could swap a folder on that path for a junction mid-plan, and the setup, possibly elevated, would then write
//! wherever the junction points. So every folder from the volume root down to the ones a plan changes is opened
//! without following links and held open for the length of the plan, sharing read and write but not delete. Until the
//! plan ends none of them can be renamed, removed or replaced, so a path below them resolves to the same folders all
//! the way down. Files are opened the same way and refused if they are a link or have a second hard link, so the setup
//! never reads a file through a link and writes its bytes back where others can read them.

use std::fs::{File, OpenOptions};
use std::io::{self, Read as _};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, PathBuf, Prefix};

use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_LIST_DIRECTORY,
    FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    GetFileInformationByHandle,
};

// A verbatim path shorter than this is returned without its `\\?\` prefix; every API and the window accept it as is.
const SHORT_PATH: usize = 248;

/// Folders held open until this is dropped or each one is released with [`Pinned::let_go`].
#[derive(Debug)]
pub struct Pinned {
    held: Vec<(PathBuf, File)>,
}

impl Pinned {
    /// Holds every folder from the volume root down to `folder`, which must come from [`final_path`].
    pub fn hold(folder: &Path) -> io::Result<Self> {
        let mut pinned = Self { held: Vec::new() };
        let mut path = PathBuf::new();
        for component in folder.components() {
            path.push(component);
            match component {
                // `D:` or `\\?\D:` on its own is not a folder; the root after it is.
                Component::Prefix(_) => {}
                Component::RootDir | Component::Normal(_) => pinned.push(&path)?,
                Component::CurDir | Component::ParentDir => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("{} is not a final path", folder.display()),
                    ));
                }
            }
        }
        Ok(pinned)
    }

    /// Also holds `folder`: one just created below the deepest held folder, or one found there.
    pub fn push(&mut self, folder: &Path) -> io::Result<()> {
        let file = OpenOptions::new()
            .access_mode(FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(folder)?;
        let attributes = information(&file)?.dwFileAttributes;
        if attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
            || attributes & FILE_ATTRIBUTE_DIRECTORY == 0
        {
            return Err(not_plain(folder, "folder"));
        }
        self.held.push((folder.to_path_buf(), file));
        Ok(())
    }

    /// Releases `folder` so it can be removed. Does nothing if it is not held.
    pub fn let_go(&mut self, folder: &Path) {
        self.held.retain(|(held, _)| held != folder);
    }
}

/// `path` with every link on it followed, as the file system names it; without the `\\?\` prefix when it is short.
pub fn final_path(path: &Path) -> io::Result<PathBuf> {
    let path = std::fs::canonicalize(path)?;
    let short = path.as_os_str().len() < SHORT_PATH;
    let mut components = path.components();
    match components.next() {
        Some(Component::Prefix(prefix)) if short => match prefix.kind() {
            Prefix::VerbatimDisk(drive) => {
                let mut plain = PathBuf::from(format!("{}:\\", char::from(drive)));
                plain.extend(components.skip(1));
                Ok(plain)
            }
            _ => Ok(path),
        },
        _ => Ok(path),
    }
}

/// The bytes of `path`, or `None` if it does not exist, read without following a link. A link, a folder, a file with
/// another hard link, or a file longer than `limit` bytes (`FileTooLarge`) is refused.
pub fn read_plain(path: &Path, limit: u64) -> io::Result<Option<Vec<u8>>> {
    let file = match OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
    {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let information = information(&file)?;
    if information.dwFileAttributes & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY) != 0
        || information.nNumberOfLinks != 1
    {
        return Err(not_plain(path, "file"));
    }
    let size = (u64::from(information.nFileSizeHigh) << 32) | u64::from(information.nFileSizeLow);
    if size > limit {
        return Err(too_large(path, limit));
    }
    let mut bytes = Vec::with_capacity(usize::try_from(size).unwrap_or(0));
    // Reading one byte past the limit catches a file that grew after it was measured.
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(too_large(path, limit));
    }
    Ok(Some(bytes))
}

fn information(file: &File) -> io::Result<BY_HANDLE_FILE_INFORMATION> {
    let mut information = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is the open file's own, and `information` is the struct the call fills.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut information) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(information)
}

fn not_plain(path: &Path, what: &str) -> io::Error {
    io::Error::other(format!(
        "{} is a link (a junction, a symbolic link or a second hard link) or not a {what}, and this setup changes \
         only plain files and folders",
        path.display()
    ))
}

fn too_large(path: &Path, limit: u64) -> io::Error {
    io::Error::new(
        io::ErrorKind::FileTooLarge,
        format!(
            "{} is larger than the {limit} bytes this setup reads",
            path.display()
        ),
    )
}

#[cfg(test)]
mod tests {
    use retrofit_testfolder::TestFolder;

    use super::*;

    use std::process::Command;

    /// A test's folder and its final path.
    fn temp_dir(name: &str) -> (TestFolder, PathBuf) {
        let folder = TestFolder::new(name);
        let path = final_path(&folder).expect("its final path");
        (folder, path)
    }

    // A junction needs no privilege, unlike a symbolic link.
    fn junction(link: &Path, target: &Path) {
        let status = Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .expect("cmd runs")
            .status;
        assert!(status.success(), "mklink /J {}", link.display());
    }

    #[test]
    fn a_held_folder_and_every_folder_above_it_stay_put_until_let_go() {
        let (_folder, dir) = temp_dir("hold");
        let release = dir.join(r"game\Release");
        std::fs::create_dir_all(&release).expect("a game folder");
        let pinned = Pinned::hold(&release).expect("held");
        for folder in [release.clone(), dir.join("game")] {
            let moved = folder.with_file_name("moved");
            assert!(
                std::fs::rename(&folder, &moved).is_err(),
                "{}",
                folder.display()
            );
        }
        std::fs::write(release.join("file.txt"), b"inside")
            .expect("files inside are written as usual");
        std::fs::rename(release.join("file.txt"), release.join("renamed.txt"))
            .expect("and renamed");
        drop(pinned);
        std::fs::rename(dir.join("game"), dir.join("moved")).expect("let go, it moves");
    }

    #[test]
    fn a_junction_on_the_way_is_refused() {
        let (_folder, dir) = temp_dir("junction");
        let real = dir.join("real");
        std::fs::create_dir_all(&real).expect("a folder");
        let release = dir.join("Release");
        std::fs::create_dir_all(&release).expect("Release");
        let modules = release.join("DLLModules");
        junction(&modules, &real);
        let mut pinned = Pinned::hold(&release).expect("held");
        let error = pinned.push(&modules).expect_err("a junction is refused");
        assert!(error.to_string().contains("is a link"), "{error}");
        assert!(Pinned::hold(&modules).is_err(), "as a step of a path too");
        drop(pinned);
        assert_eq!(final_path(&modules).expect("followed"), real);
    }

    #[test]
    fn only_a_plain_file_is_read() {
        let (_folder, dir) = temp_dir("read");
        let plain = dir.join("plain.txt");
        std::fs::write(&plain, b"bytes").expect("a file");
        assert_eq!(
            read_plain(&plain, 5).expect("read"),
            Some(b"bytes".to_vec())
        );
        assert_eq!(
            read_plain(&dir.join("absent.txt"), 5).expect("absent"),
            None
        );
        let error = read_plain(&plain, 4).expect_err("over the limit");
        assert_eq!(error.kind(), io::ErrorKind::FileTooLarge);
        assert!(read_plain(&dir, 5).is_err(), "a folder");

        let linked = dir.join("linked.txt");
        std::fs::hard_link(&plain, &linked).expect("a second hard link");
        assert!(read_plain(&linked, 5).is_err(), "a file with two names");
        assert!(read_plain(&plain, 5).is_err(), "either name");
    }

    #[test]
    fn a_short_final_path_loses_its_verbatim_prefix() {
        let (_folder, dir) = temp_dir("final");
        assert!(
            !dir.as_os_str().to_string_lossy().starts_with(r"\\?\"),
            "{}",
            dir.display()
        );
        let long = dir.join("a".repeat(120)).join("b".repeat(120));
        std::fs::create_dir_all(&long).expect("a long path");
        let found = final_path(&long).expect("long");
        assert!(
            found.as_os_str().to_string_lossy().starts_with(r"\\?\"),
            "{}",
            found.display()
        );
        Pinned::hold(&found).expect("a long path is held too");
    }
}
