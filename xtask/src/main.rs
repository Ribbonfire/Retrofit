//! Maintenance tasks for Retrofit, run as `cargo xtask <task>` from anywhere in the workspace.
//!
//! - `deploy [--game <folder>]` builds the release DLLs (loader and core) and copies them into the game's
//!   `Release\DLLModules`, adding the default `retrofit.ini` if there is none. Without `--game` the game is found
//!   through Steam. Refuses while the game is running.
//! - `package` builds the release DLLs and writes `dist\Retrofit-<version><tag>.zip` with its SHA-256 next to it.
//!   There is no `--dev` package.
//! - `installer` builds the release DLLs and writes `dist\Retrofit-<version><tag>-setup.exe`, the one-click setup
//!   carrying them, the default settings and SM-DLL-Injector, with its SHA-256 next to it. A `--dev` setup is always
//!   made for one tester (`--tester <name> --steam-id <SteamID64>`): it carries a notice signed as in `tester`, and its
//!   file is `Retrofit-<version>-dev-setup-for-<name>.exe`.
//! - `workshop` builds the release DLLs and stages the Workshop item's content in `dist\workshop\`. The DEV item also
//!   gets a signed access list built from the maintainer's tester list (`--access <tester list>`). Uploading the staged
//!   content is a manual step.
//! - `reference <folder>` regenerates discovery's reference table from the reference build's exe and runs every test
//!   that reads game exes. The folder holds `ScrapMechanic-<build>.exe` for each known build.
//! - `keygen` creates the maintainer's DEV signing key, and `keygen --release` the two release keys. The public halves
//!   go to `keys\` and are compiled into the builds; the private halves stay outside every repository (see `keys`).
//! - `tester --dev <item> <name> <SteamID64> <folder>` writes a `README-TEST-BUILD.txt` signed by the DEV key into
//!   `folder`. The DEV build bound to that item then runs only for that name on that Steam account. `deploy --dev
//!   <item>` writes a notice for `tester::MAINTAINER_STEAM_ID` into the deployed Retrofit folder; that id is a
//!   placeholder, which a maintainer replaces with their own SteamID64.
//!
//! `--release <item>` binds the build to the public Workshop item with that id: this is what players get, and its
//! files carry no `<tag>`. `--dev <item>` binds it to the closed DEV item used for signed test builds, and its `<tag>`
//! is `-dev`. With neither flag the build is bound to no item, for local testing, and its `<tag>` is `-unbound`, so a
//! plain `cargo xtask package` writes `Retrofit-<version>-unbound.zip`.

mod access;
mod deploy;
mod installer;
mod keys;
mod leak;
mod modules;
mod package;
mod reference;
mod release;
mod tester;
mod workshop;

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use retrofit_installer::game;
use retrofit_update::verify::Purpose;

use crate::keys::{OwnerKey, Owners};
use crate::release::{DEV_ITEM, Flavor};

const USAGE: &str = "usage: cargo xtask deploy [--game <Scrap Mechanic folder>] [--release|--dev <Workshop item id>]
       cargo xtask package [--release <Workshop item id>]
       cargo xtask installer [--release <Workshop item id>]
       cargo xtask installer --dev <Workshop item id> --tester <name> --steam-id <SteamID64>
       cargo xtask workshop --release <Workshop item id>
       cargo xtask workshop --dev <Workshop item id> --access <tester list>
       cargo xtask reference <folder with ScrapMechanic-<build>.exe>
       cargo xtask keygen [--release]
       cargo xtask tester --dev <Workshop item id> <name> <SteamID64> <folder>
--dev takes the closed item 3848801747 alone, and --release any other";

#[derive(Debug, PartialEq, Eq)]
enum Task {
    Deploy {
        game: Option<PathBuf>,
        flavor: Flavor,
    },
    Package {
        flavor: Flavor,
    },
    Installer {
        flavor: Flavor,
        /// The tester a `--dev` setup is made for: the name and Steam account its signed notice binds.
        recipient: Option<(String, u64)>,
    },
    Workshop {
        flavor: Flavor,
        /// The maintainer's tester list that the DEV item's access list is built from (see `access`).
        access: Option<PathBuf>,
    },
    Reference {
        exes: PathBuf,
    },
    Keygen {
        owners: Owners,
    },
    Tester {
        item: u64,
        name: String,
        steam_id: u64,
        folder: PathBuf,
    },
}

