//! Where the outfit pieces enter the game's customization manager: the item load, insert and integrity check, the
//! registration of the game's folder variables, and the layouts of the records read there.

use super::Site;

#[derive(Debug, PartialEq, Eq)]
pub struct PieceSites {
    /// `call loader` in the manager's init, the loader's only caller. Retargeted so our items load after the game's.
    pub loader_call: Site,
    /// The item loader `(manager, const std::string* path)`, which fills the item map and the category lists.
    pub loader: Site,
    /// `unordered_map<uuid, Item>::emplace(map, pair<Node*, bool>* out, const uuid* key, const Item* value)`, the
    /// map being the manager itself: it copy-constructs the record into a node of the game's own heap.
    pub insert: Site,
    /// `vector<T*>::_Emplace_reallocate(vector*, T** where, T* const* value)`: the loader's growth of a full list.
    pub grow: Site,
    /// `call integrity` in the sanitizer, the check's only caller. Retargeted so the check accepts our items.
    pub integrity_call: Site,
    /// The integrity check `(const Item*, const optional* owner, bool male) -> bool`.
    pub integrity: Site,
    /// A `call register` in the folder setup. Retargeted so our content folder is registered beside the game's.
    pub register_call: Site,
    /// `DirectoryManager::register(manager, const std::string* name, const std::string* folder)`.
    pub register: Site,
}

