//! The game's exes, kept outside the repository, mapped as the Windows loader maps them: headers and sections at their
//! RVAs, base relocations applied for the buffer's address. Discovery's oracle and every test that needs the game's
//! real code read them, so the repository carries none of it. `RETROFIT_GAME_EXES` names the folder holding
//! `ScrapMechanic-<build>.exe` for each known build (`ScrapMechanic-915.exe`); those tests
//! are ignored by default and run with `cargo test -p retrofit -- --ignored`.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use super::build::{
    AlertSites, BackpackNoneSites, BigMapsSites, BodyIndexSites, BuoyancySites, CellSearchSites,
    ClientPageSites, EditorPlaySites, FittedPageSites, FullModeSites, GenderToggleSites, HoldSites,
    IgnoredTouchSites, ImpulseQueueSites, KNOWN, LevelHoldSites, LiftAimSites, LiftPlaceSites,
    LightPlaceSites, ManifoldSites, MenuLineSites, ModsMenuSites, OnOffRowSites, PageRowSites,
    PartCullSites, PieceIconSites, PieceLayerSites, PieceNameSites, PiecePartSites,
    PieceRedressSites, PieceSites, PieceWireSites, PopupSites, ReadoutRowSites, ReadoutSites,
    RowSolveSites, SenderSites, SensorKeepSites, StreamedTerrainSites, TextureMarkSites,
    ThrusterRaySites, TileEditorSites, TreeInsertSites, TreePairSites, TriggerContactSites,
    TriggerOnceSites, TriggerPairSites, TriggerWalkSites, WeldAimSites,
};
use super::discover::{self, Discovery, Missing, SolverPlaces};
use super::image::Image;

pub const FOLDER_VARIABLE: &str = "RETROFIT_GAME_EXES";

// PE32+ header fields (offsets from the NT signature, or within a header or a block).
const DOS_NEW_HEADER: usize = 0x3c;
const OPTIONAL_HEADER: usize = 24;
const NUMBER_OF_SECTIONS: usize = 6;
const SIZE_OF_OPTIONAL_HEADER: usize = 20;
const IMAGE_BASE: usize = 24;
const SIZE_OF_IMAGE: usize = 56;
const SIZE_OF_HEADERS: usize = 60;
const DIRECTORIES: usize = 112;
const BASE_RELOCATION_DIRECTORY: usize = 5;
const SECTION_HEADER_SIZE: usize = 40;
const SECTION_RVA: usize = 12;
const SECTION_RAW_SIZE: usize = 16;
const SECTION_RAW_OFFSET: usize = 20;
const RELOCATION_BLOCK_HEADER: usize = 8;
const RELOCATION_DIR64: u16 = 10;
const RELOCATION_ABSOLUTE: u16 = 0;

/// A known build's exe as the loader would map it, and what discovery finds in it.
pub struct StoredExe {
    pub version: &'static str,
    file: Vec<u8>,
    mapped: Vec<u8>,
    pub discovery: Discovery,
}

impl StoredExe {
    pub fn image(&self) -> Image {
        Image::over(&self.mapped)
    }

    /// A fresh mapping of the same file, to change: a copy of `mapped` would keep pointers relocated for another
    /// address.
    pub fn map_again(&self) -> Vec<u8> {
        map(&self.file).expect("it mapped once")
    }

    pub fn solver(&self) -> &SolverPlaces {
        self.found(&self.discovery.solver)
    }

    pub fn full_mode(&self) -> &FullModeSites {
        self.found(&self.discovery.full_mode)
    }

    pub fn hold(&self) -> &HoldSites {
        self.found(&self.discovery.hold)
    }

    pub fn senders(&self) -> &SenderSites {
        self.found(&self.discovery.senders)
    }

    pub fn manifolds(&self) -> &ManifoldSites {
        self.found(&self.discovery.manifolds)
    }

    pub fn tree_pairs(&self) -> &TreePairSites {
        self.found(&self.discovery.tree_pairs)
    }

    pub fn trigger_contacts(&self) -> &TriggerContactSites {
        self.found(&self.discovery.trigger_contacts)
    }

    pub fn trigger_pairs(&self) -> &TriggerPairSites {
        self.found(&self.discovery.trigger_pairs)
    }

    pub fn impulse_queue(&self) -> &ImpulseQueueSites {
        self.found(&self.discovery.impulse_queue)
    }

    pub fn trigger_once(&self) -> &TriggerOnceSites {
        self.found(&self.discovery.trigger_once)
    }

    pub fn trigger_walk(&self) -> &TriggerWalkSites {
        self.found(&self.discovery.trigger_walk)
    }

    pub fn row_solve(&self) -> &RowSolveSites {
        self.found(&self.discovery.row_solve)
    }