fn parse(args: &[String]) -> Option<Task> {
    let (task, rest) = args.split_first()?;
    if task == "keygen" {
        return match rest {
            [] => Some(Task::Keygen {
                owners: Owners::Dev,
            }),
            [flag] if flag == "--release" => Some(Task::Keygen {
                owners: Owners::Release,
            }),
            _ => None,
        };
    }
    if task == "tester" {
        let [flag, item, name, steam_id, folder] = rest else {
            return None;
        };
        return (flag == "--dev").then_some(Task::Tester {
            item: item_id(item).filter(|&item| item == DEV_ITEM)?,
            name: name.clone(),
            steam_id: item_id(steam_id)?,
            folder: PathBuf::from(folder),
        });
    }
    if task == "reference" {
        return match rest {
            [folder] => Some(Task::Reference {
                exes: PathBuf::from(folder),
            }),
            _ => None,
        };
    }
    let options = Options::read(rest)?;
    let flavor = options.flavor()?;
    let Options {
        game,
        tester,
        steam_id,
        access,
        ..
    } = options;
    if task == "workshop" {
        return match (flavor, game, tester, steam_id, access) {
            (Flavor::DevItem(_), None, None, None, access @ Some(_))
            | (Flavor::ReleaseItem(_), None, None, None, access @ None) => {
                Some(Task::Workshop { flavor, access })
            }
            _ => None,
        };
    }
    if access.is_some() {
        return None;
    }
    if task == "installer" && game.is_none() {
        return match (flavor, tester, steam_id) {
            (Flavor::Plain | Flavor::ReleaseItem(_), None, None) => Some(Task::Installer {
                flavor,
                recipient: None,
            }),
            (Flavor::DevItem(_), Some(name), Some(steam_id)) => Some(Task::Installer {
                flavor,
                recipient: Some((name, steam_id)),
            }),
            _ => None,
        };
    }
    if tester.is_some() || steam_id.is_some() {
        return None;
    }
    match (task.as_str(), game, flavor) {
        ("deploy", game, _) => Some(Task::Deploy { game, flavor }),
        ("package", None, Flavor::Plain | Flavor::ReleaseItem(_)) => Some(Task::Package { flavor }),
        _ => None,
    }
}

/// `--game <folder>`, `--dev <Workshop item id>` or `--release <Workshop item id>`, `--tester <name>`,
/// `--steam-id <SteamID64>` and `--access <tester list>`, each at most once, in any order.
#[derive(Debug, Default)]
struct Options {
    game: Option<PathBuf>,
    dev: Option<u64>,
    release: Option<u64>,
    tester: Option<String>,
    steam_id: Option<u64>,
    access: Option<PathBuf>,
}

impl Options {
    fn read(args: &[String]) -> Option<Self> {
        let mut options = Self::default();
        for pair in args.chunks(2) {
            match pair {
                [flag, folder] if flag == "--game" && options.game.is_none() => {
                    options.game = Some(PathBuf::from(folder));
                }
                [flag, item] if flag == "--dev" && options.dev.is_none() => {
                    options.dev = Some(item_id(item)?);
                }
                [flag, item] if flag == "--release" && options.release.is_none() => {
                    options.release = Some(item_id(item)?);
                }
                [flag, name] if flag == "--tester" && options.tester.is_none() => {
                    options.tester = Some(name.clone());
                }
                [flag, id] if flag == "--steam-id" && options.steam_id.is_none() => {
                    options.steam_id = Some(item_id(id)?);
                }
                [flag, list] if flag == "--access" && options.access.is_none() => {
                    options.access = Some(PathBuf::from(list));
                }
                _ => return None,
            }
        }
        Some(options)
    }

    // None when both flags are given, when `--dev` names anything but the DEV item, or when `--release` names it. A
    // player build must never be bound to the DEV item.
    fn flavor(&self) -> Option<Flavor> {
        match (self.dev, self.release) {
            (None, None) => Some(Flavor::Plain),
            (Some(DEV_ITEM), None) => Some(Flavor::DevItem(DEV_ITEM)),
            (None, Some(item)) if item != DEV_ITEM => Some(Flavor::ReleaseItem(item)),
            _ => None,
        }
    }
}

// A Workshop item id: decimal digits only, never 0.
fn item_id(text: &str) -> Option<u64> {
    text.bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| text.parse().ok())
        .flatten()
        .filter(|&item| item > 0)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(task) = parse(&args) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    match run(task) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("xtask: {error:#}");
            ExitCode::FAILURE
        }
    }
}

// The private key that signs builds for `owners`.
fn signing_key(owners: Owners) -> Result<OwnerKey> {
    OwnerKey::load(&release::workspace_root(), &keys::private_folder()?, owners)
}