impl PieceSites {
    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> [(&'static str, &Site); 8] {
        [
            ("item loader call", &self.loader_call),
            ("item loader", &self.loader),
            ("item insert", &self.insert),
            ("pointer vector growth", &self.grow),
            ("integrity check call", &self.integrity_call),
            ("integrity check", &self.integrity),
            ("content register call", &self.register_call),
            ("content register", &self.register),
        ]
    }
}

/// The character menu's tile draw, called by the item grid's MyGUI delegate for every visible tile. It sets the
/// tile's "ItemIcon" ImageBox to `<uuid>_male` or `<uuid>_female`, and the game's icon map has no frame under that
/// name for one of our uuids.
#[derive(Debug, PartialEq, Eq)]
pub struct PieceIconSites {
    /// `lea rdx, [draw]` where the menu makes the delegate. Retargeted so our tiles get their icons too.
    pub draw_delegate: Site,
    /// The tile draw `(gui, ItemBox* sender, Widget* item, const IBDrawItemInfo* info)`.
    pub draw: Site,
    /// `Widget::findWidget(this, const std::string&)`, reached through the draw's own call.
    pub find_widget: Site,
    /// `castType<ImageBox>(Widget*, bool throw)`. Returns null for a widget of another type when `throw` is false.
    pub image_box_cast: Site,
    /// `ImageBox::setItemName(this, const std::string&)`. Never called; its body pins `IMAGE_BOX_ITEM_NAME`.
    pub set_item_name: Site,
    /// `ImageBox::setImageTexture(this, const std::string&)`. Without icon-map frames it shows the whole texture.
    pub set_image_texture: Site,
}

impl PieceIconSites {
    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> [(&'static str, &Site); 6] {
        [
            ("tile draw delegate", &self.draw_delegate),
            ("tile draw", &self.draw),
            ("ImageBox cast", &self.image_box_cast),
            ("tile widget find", &self.find_widget),
            ("ImageBox set item name", &self.set_item_name),
            ("ImageBox set texture", &self.set_image_texture),
        ]
    }
}

/// `ImageBox::mItemName`, the std::string `setItemName` keeps.
pub const IMAGE_BOX_ITEM_NAME: usize = 0x3c8;

/// The character menu's pick and its tiles' selected state, for the two-layer outfit: a skin's piece is worn over
/// the slot's vanilla pick, which keeps the game's yellow frame while the piece's tile gets the same frame in blue.
#[derive(Debug, PartialEq, Eq)]
pub struct PieceLayerSites {
    /// `lea rcx, [pick]` where the menu makes the grid's pick delegate. Retargeted so picking one of our pieces lays
    /// it over the slot's vanilla item, or takes it off again.
    pub pick_delegate: Site,
    /// The pick `(gui, ItemBox* sender, size_t index)`: writes the clicked item's uuid into the menu's character,
    /// applies it to the preview (`MENU_APPLY_SLOT`) and redraws the grid.
    pub pick: Site,
    /// `ItemBox::redrawAllItems(this)`, as the pick calls it.
    pub redraw: Site,
    /// `castType<Button>(Widget*, bool throw)`, as the tile draw calls it on the tile's "MainPanel".
    pub button_cast: Site,
    /// `Button::setStateSelected(this, bool)`: the tile's selected frame, the skin's "pushed" state.
    pub set_state_selected: Site,
    /// `SkinItem::_setTextureName(this, const std::string&)`, the tail of `setImageTexture`. Swaps the skin's
    /// texture and keeps its states' texture coordinates.
    pub set_texture_name: Site,
    /// `texture_utility::getTextureSize(const std::string&, bool cache)`: loads a texture MyGUI does not have yet.
    pub texture_size: Site,
}

impl PieceLayerSites {
    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> [(&'static str, &Site); 7] {
        [
            ("tile pick delegate", &self.pick_delegate),
            ("tile pick", &self.pick),
            ("item box redraw", &self.redraw),
            ("button cast", &self.button_cast),
            ("button set state selected", &self.set_state_selected),
            ("skin set texture name", &self.set_texture_name),
            ("texture size", &self.texture_size),
        ]
    }
}

/// The customization descriptions' load, which fills the titles the character menu labels its items with, and the
/// string functions it sets a title with.
#[derive(Debug, PartialEq, Eq)]
pub struct PieceNameSites {
    /// The load's four calls, two in the descriptions' constructor and two in their reload. Retargeted so the
    /// pieces get their titles after the game's items.
    pub load_calls: [Site; 4],
    /// The load `(descriptions, const std::string* path)`.
    pub load: Site,
    /// `map<uuid, Description>::try_emplace(map, pair<Node*, bool>* out, const uuid* key)`.
    pub insert: Site,
    /// `std::string`'s copy constructor `(string* to, const string* from)`.
    pub copy: Site,
    /// `std::string`'s move assignment `(string* to, string* from)`.
    pub assign: Site,
    /// `std::string`'s destructor `(string*)`.
    pub destroy: Site,
}

impl PieceNameSites {
    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> [(&'static str, &Site); 9] {
        [
            ("descriptions load call", &self.load_calls[0]),
            ("descriptions second load call", &self.load_calls[1]),
            ("descriptions reload call", &self.load_calls[2]),
            ("descriptions second reload call", &self.load_calls[3]),
            ("descriptions load", &self.load),
            ("description insert", &self.insert),
            ("string copy", &self.copy),
            ("string move assign", &self.assign),
            ("string destroy", &self.destroy),
        ]
    }
}

/// The character part load, which reads a part's rend and its meshes, and the two calls that pass on a path from
/// their own caller. Every other call loads a fixed game file.
#[derive(Debug, PartialEq, Eq)]
pub struct PiecePartSites {
    /// The calls in load-by-path and load-by-id. Retargeted so a skin's load is flagged while it runs.
    pub load_calls: [Site; 2],
    /// The load `(owner, Part** out, const std::string* path, bool)`.
    pub load: Site,
}

impl PiecePartSites {
    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> [(&'static str, &Site); 3] {
        [
            ("character part load call", &self.load_calls[0]),
            ("character part load by id call", &self.load_calls[1]),
            ("character part load", &self.load),
        ]
    }
}

/// Character menu fields read by the tile draw and the pick: the category the grid shows (an `int`) and the
/// customization being edited (laid out as `character`).
pub const MENU_CATEGORY: usize = 0x114;
pub const MENU_CHARACTER: usize = 0x118;
/// The menu's vtable slot through which the pick applies a customization to the preview,
/// `(gui, const Customization*)`.
pub const MENU_APPLY_SLOT: usize = 0x278 / 8;
/// A widget's `SkinItem` base, which `setImageTexture` passes to `_setTextureName`, and the texture name inside it.
pub const WIDGET_SKIN_ITEM: usize = 0x1e0;
pub const SKIN_ITEM_TEXTURE_NAME: usize = 0xa8;

/// The customization's serializer and deserializer, which the character file and every network path go through,
/// and all of their calls (the only rel32 references to them in the exe).
#[derive(Debug, PartialEq, Eq)]
pub struct PieceWireSites {
    /// `bool serialize(const Customization*, BitStream*)`.
    pub serialize: Site,
    /// `bool deserialize(Customization* out, BitStream*)`.
    pub deserialize: Site,
    /// The serializer's calls: the character file's save, the client's join packet, the client's change sent to the
    /// host, and a Player's network serialize (the host's broadcast).
    pub serialize_calls: [Site; 4],
    /// The deserializer's calls: the character file's load, the host's change handler, a Player's network
    /// deserialize, and the host's join handler.
    pub deserialize_calls: [Site; 4],
}

impl PieceWireSites {
    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> [(&'static str, &Site); 10] {
        let [save, join, change, player] = &self.serialize_calls;
        let [load, host_change, player_in, host_join] = &self.deserialize_calls;
        [
            ("character serialize", &self.serialize),
            ("character deserialize", &self.deserialize),
            ("character save serialize call", save),
            ("join packet serialize call", join),
            ("character change serialize call", change),
            ("player serialize call", player),
            ("character load deserialize call", load),
            ("host character change deserialize call", host_change),
            ("player deserialize call", player_in),
            ("host join deserialize call", host_join),
        ]
    }
}

/// Where the game re-dresses live players: the world update's single call of the PlayerManager's tick. The tick
/// writes a player's customization once Steam has checked it and bumps its revision, which makes the player's
/// visual rebuild.
#[derive(Debug, PartialEq, Eq)]
pub struct PieceRedressSites {
    /// `call tick` in the world update. Retargeted so we re-dress a player at the same point the game does.
    pub tick_call: Site,
    /// `void tick(PlayerManager*, int ticks)`. Its body pins the `player` offsets; the lookup by id it calls
    /// (`PLAYER_LOOKUP`) pins the `player_manager` ones.
    pub tick: Site,
}

impl PieceRedressSites {
    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> [(&'static str, &Site); 2] {
        [
            ("player manager tick call", &self.tick_call),
            ("player manager tick", &self.tick),
        ]
    }
}

/// The PlayerManager, as its lookup by id reads it (at 0x812a80 in 1.1.0.915).
pub mod player_manager {
    /// The head of the `unordered_map<int, shared_ptr<Player>>` node list. A node's first word is the next node,
    /// and the list is circular through the head.
    pub const PLAYERS: usize = 0x10;
    /// A node's `Player*`, past the links and the key.
    pub const NODE_PLAYER: usize = 0x18;
}

/// A player, as the tick dresses it.
pub mod player {
    /// Its Steam ID, a `u64`.
    pub const STEAM_ID: usize = 0x58;
    /// Its customization, `character::SIZE` bytes.
    pub const CUSTOMIZATION: usize = 0x84;
    /// Its customization's revision, an `i32` the visual compares with the one it last built.
    pub const REVISION: usize = 0x13c;
}

/// The customization as the serializer reads it: the gender byte, the uuid of each of the nine slots in category
/// order, then one colour word per slot. The game only uses the Face (skin) and Hair colours. The default
/// customization zeroes all `SIZE` bytes.
pub mod character {
    pub const SIZE: usize = 0xb8;
    /// 0 is male, anything else female, as the menu reads it.
    pub const GENDER: usize = 0x0;
    pub const UUIDS: usize = 0x1;
    pub const COLOURS: usize = 0x94;
}

/// An item record, 0xd0 bytes, as the loader fills it and the map keeps it.
pub mod item {
    pub const SIZE: usize = 0xd0;
    pub const UUID: usize = 0x00;
    /// The Steam inventory item, 0 for none.
    pub const STEAM_ITEM: usize = 0x10;
    /// Its category, a `u32`.
    pub const CATEGORY: usize = 0x14;
    pub const NAME: usize = 0x18;
    /// The male rend, which the renderable list picks over the female one by the gender byte. Known only from the
    /// list's code: none of our pieces has a male rend yet.
    pub const MALE: usize = 0x38;
    pub const FEMALE: usize = 0x58;
    pub const PREVIEW: usize = 0x78;
    /// A `shared_ptr` to the preview's renderable, loaded later from `PREVIEW` when null.
    pub const PREVIEW_RENDERABLE: usize = 0x98;
    /// Plain values from here to `SIZE`: the preview's rotation, what the item hides, its rarity.
    pub const VALUES: usize = 0xa8;
    /// `alwaysUnlocked`: anyone can pick the item, Steam inventory or not.
    pub const ALWAYS_UNLOCKED: usize = 0xbb;
}

/// The manager's per-category `vector<Item*>` lists in grid order, each begin, end, capacity.
pub const CATEGORY_LISTS: usize = 0xc8;
pub const CATEGORY_LIST_SIZE: usize = 0x18;
/// A map node's record, after the node's links and its copy of the key.
pub const NODE_RECORD: usize = 0x20;
