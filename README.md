# Retrofit

Retrofit is a mod for Scrap Mechanic that makes physics faster and adds the things players kept asking for:
community skins, bigger maps and a Play button in the map editors. It is a native DLL, loaded by
[SM-DLL-Injector](https://github.com/QuestionableM/SM-DLL-Injector), and it updates itself through its
[Steam Workshop item](https://steamcommunity.com/sharedfiles/filedetails/?id=3857929703).

Each part can be switched on or off in the MODS panel Retrofit adds to the main menu.

## Faster physics

Retrofit replaces the game's constraint solver (Bullet's `btMLCPSolver` with the Dantzig solver) with an exact
solver of its own. Heavy creations simulate faster and behave the same. On our heaviest test creation physics
runs about 2.5 times faster on Advanced and 2.2 times faster on Advanced Fast.

It also:

- lets resting creations fall asleep
- makes water cheaper
- makes big creations cheaper to draw, float, weld and lift
- turns on LuaJIT's compiler for the game's scripts
- can keep Physics Quality at Advanced instead of letting the game drop it

[How the physics changes work](docs/physics.md)

## Community skins

Players can publish outfit pieces as Workshop items. Anyone with Retrofit can pick them in the character menu,
and everyone else with Retrofit sees them in multiplayer. Players without it see the vanilla outfit.

[Making a skin](docs/skins/README.md)

## Maps and editors

The World Builder makes worlds up to 256 x 256 cells and the Tile Builder tiles up to 64 x 64. Both get a Play
button that saves what you are editing, opens it in a Creative game and brings you back to the editor when you
exit.

## Also

- A small performance readout over the HUD.
- In multiplayer, a joining player sees the host's physics settings on the Gameplay page.
- Updates arrive through the Workshop item. A new version that fails to start is rolled back.

Every setting lives in `retrofit.ini`: [settings reference](docs/settings.md).

## Install

Download `Retrofit-<version>-setup.exe` from the [releases page](https://github.com/Ribbonfire/Retrofit/releases),
close the game and run it. The setup finds Scrap Mechanic through Steam, installs SM-DLL-Injector and Retrofit,
and can update, repair or uninstall them later. [What the setup changes](docs/setup.md)

There is also a zip for installing by hand. Its `README.txt` covers that, the log and troubleshooting.

Retrofit needs:

- Scrap Mechanic 1.1 (made on 1.1.0.915, checked on 1.1.0.917)
- a CPU with AVX2 and FMA (Intel Haswell or newer, any AMD Ryzen)
- a subscription to Retrofit's [Steam Workshop item](https://steamcommunity.com/sharedfiles/filedetails/?id=3857929703)
  (the setup offers one)

FastPhysics replaces the same solver. When it is installed, Retrofit leaves the solver alone.

If you used VSRCore, Retrofit's former name, the setup removes it and keeps your settings.

## Game updates

Retrofit keeps no table of addresses per game build. At every start it finds the code it patches in the loaded
exe, following routes taken from the reference build (1.1.0.915): vtables reached through RTTI, the function
table in `.pdata`, the target of a known call. A function is accepted only when its bytes match the reference
with relocated addresses masked out.

So an update that only moves code changes nothing. If an update rewrites a function Retrofit needs, the features
that use it switch off and `retrofit.log` names the function. Everything else keeps running. Another mod that
patched the same function is treated the same way.

The reference table, `crates/retrofit/src/game/discover/reference.rs`, is generated from the reference exe:

```
cargo xtask reference <folder>
```

The folder holds `ScrapMechanic-915.exe`. Game executables never go into this repository; one of the tests below
fails if a tracked file holds eight bytes in a row of a reference function. The tests that need the exe are ignored
by default:

```
RETROFIT_GAME_EXES="<folder>" cargo test -p retrofit -- --ignored game:: hooks::optimization::formation:: hooks::optimization::motor_wake::test_activate:: hooks::physics_level::
```

## Building

Windows only, with the MSVC toolchain that `rust-toolchain.toml` pins.

```
cargo build --release
cargo test
cargo test -p retrofit --features test-key
cargo test --release -p retrofit_mlcp
cargo clippy --all-targets --all-features -- -D warnings
```

`--features test-key` adds the updater tests that need a signed manifest. They sign with RFC 8032's first test
key, whose private half is public, and every packaging task refuses a build that carries it. The release run of
`retrofit_mlcp` holds one test that only means something optimised: a solve must return with the upper halves of
the AVX registers cleared.

To try a build in the game, `cargo xtask deploy` copies the loader and the core into the game's
`Release\DLLModules` (found through Steam, or `--game <folder>`). It refuses while the game runs.

### Packages

| Task | Output |
| --- | --- |
| `cargo xtask package` | `dist\Retrofit-<version>.zip` |
| `cargo xtask installer` | `dist\Retrofit-<version>-setup.exe` |
| `cargo xtask workshop --release <item id>` | the Workshop item's content in `dist\workshop\` |

The zip and the setup get a `.sha256` beside them. Every task refuses a file that names the build machine's user
folder.

The setup embeds SM-DLL-Injector v1.8, which is not in this repository. Put
[its release file](https://github.com/QuestionableM/SM-DLL-Injector/releases/download/v1.8/vcruntime140_1.dll)
in `third_party\sm-dll-injector\v1.8\`. The task checks its SHA-256,
`ed379e2fe4063a2e183a6240534e684e0fa942cba061783c77be8599f5b03e64`.

Builds for players are bound to the public Workshop item with `--release <item id>`. They accept updates signed
by one of the two release keys in `keys\release.pub` and do not compile while that file is empty.
`cargo xtask keygen --release` creates both keys; the second is a backup, kept offline. Without `--release` the
files are named `-unbound` and never update.

Signed test builds for a single tester are described in [docs/test-builds.md](docs/test-builds.md).

### Offline checks

`tools/retrofit_gate` checks the solver against problems captured in the game. `retrofit_gate rebuild <jform.bin>...`
rebuilds the game's matrix from each capture and reports how many match bit for bit (exit 0 if all do, 1 if not,
2 on bad input). `cargo test` runs the same check on the capture in `tools/retrofit_gate/fixtures/`.

The other ignored tests need the game's own files or recordings:

```
RETROFIT_GAME_DIR="<game>" cargo test -p retrofit -- --ignored mods_menu:: lift_aim::
RETROFIT_SMRTX_DLL="<game>\Release\dxgi.dll" cargo test -p retrofit smrtx -- --ignored
RETROFIT_LUA51="<game>\Release\lua51.dll" cargo test -p retrofit hooks::optimization::lua_jit:: -- --ignored
RETROFIT_PISTON_TRACES="<run 1>\pistons.bin;<run 2>\pistons.bin" cargo test -p retrofit recorded_piston_traces -- --ignored
```

The last one replays recorded piston traces (24-byte records) through the motor hold and expects every decision
to match the recording.

## Repository layout

| Path | Contents |
| --- | --- |
| `crates/retrofit` | The core, `retrofit_core.dll`: startup, settings, log, every hook, the updater |
| `crates/retrofit_loader` | `retrofit.dll`, which SM-DLL-Injector loads; it picks and starts a core version |
| `crates/retrofit_mlcp` | The solver. Pure Rust, nothing game-specific |
| `crates/retrofit_skins` | The skin item format and `retrofit-skin-check` for authors |
| `crates/retrofit_modfiles` | Bounded reading of files inside other mods' folders |
| `crates/retrofit_ugc` | The Workshop list in the MODS panel |
| `crates/retrofit_update` | Install layout, version slots and signed update manifests |
| `crates/retrofit_installer` | The setup |
| `crates/retrofit_testfolder` | Scratch folders for tests |
| `tools/retrofit_gate` | Offline solver checks |
| `xtask` | Build, package and release tasks |
| `package` | The zip's `README.txt` and default `retrofit.ini` |

## Credits

- Nothing Mod and Comeone (_uchstalker_) found that calling `luaopen_jit` on every new Lua state turns the JIT on,
  and SM-EnableJIT made it a mod. Retrofit does the same in its own code.
- [SM-DLL-Injector](https://github.com/QuestionableM/SM-DLL-Injector) by QuestionableM loads DLL mods into the game.
- Kop4eny wrote the speed-ups for big creations that came with 1.1.0.
- FastPhysics by drake1ch showed that the game's solver can be replaced safely. Retrofit's solver and code are its own.

Thanks to Evge_шик ([YouTube](https://www.youtube.com/@ugashennniy)) for help with Retrofit's video.

## Licence

Retrofit is free software under the [GNU General Public License v3.0 or later](LICENSE). The licences of the
crates it uses are in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

A few small images in `crates/retrofit/src/hooks/outfit/pieces/frames/` and
`crates/retrofit/src/hooks/option_rows/closed/` are cut from Scrap Mechanic's own interface, so Retrofit's
menus match the game's. They belong to Axolot Games and are not covered by the GPL.

Scrap Mechanic is a trademark of Axolot Games. Retrofit is not made or endorsed by Axolot Games.
