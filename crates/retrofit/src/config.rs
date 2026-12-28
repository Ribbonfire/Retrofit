//! Reads `retrofit.ini` from `DLLModules\Retrofit` once at start, together with the launch options: `-noretrofit`
//! turns Retrofit off whatever the file says, and `-noretrofitspeedup` leaves out the speed-ups while the rest of
//! Retrofit stays on.
//!
//! Changes made while the game runs, through Retrofit's rows in the game's options or the switches in the MODS panel,
//! are written back to the file by `store`.

use std::borrow::Cow;
use std::ffi::OsString;
use std::io;
use std::path::Path;

use crate::features::{MAPS_KEY, OPTIMIZATION_KEY, OUTFIT_KEY, Part};
use crate::hooks::maps::big_maps::{DEFAULT_DRAW_METRES, DRAW_METRES};

mod store;

pub use store::{
    store_community_skins, store_part, store_performance_readout, store_physics_level,
};

pub const FILE_NAME: &str = retrofit_update::layout::INI_FILE;
pub const NO_RETROFIT_OPTION: &str = "-noretrofit";
pub const NO_SPEED_UP_OPTION: &str = "-noretrofitspeedup";
const PHYSICS_LEVEL_KEY: &str = "physics_level";
const PERFORMANCE_READOUT_KEY: &str = "performance_readout";
pub const COMMUNITY_SKINS_KEY: &str = "community_skins";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// `enabled=0` keeps the whole module out of the game.
    pub enabled: bool,
    /// `optimization=0` leaves out every speed-up and the physics level (`features::Part::Optimization`), whatever
    /// their own keys say.
    pub optimization: bool,
    /// `outfit=0` leaves out the character menu's changes (`features::Part::Outfit`).
    pub outfit: bool,
    /// `maps=0` leaves out the big maps and the editors' changes (`features::Part::Maps`).
    pub maps: bool,
    /// `lua_jit=0` leaves LuaJIT's compiler off, as the game ships it.
    pub lua_jit: bool,
    /// `mode=full|safe|verify`: what the solveMLCP hook does with the game's calls.
    pub solver_mode: SolverMode,
    /// `hold=on|measure|off`: the motor hold.
    pub hold: HoldMode,
    /// `manifolds=on|check|off`: the island manager's manifolds are filed in two phases.
    pub manifolds: LeverMode,
    /// `tree_pairs=on|check|off`: the narrowphase's tree-pair traversal tests each pair when it is pushed.
    pub tree_pairs: LeverMode,
    /// `trigger_contacts=on|check|off`: the contact points of a no-response pair, a body and a water or area trigger,
    /// skip the game's material lookup.
    pub trigger_contacts: LeverMode,
    /// `trigger_pairs=on|check|off`: the narrowphase of a creation's part against the water is skipped while the
    /// pair's manifold, refreshed this tick, holds a point.
    pub trigger_pairs: LeverMode,
    /// `body_index=on|check|off`: the game's body lookup by id is answered from a map of ids instead of a scan of
    /// every body.
    pub body_index: LeverMode,
    /// `impulse_queue=on|check|off`: the impulses queued for the next tick are handed over whole instead of copied.
    pub impulse_queue: LeverMode,
    /// `trigger_walk=on|check|off`: the walk over a creation's parts in the water skips parts that keep their contact
    /// point.
    pub trigger_walk: LeverMode,
    /// `trigger_once=on|check|off`: the contacts of a big creation with the water are computed once a tick instead of
    /// twice, and not at all while it surely touches the water.
    pub trigger_once: LeverMode,
    /// `part_cull=on|check|off`: a creation's parts are tested for visibility four at a time.
    pub part_cull: LeverMode,
    /// `buoyancy=on|check|off`: the loop over the parts in water looks up shared values once per creation and
    /// prefetches.
    pub buoyancy: LeverMode,
    /// `tree_insert=on|check|off`: a new part's place in a body's AABB tree is found with a predictable branch.
    pub tree_insert: LeverMode,
    /// `sensor_keep=on|check|off`: a sensor's sweep reuses the last answer while nothing near the sensor has changed.
    pub sensor_keep: LeverMode,
    /// `lift_aim=on|check|off`: the lift's script checks one part of each kind for being liftable instead of every
    /// part.
    pub lift_aim: LeverMode,
    /// `lift_place=on|check|off`: the test of whether the lift still holds a creation starts with the part that passed
    /// last.
    pub lift_place: LeverMode,
    /// `ignored_touch=on|check|off`: a contact query skips the objects whose contacts the game would drop anyway.
    pub ignored_touch: LeverMode,
    /// `cell_search=on|check|off`: a part is searched for in its ground square's list four entries at a time.
    pub cell_search: LeverMode,
    /// `thruster_ray=on|check|off`: a thruster with nothing to show casts no ray along its flame.
    pub thruster_ray: LeverMode,
    /// `texture_mark=on|check|off`: a model's textures are marked as used once for all its visible parts.
    pub texture_mark: LeverMode,
    /// `light_place=on|check|off`: a lamp whose light is already in place is skipped.
    pub light_place: LeverMode,
    /// `weld_aim=on|check|off`: the weld tool checks one part of each kind for being weldable instead of every part.
    pub weld_aim: LeverMode,
    /// `row_solve=on|check|off`: joint and contact rows that change nothing are not written back.
    pub row_solve: LeverMode,
    /// `body=on|check|off`: a large J-form call is solved in body space before the split and the whole call.
    pub body: LeverMode,
    /// `split=on|check|off`: a J-form call whose blocks fall into independent parts is answered part by part.
    pub split: LeverMode,
    /// `physics_level=auto|keep`: whether the game may drop Physics Quality from Advanced (or Advanced Fast) to Smart
    /// (or Smart Fast) on its own.
    pub physics_level: PhysicsLevel,
    /// `performance_readout=off|simple|detailed`: the frames and ticks per second at the top left of a world, and in
    /// Detailed more (`Readout`).
    pub performance_readout: Readout,
    /// `backpack_none=0` leaves the Backpack grid of the character menu without its "None" tile, as the game ships it.
    pub backpack_none: bool,
    /// `gender_toggle=0` leaves the character menu's Male and Female buttons framed as the game's build left them,
    /// which can be Male for a female character.
    pub gender_toggle: bool,
    /// `community_skins=0` shows the community skins' pieces on every character read (the save, other players) as the
    /// vanilla items under them. The skins still load and stay pickable, so turning it back on shows them again.
    pub community_skins: bool,
    /// `seen_skins=0` never downloads a skin that only another player wears; its pieces show as the vanilla items
    /// under them.
    pub seen_skins: bool,
    /// `big_maps=0` leaves the world editor as the game ships it (worlds up to 64 cells a side, drawn whole), and keeps
    /// a big World Builder world's ground static, built whole before the player enters.
    pub big_maps: bool,
    /// `editor_draw_distance=<metres>`: how far a big world's ground and objects load round the editor's camera.
    pub editor_draw_distance: u32,
    /// `editor_play=0` leaves the world editor without its Play button.
    pub editor_play: bool,
    /// `tile_builder=0` leaves the Tile Builder as the game ships it: the New Tile window's five sizes, and the
    /// camera's far plane at 1500 m.
    pub tile_builder: bool,
    /// `tile_play=0` leaves the Tile Builder without its Play button.
    pub tile_play: bool,
    /// `auto_update=0` never looks for a newer version.
    pub auto_update: bool,
    /// `update_source=workshop|http`: where auto-update takes a newer version from.
    pub update_source: UpdateSource,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            optimization: true,
            outfit: true,
            maps: true,
            lua_jit: true,
            solver_mode: SolverMode::Full,
            hold: HoldMode::On,
            manifolds: LeverMode::On,
            tree_pairs: LeverMode::On,
            trigger_contacts: LeverMode::On,
            trigger_pairs: LeverMode::On,
            body_index: LeverMode::On,
            impulse_queue: LeverMode::On,
            trigger_walk: LeverMode::On,
            trigger_once: LeverMode::On,
            part_cull: LeverMode::On,
            buoyancy: LeverMode::On,
            tree_insert: LeverMode::On,
            sensor_keep: LeverMode::On,
            lift_aim: LeverMode::On,
            lift_place: LeverMode::On,
            ignored_touch: LeverMode::On,
            cell_search: LeverMode::On,
            thruster_ray: LeverMode::On,
            texture_mark: LeverMode::On,
            light_place: LeverMode::On,
            weld_aim: LeverMode::On,
            row_solve: LeverMode::On,
            body: LeverMode::On,
            split: LeverMode::On,
            physics_level: PhysicsLevel::Auto,
            performance_readout: Readout::Off,
            backpack_none: true,
            gender_toggle: true,
            community_skins: true,
            seen_skins: true,
            big_maps: true,
            editor_draw_distance: DEFAULT_DRAW_METRES,
            editor_play: true,
            tile_builder: true,
            tile_play: true,
            auto_update: true,
            update_source: UpdateSource::Workshop,
        }
    }
}

