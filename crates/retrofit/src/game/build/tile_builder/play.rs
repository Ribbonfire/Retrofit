//! Play from the Tile Builder.
//!
//! The TileEditor's GUI build fills the same toolbar as the World Builder's, through the same add (`toolbar_add`): its
//! tools, with the clutter tool last. The File menu's Save calls the check first (unsaved assets get a dialog) with a
//! std::function to run once the check passes, and that function runs the save. The save does nothing for an editor
//! without a tile or whose two bytes at `tile_editor::WRITES` are both zero; otherwise it writes a named tile, or opens
//! the Save As window for an unnamed one. The write's result is not passed back; instead the save and Save As take a
//! `then` that runs once a save has written (the check's own `then` passes an empty one), and a named tile's
//! save is deferred to the editor's update (`save_kept`), which runs `then` only after a successful write.

use crate::game::build::Site;

#[derive(Debug, PartialEq, Eq)]
pub struct TilePlaySites {
    /// The GUI build's `call` of the toolbar's add for the clutter tool, the last one. Retargeted so Play comes after
    /// it.
    pub toolbar_last_add_call: Site,
    /// The File menu Save's call of the check. Never called; its body pins where the game keeps the TileEditor.
    pub save_menu_check_call: Site,
    /// `void CheckBeforeSave(TileEditor*, const std::function<void()>* then)`.
    pub save_check: Site,
    /// The `then` the File menu passes to the check. Never called; it is just the save on the TileEditor.
    pub save_then_call: Site,
    /// `void Save(TileEditor*, _, const std::function<void()>* then)`. Its body pins the tile, the two bytes and the
    /// Save As window's owner.
    pub save: Site,
    /// `void ShowSaveAs(Gui*, const std::function<void()>* then)`: the window the save opens for a tile with no name.
    pub save_as: Site,
    /// A tile's path. Never called; its body pins the tile's folder and name.
    pub path: Site,
    /// Where the save defers a named tile's save to the editor's update. Never called; its body pins the byte that
    /// marks a waiting save (`tile_editor::SAVE_KEPT`). `None` when discovery did not find it, in which case a save
    /// that never runs its `then` goes unreported.
    pub save_kept: Option<Site>,
}

impl TilePlaySites {
    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> Vec<(&'static str, &Site)> {
        let mut sites = vec![
            ("tile toolbar last add call", &self.toolbar_last_add_call),
            ("tile save menu check call", &self.save_menu_check_call),
            ("tile save check", &self.save_check),
            ("tile save then call", &self.save_then_call),
            ("tile save", &self.save),
            ("tile save as", &self.save_as),
            ("tile path", &self.path),
        ];
        sites.extend(self.save_kept.as_ref().map(|site| ("tile save kept", site)));
        sites
    }
}