    pub fn tree_insert(&self) -> &TreeInsertSites {
        self.found(&self.discovery.tree_insert)
    }

    pub fn sensor_keep(&self) -> &SensorKeepSites {
        self.found(&self.discovery.sensor_keep)
    }

    pub fn lift_aim(&self) -> &LiftAimSites {
        self.found(&self.discovery.lift_aim)
    }

    pub fn lift_place(&self) -> &LiftPlaceSites {
        self.found(&self.discovery.lift_place)
    }

    pub fn ignored_touch(&self) -> &IgnoredTouchSites {
        self.found(&self.discovery.ignored_touch)
    }

    pub fn cell_search(&self) -> &CellSearchSites {
        self.found(&self.discovery.cell_search)
    }

    pub fn thruster_ray(&self) -> &ThrusterRaySites {
        self.found(&self.discovery.thruster_ray)
    }

    pub fn texture_mark(&self) -> &TextureMarkSites {
        self.found(&self.discovery.texture_mark)
    }

    pub fn light_place(&self) -> &LightPlaceSites {
        self.found(&self.discovery.light_place)
    }

    pub fn weld_aim(&self) -> &WeldAimSites {
        self.found(&self.discovery.weld_aim)
    }

    pub fn buoyancy(&self) -> &BuoyancySites {
        self.found(&self.discovery.buoyancy)
    }

    pub fn part_cull(&self) -> &PartCullSites {
        self.found(&self.discovery.part_cull)
    }

    pub fn body_index(&self) -> &BodyIndexSites {
        self.found(&self.discovery.body_index)
    }

    pub fn level_hold(&self) -> &LevelHoldSites {
        self.found(&self.discovery.level_hold)
    }

    pub fn popup(&self) -> &PopupSites {
        self.found(&self.discovery.popup)
    }

    pub fn page_rows(&self) -> &PageRowSites {
        self.found(&self.discovery.page_rows)
    }

    pub fn display_page(&self) -> &FittedPageSites {
        self.found(&self.discovery.display_page)
    }

    pub fn client_page(&self) -> &ClientPageSites {
        self.found(&self.discovery.client_page)
    }

    pub fn on_off_row(&self) -> &OnOffRowSites {
        self.found(&self.discovery.on_off_row)
    }

    pub fn alert(&self) -> &AlertSites {
        self.found(&self.discovery.alert)
    }

    pub fn readout(&self) -> &ReadoutSites {
        self.found(&self.discovery.readout)
    }

    pub fn readout_row(&self) -> &ReadoutRowSites {
        self.found(&self.discovery.readout_row)
    }

    pub fn menu_line(&self) -> &MenuLineSites {
        self.found(&self.discovery.menu_line)
    }

    pub fn mods_menu(&self) -> &ModsMenuSites {
        self.found(&self.discovery.mods_menu)
    }

    pub fn backpack_none(&self) -> &BackpackNoneSites {
        self.found(&self.discovery.backpack_none)
    }

    pub fn gender_toggle(&self) -> &GenderToggleSites {
        self.found(&self.discovery.gender_toggle)
    }

    pub fn pieces(&self) -> &PieceSites {
        self.found(&self.discovery.pieces)
    }

    pub fn piece_icons(&self) -> &PieceIconSites {
        self.found(&self.discovery.piece_icons)
    }

    pub fn piece_wire(&self) -> &PieceWireSites {
        self.found(&self.discovery.piece_wire)
    }

    pub fn piece_layers(&self) -> &PieceLayerSites {
        self.found(&self.discovery.piece_layers)
    }

    pub fn piece_names(&self) -> &PieceNameSites {
        self.found(&self.discovery.piece_names)
    }

    pub fn piece_parts(&self) -> &PiecePartSites {
        self.found(&self.discovery.piece_parts)
    }

    pub fn piece_redress(&self) -> &PieceRedressSites {
        self.found(&self.discovery.piece_redress)
    }

    pub fn editor_play(&self) -> &EditorPlaySites {
        self.found(&self.discovery.editor_play)
    }

    pub fn tile_editor(&self) -> &TileEditorSites {
        self.found(&self.discovery.tile_editor)
    }

    pub fn big_maps(&self) -> &BigMapsSites {
        self.found(&self.discovery.big_maps)
    }

    pub fn streamed_terrain(&self) -> &StreamedTerrainSites {
        self.found(&self.discovery.streamed_terrain)
    }

    fn found<'a, T>(&self, feature: &'a Result<T, Missing>) -> &'a T {
        feature
            .as_ref()
            .unwrap_or_else(|missing| panic!("{}: {missing}", self.version))
    }
}