impl Config {
    /// Whether the file keeps `part` on.
    pub fn part_on(&self, part: Part) -> bool {
        match part {
            Part::Optimization => self.optimization,
            Part::Outfit => self.outfit,
            Part::Maps => self.maps,
        }
    }
}

/// A setting with a fixed set of named values.
trait Choice: Copy + 'static {
    const ALL: &'static [Self];

    fn name(self) -> &'static str;
}

/// What the solveMLCP hook does with the game's calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SolverMode {
    /// `mode=full`, the default: createMLCPFast leaves A unformed and our solver answers from the J-form behind it.
    /// When the J-form solve fails, A is rebuilt for the game's solver; a call on a formed A takes the safe path.
    Full,
    /// `mode=safe`: our exact solver answers on the game's own A, and the game's solver takes every call ours refuses.
    Safe,
    /// `mode=verify`: the game's solver answers every call, and ours runs beside it for comparison.
    Verify,
}

impl SolverMode {
    pub fn name(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Safe => "safe",
            Self::Verify => "verify",
        }
    }
}

impl Choice for SolverMode {
    const ALL: &'static [Self] = &[Self::Full, Self::Safe, Self::Verify];

    fn name(self) -> &'static str {
        Self::name(self)
    }
}

/// What the motor hold does with the joint motors' per-tick wakes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldMode {
    /// `hold=on`, the default: the wake of a joint that holds is dropped, so a resting creation can fall asleep.
    On,
    /// `hold=measure`: every wake is judged and counted, but none is dropped.
    Measure,
    /// `hold=off`: the hold is not installed.
    Off,
}

impl HoldMode {
    pub fn name(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Measure => "measure",
            Self::Off => "off",
        }
    }
}

impl Choice for HoldMode {
    const ALL: &'static [Self] = &[Self::On, Self::Measure, Self::Off];

    fn name(self) -> &'static str {
        Self::name(self)
    }
}