fn run(task: Task) -> Result<()> {
    match task {
        Task::Deploy { game, flavor } => {
            let game = match game {
                Some(folder) => game::Game::at(&folder)?,
                None => game::Game::find().context("pass the game's folder with --game")?,
            };
            // Checked here because the build takes minutes; `deploy` checks again right before writing.
            if game::running()? {
                bail!(
                    "Scrap Mechanic is running: close it, then deploy into {} again",
                    game.dll_modules().display()
                );
            }
            // A DEV build runs only on the account its notice names, here `MAINTAINER_STEAM_ID`, a placeholder for the
            // maintainer's own. Signed before the build so a missing key fails fast.
            let owners = match flavor {
                Flavor::DevItem(item) => Some(tester::notice(
                    &signing_key(Owners::Dev)?,
                    item,
                    tester::MAINTAINER_NAME,
                    tester::MAINTAINER_STEAM_ID,
                )?),
                Flavor::Plain | Flavor::ReleaseItem(_) => None,
            };
            let built = release::build(flavor)?;
            let deployed = deploy::deploy(
                &built,
                &release::workspace_root().join(package::DEFAULT_INI),
                &game.dll_modules(),
                game::running()?,
            )?;
            println!("{}", deployed.summary());
            if let Some(notice) = owners {
                let path = tester::write(
                    &retrofit_update::layout::folder(&game.dll_modules()),
                    &notice,
                )?;
                println!(
                    "wrote {}: this DEV build runs on the maintainer's Steam account",
                    path.display()
                );
            }
        }
        Task::Package { flavor } => {
            let built = release::build(flavor)?;
            let kept = keys::kept(&keys::private_folder()?)?;
            let packaged = package::package(&release::workspace_root(), &built, flavor, &kept)?;
            println!("{}", packaged.summary());
        }
        Task::Installer { flavor, recipient } => {
            let root = release::workspace_root();
            // Sign before the build, which takes minutes: a missing key stops it up front.
            let notice = match (flavor, &recipient) {
                (Flavor::DevItem(item), Some((name, steam_id))) => Some(installer::Notice {
                    name: name.clone(),
                    text: tester::notice(&signing_key(Owners::Dev)?, item, name, *steam_id)?,
                }),
                (Flavor::Plain | Flavor::ReleaseItem(_), None) => None,
                _ => bail!("a --dev setup is made for one tester, and only a --dev setup is"),
            };
            let built = release::build(flavor)?;
            let kept = keys::kept(&keys::private_folder()?)?;
            let setup = installer::installer(&root, &built, flavor, notice.as_ref(), &kept)?;
            println!("{}", setup.summary());
        }
        Task::Workshop { flavor, access } => {
            let root = release::workspace_root();
            // Load the key and the tester list before the build, which takes minutes, so neither can fail after it.
            let key = signing_key(flavor.owners())?;
            let kept = keys::kept(&keys::private_folder()?)?;
            let list = match (access, flavor.item()) {
                (Some(access), Some(item)) => Some(access::issue(&access, item)?),
                _ => None,
            };
            let built = release::build(flavor)?;
            let signed = |purpose: Purpose| -> workshop::SignFile<'_> {
                let key = &key;
                Box::new(move |file| {
                    let text = std::fs::read(file)
                        .with_context(|| format!("{} unreadable", file.display()))?;
                    Ok(key.sign(purpose, &text))
                })
            };
            let signer = workshop::Signer {
                manifest: signed(Purpose::Manifest),
                access: list.as_ref().map(|list| (list, signed(Purpose::Access))),
                kept: &kept,
            };
            let staged = workshop::stage(&root, &built, flavor, signer)?;
            println!("{}", staged.summary());
            if let Some(list) = list {
                println!("its access list admits {} account(s)", list.members.len());
            }
        }
        Task::Keygen { owners } => {
            let root = release::workspace_root();
            let made = keys::keygen(&root, &keys::private_folder()?, owners)?;
            println!("{made}");
        }
        Task::Tester {
            item,
            name,
            steam_id,
            folder,
        } => {
            let notice = tester::notice(&signing_key(Owners::Dev)?, item, &name, steam_id)?;
            let path = tester::write(&folder, &notice)?;
            println!(
                "wrote {}: the DEV build bound to item {item} runs for {name} on Steam account {steam_id} alone",
                path.display()
            );
        }
        Task::Reference { exes } => reference::regenerate(&exes)?,
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn each_task_and_its_options_are_read() {
        let plain = Flavor::Plain;
        let dev = Flavor::DevItem(DEV_ITEM);
        let release = Flavor::ReleaseItem(3_800_956_063);
        let game = Some(PathBuf::from(r"D:\Games\SM"));
        for (text, task) in [
            (
                "deploy",
                Task::Deploy {
                    game: None,
                    flavor: plain,
                },
            ),
            (
                r"deploy --game D:\Games\SM",
                Task::Deploy {
                    game: game.clone(),
                    flavor: plain,
                },
            ),
            (
                r"deploy --dev 3848801747 --game D:\Games\SM",
                Task::Deploy {
                    game: game.clone(),
                    flavor: dev,
                },
            ),
            (
                r"deploy --game D:\Games\SM --dev 3848801747",
                Task::Deploy { game, flavor: dev },
            ),
            (
                "deploy --release 3800956063",
                Task::Deploy {
                    game: None,
                    flavor: release,
                },
            ),
            ("package", Task::Package { flavor: plain }),
            (
                "package --release 3800956063",
                Task::Package { flavor: release },
            ),
            (
                "installer --release 3800956063",
                Task::Installer {
                    flavor: release,
                    recipient: None,
                },
            ),
            (
                "workshop --release 3800956063",
                Task::Workshop {
                    flavor: release,
                    access: None,
                },
            ),
            (
                "installer",
                Task::Installer {
                    flavor: plain,
                    recipient: None,
                },
            ),
            (
                "installer --dev 3848801747 --tester Tester1 --steam-id 76561198000000077",
                Task::Installer {
                    flavor: dev,
                    recipient: Some(("Tester1".to_owned(), 76_561_198_000_000_077)),
                },
            ),
            (
                "installer --steam-id 76561198000000077 --dev 3848801747 --tester Tester1",
                Task::Installer {
                    flavor: dev,
                    recipient: Some(("Tester1".to_owned(), 76_561_198_000_000_077)),
                },
            ),
            (
                r"workshop --access D:\testers.txt --dev 3848801747",
                Task::Workshop {
                    flavor: dev,
                    access: Some(PathBuf::from(r"D:\testers.txt")),
                },
            ),
            (
                r"reference D:\exes",
                Task::Reference {
                    exes: PathBuf::from(r"D:\exes"),
                },
            ),
            (
                "keygen",
                Task::Keygen {
                    owners: Owners::Dev,
                },
            ),
            (
                "keygen --release",
                Task::Keygen {
                    owners: Owners::Release,
                },
            ),
            (
                r"tester --dev 3848801747 Tester1 76561198000000077 D:\payload",
                Task::Tester {
                    item: DEV_ITEM,
                    name: "Tester1".to_owned(),
                    steam_id: 76_561_198_000_000_077,
                    folder: PathBuf::from(r"D:\payload"),
                },
            ),
        ] {
            assert_eq!(parse(&args(text)), Some(task), "{text:?}");
        }
    }

    #[test]
    fn anything_else_is_refused() {
        for wrong in [
            "",
            "deploy --game",
            "deploy --gam x",
            "deploy --game a --game b",
            "deploy --dev 3848801747 --dev 3848801747",
            "package now",
            "package --dev 3848801747",
            r"package --game D:\Games\SM",
            "installer now",
            r"installer --game D:\Games\SM",
            "installer --dev 3848801747",
            "installer --dev 3848801747 --tester Ann",
            "installer --dev 3848801747 --steam-id 76561198000000077",
            "installer --tester Ann --steam-id 76561198000000077",
            "installer --dev 3848801747 --tester Ann --steam-id 76561198000000077 --tester Bob",
            "installer --dev 3848801747 --tester Ann --steam-id x",
            "deploy --tester Ann",
            "workshop --dev 3848801747 --steam-id 76561198000000077",
            "workshop",
            "workshop --dev",
            "workshop --dev 3848801747",
            "workshop --access a",
            "workshop --release 1 --access a",
            "workshop --release 1 --dev 3848801747 --access a",
            "deploy --release 1 --dev 3848801747",
            "package --release",
            "installer --release 1 --tester Ann --steam-id 76561198000000077",
            "keygen --release 1",
            r"tester --release 1 Ann 76561198000000077 D:\p",
            "workshop --dev 3848801747 --access a --access b",
            "deploy --access a",
            "package --access a",
            "installer --dev 3848801747 --tester Ann --steam-id 76561198000000077 --access a",
            r"workshop --dev 3848801747 --game D:\Games\SM",
            "reference",
            "reference a b",
            "reference --dev 3848801747",
            "keygen now",
            "keygen --dev 3848801747",
            "tester",
            "tester --dev 3848801747 Ann 76561198000000077",
            r"tester --game 1 Ann 76561198000000077 D:\p",
            r"tester --dev 0 Ann 76561198000000077 D:\p",
            r"tester --dev 3848801747 Ann x D:\p",
            r"tester --dev 3848801747 Ann 76561198000000077 D:\p extra",
            "install",
            "deploy --dev 1",
            "package --release 3848801747",
            r"tester --dev 1 Ann 76561198000000077 D:\p",
        ] {
            assert_eq!(parse(&args(wrong)), None, "{wrong:?}");
        }
    }

    #[test]
    fn an_item_id_is_decimal_digits_and_never_0() {
        assert_eq!(item_id("3800956062"), Some(3_800_956_062));
        assert_eq!(item_id("18446744073709551615"), Some(u64::MAX));
        for wrong in [
            "",
            "0",
            "000",
            "+1",
            "-1",
            " 1",
            "1e3",
            "0x10",
            "18446744073709551616",
        ] {
            assert_eq!(item_id(wrong), None, "{wrong:?}");
        }
    }
}