/// Every known build's stored exe, mapped and discovered once per test run.
pub fn stored() -> &'static [StoredExe] {
    static STORED: OnceLock<Vec<StoredExe>> = OnceLock::new();
    STORED.get_or_init(|| {
        let folder = std::env::var_os(FOLDER_VARIABLE).unwrap_or_else(|| {
            panic!("set {FOLDER_VARIABLE} to the folder holding ScrapMechanic-<build>.exe for each known build")
        });
        KNOWN
            .iter()
            .map(|build| {
                let path = exe_path(Path::new(&folder), build.version);
                let file = std::fs::read(&path)
                    .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
                let mapped = map(&file).unwrap_or_else(|why| panic!("{}: {why}", path.display()));
                let discovery = discover::discover(&Image::over(&mapped));
                StoredExe {
                    version: build.version,
                    file,
                    mapped,
                    discovery,
                }
            })
            .collect()
    })
}

/// `ScrapMechanic-915.exe` for 1.1.0.915: the build number after the version's last dot.
fn exe_path(folder: &Path, version: &str) -> PathBuf {
    let build = version.rsplit('.').next().unwrap_or(version);
    folder.join(format!("ScrapMechanic-{build}.exe"))
}

/// The exe file laid out at its RVAs and relocated for the returned buffer's address.
pub fn map(file: &[u8]) -> Result<Vec<u8>, &'static str> {
    let nt = read_u32(file, DOS_NEW_HEADER).ok_or("no DOS header")? as usize;
    let optional = nt + OPTIONAL_HEADER;
    let sections = usize::from(read_u16(file, nt + NUMBER_OF_SECTIONS).ok_or("no file header")?);
    let optional_size =
        usize::from(read_u16(file, nt + SIZE_OF_OPTIONAL_HEADER).ok_or("no file header")?);
    let size = read_u32(file, optional + SIZE_OF_IMAGE).ok_or("no optional header")? as usize;
    let headers = read_u32(file, optional + SIZE_OF_HEADERS).ok_or("no optional header")? as usize;
    let image_base = read_u64(file, optional + IMAGE_BASE).ok_or("no optional header")?;
    let mut mapped = vec![0u8; size];
    let header_bytes = file.get(..headers).ok_or("headers past the file")?;
    mapped
        .get_mut(..headers)
        .ok_or("headers past the image")?
        .copy_from_slice(header_bytes);
    let table = optional + optional_size;
    for index in 0..sections {
        let header = table + index * SECTION_HEADER_SIZE;
        let field = |offset| {
            read_u32(file, header + offset)
                .map(|value| value as usize)
                .ok_or("a section header past the file")
        };
        let (rva, raw_size, raw_at) = (
            field(SECTION_RVA)?,
            field(SECTION_RAW_SIZE)?,
            field(SECTION_RAW_OFFSET)?,
        );
        let len = raw_size.min(size.saturating_sub(rva));
        let raw = file
            .get(raw_at..raw_at + len)
            .ok_or("a section past the file")?;
        mapped[rva..rva + len].copy_from_slice(raw);
    }
    let delta = (mapped.as_ptr() as u64).wrapping_sub(image_base);
    let directory = optional + DIRECTORIES + BASE_RELOCATION_DIRECTORY * 8;
    let (relocations, relocations_size) = (
        read_u32(&mapped, directory).ok_or("no relocation directory")? as usize,
        read_u32(&mapped, directory + 4).ok_or("no relocation directory")? as usize,
    );
    relocate(&mut mapped, relocations, relocations_size, delta)?;
    Ok(mapped)
}

// Adds `delta` to every DIR64 field the relocation blocks name.
fn relocate(mapped: &mut [u8], start: usize, size: usize, delta: u64) -> Result<(), &'static str> {
    let mut block = start;
    while block + RELOCATION_BLOCK_HEADER <= start + size {
        let page = read_u32(mapped, block).ok_or("a relocation block past the image")? as usize;
        let block_size =
            read_u32(mapped, block + 4).ok_or("a relocation block past the image")? as usize;
        if block_size < RELOCATION_BLOCK_HEADER {
            return Err("a relocation block shorter than its header");
        }
        for entry in (block + RELOCATION_BLOCK_HEADER..block + block_size).step_by(2) {
            let entry = read_u16(mapped, entry).ok_or("a relocation past the image")?;
            let at = page + usize::from(entry & 0xfff);
            match entry >> 12 {
                RELOCATION_ABSOLUTE => {}
                RELOCATION_DIR64 => {
                    let value = read_u64(mapped, at).ok_or("a relocated field past the image")?;
                    mapped[at..at + 8].copy_from_slice(&value.wrapping_add(delta).to_le_bytes());
                }
                _ => return Err("a relocation type other than DIR64"),
            }
        }
        block += block_size;
    }
    Ok(())
}

fn read_u16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn read_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn read_u64(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
}