/// The mode of one lever in the physics stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeverMode {
    /// `on`, the default: the lever's path answers.
    On,
    /// `check`: the path it replaces answers, and the lever runs beside it to count where the two differ.
    Check,
    /// `off`: only the path it replaces runs.
    Off,
}

impl LeverMode {
    pub fn name(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Check => "check",
            Self::Off => "off",
        }
    }
}

impl Choice for LeverMode {
    const ALL: &'static [Self] = &[Self::On, Self::Check, Self::Off];

    fn name(self) -> &'static str {
        Self::name(self)
    }
}

/// What happens when the game finds its physics too slow at Advanced or Advanced (Fast) ("Physics hung!": one step over
/// 4 s, or four steps averaging over 1 s). By its own rule the game then drops the world and the setting to Smart or
/// Smart (Fast).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhysicsLevel {
    /// `physics_level=auto`, the default: the game's own rule.
    Auto,
    /// `physics_level=keep`: Advanced and Advanced (Fast) stay; the game may lag where it would have dropped.
    Keep,
}

impl PhysicsLevel {
    pub fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Keep => "keep",
        }
    }
}

impl Choice for PhysicsLevel {
    const ALL: &'static [Self] = &[Self::Auto, Self::Keep];

    fn name(self) -> &'static str {
        Self::name(self)
    }
}

/// What the performance readout at the top left of a world shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Readout {
    /// `performance_readout=off`, the default: no readout.
    Off,
    /// `performance_readout=simple`: the frames and the game's ticks per second.
    Simple,
    /// `performance_readout=detailed`: both, plus the frame times and the 1 % low, the physics level, the physics
    /// speed-up's state, and strips of the last 20 s.
    Detailed,
}

impl Readout {
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Simple => "simple",
            Self::Detailed => "detailed",
        }
    }
}

impl Choice for Readout {
    const ALL: &'static [Self] = &[Self::Off, Self::Simple, Self::Detailed];

    fn name(self) -> &'static str {
        Self::name(self)
    }
}

/// Where auto-update takes a newer version from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateSource {
    /// `update_source=workshop`, the default: the Steam Workshop item's folder, which Steam keeps current.
    Workshop,
    /// `update_source=http`: the HTTP feed, a fallback for when the Workshop item is gone. Only builds that carry a
    /// feed address can use it.
    Http,
}

impl Choice for UpdateSource {
    const ALL: &'static [Self] = &[Self::Workshop, Self::Http];

    fn name(self) -> &'static str {
        match self {
            Self::Workshop => "workshop",
            Self::Http => "http",
        }
    }
}

/// The settings and every remark worth a log line: a missing file, a bad value, an unknown key.
#[derive(Debug, PartialEq, Eq)]
pub struct Loaded {
    pub config: Config,
    pub notes: Vec<String>,
}

pub fn load(path: &Path) -> Loaded {
    match std::fs::read(path) {
        Ok(bytes) => {
            let (text, replaced) = decode(&bytes);
            let mut loaded = parse(&text);
            if replaced {
                loaded.notes.insert(
                    0,
                    format!("{FILE_NAME} is not UTF-8: characters it could not read were skipped"),
                );
            }
            loaded
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Loaded {
            config: Config::default(),
            notes: vec![format!("no {FILE_NAME} in Retrofit: defaults")],
        },
        Err(error) => Loaded {
            config: Config::default(),
            notes: vec![format!("{FILE_NAME} could not be read ({error}): defaults")],
        },
    }
}

/// Decodes the file and reports whether anything had to be replaced. Notepad saves UTF-8 with or without a byte-order
/// mark, or UTF-16 ("Unicode") with one; a file in a local code page still has readable ASCII keys.
fn decode(bytes: &[u8]) -> (String, bool) {
    if let Some(utf16) = bytes.strip_prefix(&[0xff, 0xfe]) {
        let (pairs, odd_byte) = utf16.as_chunks::<2>();
        let units: Vec<u16> = pairs.iter().map(|&pair| u16::from_le_bytes(pair)).collect();
        let text = String::from_utf16_lossy(&units);
        let replaced = text.contains(char::REPLACEMENT_CHARACTER) || !odd_byte.is_empty();
        return (text, replaced);
    }
    let text = String::from_utf8_lossy(bytes);
    let replaced = matches!(text, Cow::Owned(_));
    (text.into_owned(), replaced)
}

fn parse(text: &str) -> Loaded {
    let mut config = Config::default();
    let mut notes = Vec::new();
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for (index, raw) in text.lines().enumerate() {
        let number = index + 1;
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            notes.push(format!(
                "{FILE_NAME} line {number}: '{line}' is not key=value, ignored"
            ));
            continue;
        };
        // No value contains '#' or ';', so either one starts a comment after the value.
        let value = value.split(['#', ';']).next().unwrap_or_default().trim();
        let key = key.trim().to_ascii_lowercase();
        let note = match key.as_str() {
            "enabled" => set_switch(&mut config.enabled, &key, value),
            OPTIMIZATION_KEY => set_switch(&mut config.optimization, &key, value),
            OUTFIT_KEY => set_switch(&mut config.outfit, &key, value),
            MAPS_KEY => set_switch(&mut config.maps, &key, value),
            "lua_jit" => set_switch(&mut config.lua_jit, &key, value),
            "mode" => set_choice(&mut config.solver_mode, &key, value),
            "hold" => set_choice(&mut config.hold, &key, value),
            "manifolds" => set_choice(&mut config.manifolds, &key, value),
            "tree_pairs" => set_choice(&mut config.tree_pairs, &key, value),
            "trigger_contacts" => set_choice(&mut config.trigger_contacts, &key, value),
            "trigger_pairs" => set_choice(&mut config.trigger_pairs, &key, value),
            "body_index" => set_choice(&mut config.body_index, &key, value),
            "impulse_queue" => set_choice(&mut config.impulse_queue, &key, value),
            "trigger_walk" => set_choice(&mut config.trigger_walk, &key, value),
            "trigger_once" => set_choice(&mut config.trigger_once, &key, value),
            "part_cull" => set_choice(&mut config.part_cull, &key, value),
            "buoyancy" => set_choice(&mut config.buoyancy, &key, value),
            "tree_insert" => set_choice(&mut config.tree_insert, &key, value),
            "sensor_keep" => set_choice(&mut config.sensor_keep, &key, value),
            "lift_aim" => set_choice(&mut config.lift_aim, &key, value),
            "lift_place" => set_choice(&mut config.lift_place, &key, value),
            "ignored_touch" => set_choice(&mut config.ignored_touch, &key, value),
            "cell_search" => set_choice(&mut config.cell_search, &key, value),
            "thruster_ray" => set_choice(&mut config.thruster_ray, &key, value),
            "texture_mark" => set_choice(&mut config.texture_mark, &key, value),
            "light_place" => set_choice(&mut config.light_place, &key, value),
            "weld_aim" => set_choice(&mut config.weld_aim, &key, value),
            "row_solve" => set_choice(&mut config.row_solve, &key, value),
            "body" => set_choice(&mut config.body, &key, value),
            "split" => set_choice(&mut config.split, &key, value),
            PHYSICS_LEVEL_KEY => set_choice(&mut config.physics_level, &key, value),
            PERFORMANCE_READOUT_KEY => set_choice(&mut config.performance_readout, &key, value),
            "backpack_none" => set_switch(&mut config.backpack_none, &key, value),
            "gender_toggle" => set_switch(&mut config.gender_toggle, &key, value),
            COMMUNITY_SKINS_KEY => set_switch(&mut config.community_skins, &key, value),
            "seen_skins" => set_switch(&mut config.seen_skins, &key, value),
            "big_maps" => set_switch(&mut config.big_maps, &key, value),
            "editor_draw_distance" => set_metres(&mut config.editor_draw_distance, &key, value),
            "editor_play" => set_switch(&mut config.editor_play, &key, value),
            "tile_builder" => set_switch(&mut config.tile_builder, &key, value),
            "tile_play" => set_switch(&mut config.tile_play, &key, value),
            "auto_update" => set_switch(&mut config.auto_update, &key, value),
            "update_source" => set_choice(&mut config.update_source, &key, value),
            _ => Some(format!("unknown key '{key}', ignored")),
        };
        if let Some(note) = note {
            notes.push(format!("{FILE_NAME} line {number}: {note}"));
        }
    }
    Loaded { config, notes }
}

