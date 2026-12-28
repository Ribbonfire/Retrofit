//! Retrofit's parts, each with a switch of its own that the player can turn off. A part groups the `retrofit.ini`
//! settings that go off with it: while the part is off, every one of them is left out whatever its key says, and while
//! it is on, each follows its key. Settings outside every part (the module's own switch, the updater, and the readout,
//! which also measures the game without the speed-ups) always follow their keys.
//!
//! The switch in the MODS panel removes a part completely, its row in the game's options included. Those rows (Keep
//! Advanced, Community Skins) are quick switches for a part that is on, and work inside a world too.
//!
//! Every part is on by default. A change applies from the next start, because a part's hooks go in only while the game
//! starts.

/// A part of Retrofit with a switch of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Optimization,
    Outfit,
    Maps,
}

pub const OPTIMIZATION_KEY: &str = "optimization";
pub const OUTFIT_KEY: &str = "outfit";
pub const MAPS_KEY: &str = "maps";

impl Part {
    /// Every part, in the MODS panel's order.
    pub const ALL: [Self; 3] = [Self::Optimization, Self::Outfit, Self::Maps];

    /// The part's own key in `retrofit.ini`.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Optimization => OPTIMIZATION_KEY,
            Self::Outfit => OUTFIT_KEY,
            Self::Maps => MAPS_KEY,
        }
    }

    /// The keys of `retrofit.ini` the part leaves out when it is off. The optimizations are the speed-ups the
    /// `-noretrofitspeedup` launch option leaves out, and the physics level, which that option keeps.
    pub const fn settings(self) -> &'static [&'static str] {
        match self {
            Self::Optimization => &[
                "mode",
                "body",
                "split",
                "manifolds",
                "tree_pairs",
                "trigger_contacts",
                "trigger_pairs",
                "body_index",
                "impulse_queue",
                "trigger_walk",
                "trigger_once",
                "part_cull",
                "buoyancy",
                "tree_insert",
                "sensor_keep",
                "lift_aim",
                "lift_place",
                "ignored_touch",
                "cell_search",
                "thruster_ray",
                "texture_mark",
                "light_place",
                "weld_aim",
                "row_solve",
                "hold",
                "lua_jit",
                "physics_level",
            ],
            Self::Outfit => &[
                "community_skins",
                "seen_skins",
                "gender_toggle",
                "backpack_none",
            ],
            Self::Maps => &[
                "big_maps",
                "editor_draw_distance",
                "editor_play",
                "tile_builder",
                "tile_play",
            ],
        }
    }

    /// The log's line for a part the file turns off, which installs none of its settings.
    pub fn off_line(self, file: &str) -> String {
        format!(
            "{key}: off ({key}=0 in {file}): {} stay out",
            self.settings().join(", "),
            key = self.key()
        )
    }
}

#[cfg(test)]
mod tests;