// Sets the switch, or keeps it and returns a note saying why.
fn set_switch(target: &mut bool, key: &str, value: &str) -> Option<String> {
    match parse_switch(value) {
        Some(on) => {
            *target = on;
            None
        }
        None => Some(format!(
            "{key}={value} is not 1 or 0 (or on/off, yes/no, true/false), kept {key}={}",
            u8::from(*target)
        )),
    }
}

// Sets the distance, clamped to the range the editor accepts. Returns a note when the value had to be clamped, or was
// not a number and the old distance stays.
fn set_metres(target: &mut u32, key: &str, value: &str) -> Option<String> {
    let (least, most) = (*DRAW_METRES.start(), *DRAW_METRES.end());
    match value.parse::<u32>() {
        Ok(metres) if DRAW_METRES.contains(&metres) => {
            *target = metres;
            None
        }
        Ok(metres) => {
            *target = metres.clamp(least, most);
            Some(format!(
                "{key}={value} is outside {least} to {most} metres, took {key}={target}"
            ))
        }
        Err(_) => Some(format!(
            "{key}={value} is not a number of metres from {least} to {most}, kept {key}={target}"
        )),
    }
}

// Sets the choice, or keeps it and returns a note naming the accepted values.
fn set_choice<T: Choice>(target: &mut T, key: &str, value: &str) -> Option<String> {
    match T::ALL
        .iter()
        .copied()
        .find(|choice| value.eq_ignore_ascii_case(choice.name()))
    {
        Some(choice) => {
            *target = choice;
            None
        }
        None => Some(format!(
            "{key}={value} is not {}, kept {key}={}",
            alternatives(T::ALL),
            target.name()
        )),
    }
}

// Joins the names as "a, b or c".
fn alternatives<T: Choice>(all: &[T]) -> String {
    let names: Vec<&str> = all.iter().map(|choice| choice.name()).collect();
    match names.split_last() {
        Some((last, [])) => (*last).to_owned(),
        Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
        None => String::new(),
    }
}

fn parse_switch(value: &str) -> Option<bool> {
    match value.to_ascii_lowercase().as_str() {
        "1" | "true" | "on" | "yes" => Some(true),
        "0" | "false" | "off" | "no" => Some(false),
        _ => None,
    }
}

/// What the game's launch options, set in Steam, ask of Retrofit. They never change the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchOption {
    /// Neither option: the file decides.
    Normal,
    /// `-noretrofit`: the whole module off.
    Off,
    /// `-noretrofitspeedup`: every speed-up left out and the rest of Retrofit on, to compare the game with and without
    /// them on the same counters.
    NoSpeedUps,
}

/// Reads the launch options; `-noretrofit` outranks `-noretrofitspeedup` wherever each stands. The first argument is
/// the program itself and is skipped.
pub fn launch_option(args: impl IntoIterator<Item = OsString>) -> LaunchOption {
    let mut option = LaunchOption::Normal;
    for arg in args.into_iter().skip(1) {
        if arg.eq_ignore_ascii_case(NO_RETROFIT_OPTION) {
            return LaunchOption::Off;
        }
        if arg.eq_ignore_ascii_case(NO_SPEED_UP_OPTION) {
            option = LaunchOption::NoSpeedUps;
        }
    }
    option
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn the_packaged_file_reads_without_a_note_and_holds_the_defaults() {
        let packaged = include_str!("../../../package/retrofit.ini");
        for text in [packaged.to_owned(), packaged.replace('\n', "\r\n")] {
            let loaded = parse(&text);
            assert_eq!(loaded.config, Config::default());
            assert!(loaded.notes.is_empty(), "{:?}", loaded.notes);
        }
    }

    #[test]
    fn an_empty_file_gives_the_defaults() {
        let loaded = parse("");
        assert_eq!(loaded.config, Config::default());
        assert!(loaded.notes.is_empty());
    }

    #[test]
    fn keys_switch_both_ways_with_spaces_comments_crlf_and_a_bom() {
        let loaded = parse(
            "\u{feff}# comment\r\n; another\r\n\r\n enabled = 0 \r\noptimization = off\r\nOutfit = 0\r\nmaps = no\r\nlua_jit=OFF\r\nmode = verify\r\nhold = measure\r\n\
             manifolds = off\r\ntree_pairs = check\r\nBody = Check\r\nsplit = check\r\nphysics_level = keep\r\n\
             trigger_contacts = check\r\ntrigger_pairs = off\r\nbody_index = check\r\nimpulse_queue = off\r\ntrigger_walk = check\r\ntrigger_once = off\r\npart_cull = off\r\nbuoyancy = check\r\ntree_insert = off\r\nsensor_keep = check\r\nlift_aim = off\r\nlift_place = check\r\nignored_touch = off\r\ncell_search = check\r\nthruster_ray = off\r\ntexture_mark = check\r\nlight_place = off\r\nweld_aim = check\r\nrow_solve = check\r\nauto_update = no\r\n\
             update_source = http\r\nperformance_readout = detailed\r\nbackpack_none = off\r\ngender_toggle = no\r\n\
             big_maps = 0\r\neditor_draw_distance = 6000\r\neditor_play = off\r\n\
             community_skins = no\r\nseen_skins = off\r\ntile_builder = 0\r\ntile_play = off\r\n",
        );
        assert_eq!(
            loaded.config,
            Config {
                enabled: false,
                optimization: false,
                outfit: false,
                maps: false,
                lua_jit: false,
                solver_mode: SolverMode::Verify,
                hold: HoldMode::Measure,
                manifolds: LeverMode::Off,
                tree_pairs: LeverMode::Check,
                trigger_contacts: LeverMode::Check,
                trigger_pairs: LeverMode::Off,
                body_index: LeverMode::Check,
                impulse_queue: LeverMode::Off,
                trigger_walk: LeverMode::Check,
                trigger_once: LeverMode::Off,
                part_cull: LeverMode::Off,
                buoyancy: LeverMode::Check,
                tree_insert: LeverMode::Off,
                sensor_keep: LeverMode::Check,
                lift_aim: LeverMode::Off,
                lift_place: LeverMode::Check,
                ignored_touch: LeverMode::Off,
                cell_search: LeverMode::Check,
                thruster_ray: LeverMode::Off,
                texture_mark: LeverMode::Check,
                light_place: LeverMode::Off,
                weld_aim: LeverMode::Check,
                row_solve: LeverMode::Check,
                body: LeverMode::Check,
                split: LeverMode::Check,
                physics_level: PhysicsLevel::Keep,
                performance_readout: Readout::Detailed,
                backpack_none: false,
                gender_toggle: false,
                community_skins: false,
                seen_skins: false,
                big_maps: false,
                editor_draw_distance: 6000,
                editor_play: false,
                tile_builder: false,
                tile_play: false,
                auto_update: false,
                update_source: UpdateSource::Http,
            }
        );
        assert!(parse("auto_update=0\nauto_update=on").config.auto_update);
        assert!(Config::default().auto_update);
        assert!(loaded.notes.is_empty(), "{:?}", loaded.notes);
        assert!(parse("lua_jit=0\nlua_jit=true").config.lua_jit);
        assert_eq!(
            parse("mode=verify\nmode=safe").config.solver_mode,
            SolverMode::Safe
        );
        assert_eq!(
            parse("mode=safe\nmode=FULL").config.solver_mode,
            SolverMode::Full
        );
        assert_eq!(Config::default().solver_mode, SolverMode::Full);
        assert_eq!(parse("hold=off\nhold=on").config.hold, HoldMode::On);
        assert_eq!(parse("hold=on\nhold=off").config.hold, HoldMode::Off);
        assert_eq!(Config::default().hold, HoldMode::On);
        assert_eq!(parse("split=off\nsplit=on").config.split, LeverMode::On);
        assert_eq!(parse("split=on\nsplit=off").config.split, LeverMode::Off);
        assert_eq!(Config::default().split, LeverMode::On);
        assert_eq!(parse("body=off\nbody=on").config.body, LeverMode::On);
        assert_eq!(parse("body=on\nbody=off").config.body, LeverMode::Off);
        assert_eq!(Config::default().body, LeverMode::On);
        assert_eq!(
            parse("manifolds=check\nmanifolds=on").config.manifolds,
            LeverMode::On
        );
        assert_eq!(Config::default().manifolds, LeverMode::On);
        assert_eq!(
            parse("tree_pairs=on\ntree_pairs=off").config.tree_pairs,
            LeverMode::Off
        );
        assert_eq!(Config::default().tree_pairs, LeverMode::On);
        assert_eq!(
            parse("trigger_contacts=on\ntrigger_contacts=off")
                .config
                .trigger_contacts,
            LeverMode::Off
        );
        assert_eq!(Config::default().trigger_contacts, LeverMode::On);
        assert_eq!(
            parse("trigger_pairs=off\ntrigger_pairs=check")
                .config
                .trigger_pairs,
            LeverMode::Check
        );
        assert_eq!(Config::default().trigger_pairs, LeverMode::On);
        assert_eq!(
            parse("body_index=off\nbody_index=check").config.body_index,
            LeverMode::Check
        );
        assert_eq!(Config::default().body_index, LeverMode::On);
        assert_eq!(
            parse("impulse_queue=check\nimpulse_queue=off")
                .config
                .impulse_queue,
            LeverMode::Off
        );
        assert_eq!(Config::default().impulse_queue, LeverMode::On);
        assert_eq!(
            parse("trigger_walk=check\ntrigger_walk=off")
                .config
                .trigger_walk,
            LeverMode::Off
        );
        assert_eq!(Config::default().trigger_walk, LeverMode::On);
        assert_eq!(
            parse("trigger_once=check\ntrigger_once=off")
                .config
                .trigger_once,
            LeverMode::Off
        );
        assert_eq!(Config::default().trigger_once, LeverMode::On);
        assert_eq!(
            parse("part_cull=check\npart_cull=off").config.part_cull,
            LeverMode::Off
        );
        assert_eq!(Config::default().part_cull, LeverMode::On);
        assert_eq!(
            parse("buoyancy=check\nbuoyancy=off").config.buoyancy,
            LeverMode::Off
        );
        assert_eq!(Config::default().buoyancy, LeverMode::On);
        assert_eq!(
            parse("tree_insert=off\ntree_insert=check")
                .config
                .tree_insert,
            LeverMode::Check
        );
        assert_eq!(Config::default().tree_insert, LeverMode::On);
        assert_eq!(
            parse("sensor_keep=check\nsensor_keep=off")
                .config
                .sensor_keep,
            LeverMode::Off
        );
        assert_eq!(Config::default().sensor_keep, LeverMode::On);
        assert_eq!(
            parse("lift_aim=off\nlift_aim=check").config.lift_aim,
            LeverMode::Check
        );
        assert_eq!(Config::default().lift_aim, LeverMode::On);
        assert_eq!(
            parse("lift_place=off\nlift_place=check").config.lift_place,
            LeverMode::Check
        );
        assert_eq!(Config::default().lift_place, LeverMode::On);
        assert_eq!(
            parse("ignored_touch=check\nignored_touch=off")
                .config
                .ignored_touch,
            LeverMode::Off
        );
        assert_eq!(Config::default().ignored_touch, LeverMode::On);
        assert_eq!(
            parse("cell_search=check\ncell_search=off")
                .config
                .cell_search,
            LeverMode::Off
        );
        assert_eq!(Config::default().cell_search, LeverMode::On);
        assert_eq!(
            parse("thruster_ray=check\nthruster_ray=off")
                .config
                .thruster_ray,
            LeverMode::Off
        );
        assert_eq!(Config::default().thruster_ray, LeverMode::On);
        assert_eq!(
            parse("texture_mark=check\ntexture_mark=off")
                .config
                .texture_mark,
            LeverMode::Off
        );
        assert_eq!(Config::default().texture_mark, LeverMode::On);
        assert_eq!(
            parse("light_place=check\nlight_place=off")
                .config
                .light_place,
            LeverMode::Off
        );
        assert_eq!(Config::default().light_place, LeverMode::On);
        assert_eq!(
            parse("weld_aim=off\nweld_aim=check").config.weld_aim,
            LeverMode::Check
        );
        assert_eq!(Config::default().weld_aim, LeverMode::On);
        assert_eq!(
            parse("row_solve=check\nrow_solve=off").config.row_solve,
            LeverMode::Off
        );
        assert_eq!(Config::default().row_solve, LeverMode::On);
        assert_eq!(
            parse("physics_level=auto\nphysics_level=keep")
                .config
                .physics_level,
            PhysicsLevel::Keep
        );
        assert_eq!(
            parse("physics_level=keep\nphysics_level=auto")
                .config
                .physics_level,
            PhysicsLevel::Auto
        );
        assert_eq!(Config::default().physics_level, PhysicsLevel::Auto);
        assert_eq!(
            parse("update_source=http\nupdate_source=workshop")
                .config
                .update_source,
            UpdateSource::Workshop
        );
        assert_eq!(Config::default().update_source, UpdateSource::Workshop);
        assert_eq!(
            parse("performance_readout=detailed\nperformance_readout=off")
                .config
                .performance_readout,
            Readout::Off
        );
        assert_eq!(Config::default().performance_readout, Readout::Off);
        assert!(
            parse("backpack_none=0\nbackpack_none=yes")
                .config
                .backpack_none
        );
        assert!(Config::default().backpack_none);
        assert!(
            parse("gender_toggle=0\ngender_toggle=1")
                .config
                .gender_toggle
        );
        assert!(Config::default().gender_toggle);
        assert!(
            parse("community_skins=0\ncommunity_skins=1")
                .config
                .community_skins
        );
        assert!(!parse("community_skins=off").config.community_skins);
        assert!(Config::default().community_skins);
        assert!(parse("seen_skins=0\nseen_skins=1").config.seen_skins);
        assert!(Config::default().seen_skins);
        assert!(parse("big_maps=0\nbig_maps=1").config.big_maps);
        assert!(Config::default().big_maps);
        assert!(parse("editor_play=0\neditor_play=1").config.editor_play);
        assert!(Config::default().editor_play);
        assert!(parse("tile_builder=0\ntile_builder=1").config.tile_builder);
        assert!(Config::default().tile_builder);
        assert!(parse("tile_play=0\ntile_play=1").config.tile_play);
        assert!(Config::default().tile_play);
        for part in Part::ALL {
            assert!(Config::default().part_on(part), "{part:?} on by default");
            let off = parse(&format!("{}=0", part.key())).config;
            assert!(!off.part_on(part), "{part:?} off by its key");
            for other in Part::ALL.into_iter().filter(|&other| other != part) {
                assert!(off.part_on(other), "{part:?}'s key leaves {other:?} on");
            }
        }
    }

    #[test]
    fn keys_in_any_case_and_comments_after_the_value() {
        let loaded = parse(
            "Enabled=0 ; testing\nLUA_JIT = off # for now\nMODE=Verify ; checking\nHOLD=Measure # a/b\n\
             Manifolds=Check # compare\nTree_Pairs=Off # game\nBODY=Off ; dense\nSPLIT=Off ; whole\n\
             Physics_Level=KEEP # lag\nTRIGGER_CONTACTS=Check # water\nTrigger_Pairs=CHECK ; parts\nBody_Index=OFF ; scan\nImpulse_Queue=Check # copy\nTRIGGER_WALK=Off ; walk\nTrigger_Once=CHECK ; twice\nPart_Cull=Check # view\nBUOYANCY=Off ; water\nTree_Insert=Check\nSensor_Keep=OFF ; sweep\nLift_Aim=Check\nLift_Place=OFF ; above\nIgnored_Touch=Check\nCell_Search=OFF ; squares\nThruster_Ray=Check\nTexture_Mark=OFF ; models\nLight_Place=Check\nWELD_AIM=Off # tool\nROW_SOLVE=Off ; rows\n\
             Auto_Update=OFF # offline\nUpdate_Source=HTTP ; reserve\nPerformance_Readout=Simple # corner\n\
             Backpack_None=0 ; vanilla\nGender_Toggle=off # vanilla\nBig_Maps=no ; 32\nEditor_Draw_Distance=6000 # far\nEditor_Play=0 ; none\nCommunity_Skins=0 ; plain\nSeen_Skins=no # none\nTILE_BUILDER=off ; vanilla\nTile_Play=0 # none",
        );
        assert_eq!(
            loaded.config,
            Config {
                enabled: false,
                optimization: true,
                outfit: true,
                maps: true,
                lua_jit: false,
                solver_mode: SolverMode::Verify,
                hold: HoldMode::Measure,
                manifolds: LeverMode::Check,
                tree_pairs: LeverMode::Off,
                trigger_contacts: LeverMode::Check,
                trigger_pairs: LeverMode::Check,
                body_index: LeverMode::Off,
                impulse_queue: LeverMode::Check,
                trigger_walk: LeverMode::Off,
                trigger_once: LeverMode::Check,
                part_cull: LeverMode::Check,
                buoyancy: LeverMode::Off,
                tree_insert: LeverMode::Check,
                sensor_keep: LeverMode::Off,
                lift_aim: LeverMode::Check,
                lift_place: LeverMode::Off,
                ignored_touch: LeverMode::Check,
                cell_search: LeverMode::Off,
                thruster_ray: LeverMode::Check,
                texture_mark: LeverMode::Off,
                light_place: LeverMode::Check,
                weld_aim: LeverMode::Off,
                row_solve: LeverMode::Off,
                body: LeverMode::Off,
                split: LeverMode::Off,
                physics_level: PhysicsLevel::Keep,
                performance_readout: Readout::Simple,
                backpack_none: false,
                gender_toggle: false,
                community_skins: false,
                seen_skins: false,
                big_maps: false,
                editor_draw_distance: 6000,
                editor_play: false,
                tile_builder: false,
                tile_play: false,
                auto_update: false,
                update_source: UpdateSource::Http,
            }
        );
        assert!(loaded.notes.is_empty(), "{:?}", loaded.notes);
    }

    #[test]
    fn a_draw_distance_outside_the_range_is_clamped_and_one_not_a_number_kept_with_a_note() {
        let loaded = parse("editor_draw_distance=10");
        assert_eq!(loaded.config.editor_draw_distance, 1000);
        assert_eq!(
            loaded.notes,
            [
                "retrofit.ini line 1: editor_draw_distance=10 is outside 1000 to 16384 metres, took editor_draw_distance=1000"
            ]
        );
        assert_eq!(
            parse("editor_draw_distance=99999")
                .config
                .editor_draw_distance,
            16384
        );
        let loaded = parse("editor_draw_distance=5000");
        assert_eq!(loaded.config.editor_draw_distance, 5000);
        assert!(loaded.notes.is_empty());
        let loaded = parse("editor_draw_distance=far");
        assert_eq!(loaded.config.editor_draw_distance, DEFAULT_DRAW_METRES);
        assert_eq!(
            loaded.notes,
            [
                "retrofit.ini line 1: editor_draw_distance=far is not a number of metres from 1000 to 16384, kept editor_draw_distance=4000"
            ]
        );
    }

    #[test]
    fn a_lever_that_is_not_one_keeps_the_last_and_says_so() {
        let loaded = parse("split=check\nsplit=verify");
        assert_eq!(loaded.config.split, LeverMode::Check);
        assert_eq!(
            loaded.notes,
            ["retrofit.ini line 2: split=verify is not on, check or off, kept split=check"]
        );
    }

    #[test]
    fn a_physics_level_that_is_not_one_keeps_the_last_and_says_so() {
        let loaded = parse("physics_level=keep\nphysics_level=on");
        assert_eq!(loaded.config.physics_level, PhysicsLevel::Keep);
        assert_eq!(
            loaded.notes,
            ["retrofit.ini line 2: physics_level=on is not auto or keep, kept physics_level=keep"]
        );
    }

    #[test]
    fn a_readout_that_is_not_one_keeps_the_last_and_says_so() {
        let loaded = parse("performance_readout=simple\nperformance_readout=on");
        assert_eq!(loaded.config.performance_readout, Readout::Simple);
        assert_eq!(
            loaded.notes,
            [
                "retrofit.ini line 2: performance_readout=on is not off, simple or detailed, kept \
                 performance_readout=simple"
            ]
        );
    }

    #[test]
    fn an_update_source_that_is_not_one_keeps_the_last_and_says_so() {
        let loaded = parse("update_source=steam");
        assert_eq!(loaded.config.update_source, UpdateSource::Workshop);
        assert_eq!(
            loaded.notes,
            [
                "retrofit.ini line 1: update_source=steam is not workshop or http, kept update_source=workshop"
            ]
        );
    }

    #[test]
    fn a_hold_that_is_not_one_keeps_the_last_and_says_so() {
        let loaded = parse("hold=measure\nhold=1");
        assert_eq!(loaded.config.hold, HoldMode::Measure);
        assert_eq!(
            loaded.notes,
            ["retrofit.ini line 2: hold=1 is not on, measure or off, kept hold=measure"]
        );
    }

    #[test]
    fn a_mode_that_is_not_one_keeps_the_last_and_says_so() {
        let loaded = parse("mode=verify\nmode=fast");
        assert_eq!(loaded.config.solver_mode, SolverMode::Verify);
        assert_eq!(
            loaded.notes,
            ["retrofit.ini line 2: mode=fast is not full, safe or verify, kept mode=verify"]
        );
    }

    #[test]
    fn a_bad_value_keeps_the_default_and_says_so() {
        let loaded = parse("lua_jit=2");
        assert!(loaded.config.lua_jit);
        assert_eq!(
            loaded.notes,
            [
                "retrofit.ini line 1: lua_jit=2 is not 1 or 0 (or on/off, yes/no, true/false), kept lua_jit=1"
            ]
        );
    }

    #[test]
    fn utf16_with_a_mark_reads_like_utf8() {
        let bytes: Vec<u8> = [0xfeff_u16]
            .into_iter()
            .chain("enabled=0\r\n".encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect();
        let (text, replaced) = decode(&bytes);
        assert!(!replaced);
        assert!(!parse(&text).config.enabled);
    }

    #[test]
    fn a_local_code_page_comment_keeps_the_keys_and_is_noted() {
        // A Cyrillic comment saved in Windows-1251, then a key.
        let (text, replaced) = decode(b"# \xe2\xe8\xec\xea\xed\xe5\xed\xee\r\nenabled=0\r\n");
        assert!(replaced);
        assert!(!parse(&text).config.enabled);
    }

    #[test]
    fn unknown_keys_and_stray_lines_are_named_and_ignored() {
        let loaded = parse("turbo=1\n[retrofit]\nenabled=1");
        assert_eq!(loaded.config, Config::default());
        assert_eq!(
            loaded.notes,
            [
                "retrofit.ini line 1: unknown key 'turbo', ignored",
                "retrofit.ini line 2: '[retrofit]' is not key=value, ignored",
            ]
        );
    }

    #[test]
    fn a_missing_file_gives_the_defaults_with_a_note() {
        let loaded = load(Path::new("this file does not exist.ini"));
        assert_eq!(loaded.config, Config::default());
        assert_eq!(loaded.notes, ["no retrofit.ini in Retrofit: defaults"]);
    }

    #[test]
    fn each_launch_option_is_a_whole_argument_in_any_case_after_the_program() {
        let option = |list: &[&str]| launch_option(args(list));
        assert_eq!(
            option(&["game.exe", "-dev", "-NoRetrofit"]),
            LaunchOption::Off
        );
        assert_eq!(
            option(&["game.exe", "-dev", "-NoRetrofitSpeedUp"]),
            LaunchOption::NoSpeedUps
        );
        assert_eq!(option(&["game.exe", "-dev"]), LaunchOption::Normal);
        assert_eq!(option(&["-noretrofit"]), LaunchOption::Normal);
        assert_eq!(option(&["-noretrofitspeedup"]), LaunchOption::Normal);
        assert_eq!(
            option(&[
                "game.exe",
                "-noretrofitx",
                "x-noretrofit",
                "-noretrofitspeedups",
                "-noretrofitspeed"
            ]),
            LaunchOption::Normal
        );
    }

    #[test]
    fn noretrofit_outranks_noretrofitspeedup_wherever_each_stands() {
        for list in [
            ["game.exe", "-noretrofitspeedup", "-noretrofit"],
            ["game.exe", "-noretrofit", "-noretrofitspeedup"],
        ] {
            assert_eq!(launch_option(args(&list)), LaunchOption::Off, "{list:?}");
        }
    }
}
