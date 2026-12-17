//! The outfit features' places: the customization menu, the pieces, their wire format and the characters in a world.

use super::Places;
use crate::game::build::{
    BackpackNoneSites, GenderToggleSites, PieceIconSites, PieceLayerSites, PieceNameSites,
    PiecePartSites, PieceRedressSites, PieceSites, PieceWireSites,
};
use crate::game::discover::Missing;
use crate::game::discover::reference::{function, place};

impl Places<'_> {
    pub(super) fn backpack_none(&self) -> Result<BackpackNoneSites, Missing> {
        Ok(BackpackNoneSites {
            category_test: self.site(place::EMPTY_ENTRY_TEST)?,
        })
    }

    pub(super) fn gender_toggle(&self) -> Result<GenderToggleSites, Missing> {
        let menu = self.slot(function::CHARACTER_MENU_UPDATE)?;
        Ok(GenderToggleSites {
            menu_update_slot_rva: menu.rva,
            menu_update: self.site(place::CHARACTER_MENU_UPDATE)?,
            group_select: self.site(place::GENDER_GROUP_SELECT)?,
        })
    }

    pub(super) fn pieces(&self) -> Result<PieceSites, Missing> {
        Ok(PieceSites {
            loader_call: self.site(place::ITEM_LOADER_CALL)?,
            loader: self.site(place::ITEM_LOADER)?,
            insert: self.site(place::ITEM_INSERT)?,
            grow: self.site(place::POINTER_VECTOR_GROW)?,
            integrity_call: self.site(place::INTEGRITY_CHECK_CALL)?,
            integrity: self.site(place::ITEM_INTEGRITY)?,
            register_call: self.site(place::CONTENT_REGISTER_CALL)?,
            register: self.site(place::CONTENT_REGISTER)?,
        })
    }

    pub(super) fn piece_icons(&self) -> Result<PieceIconSites, Missing> {
        Ok(PieceIconSites {
            draw_delegate: self.site(place::TILE_DRAW_DELEGATE)?,
            draw: self.site(place::TILE_DRAW)?,
            find_widget: self.site(place::TILE_WIDGET_FIND)?,
            image_box_cast: self.site(place::IMAGE_BOX_CAST)?,
            set_item_name: self.site(place::IMAGE_BOX_SET_ITEM_NAME)?,
            set_image_texture: self.site(place::IMAGE_BOX_SET_TEXTURE)?,
        })
    }

    pub(super) fn piece_layers(&self) -> Result<PieceLayerSites, Missing> {
        Ok(PieceLayerSites {
            pick_delegate: self.site(place::TILE_PICK_DELEGATE)?,
            pick: self.site(place::TILE_PICK)?,
            redraw: self.site(place::ITEM_BOX_REDRAW)?,
            button_cast: self.site(place::BUTTON_CAST)?,
            set_state_selected: self.site(place::BUTTON_SET_STATE_SELECTED)?,
            set_texture_name: self.site(place::SKIN_SET_TEXTURE_NAME)?,
            texture_size: self.site(place::TEXTURE_SIZE)?,
        })
    }

    pub(super) fn piece_names(&self) -> Result<PieceNameSites, Missing> {
        let load = |at| self.call_to(at, function::DESCRIPTIONS_LOAD);
        Ok(PieceNameSites {
            load_calls: [
                load(place::DESCRIPTIONS_LOAD_CALL)?,
                load(place::DESCRIPTIONS_SECOND_LOAD_CALL)?,
                load(place::DESCRIPTIONS_RELOAD_CALL)?,
                load(place::DESCRIPTIONS_SECOND_RELOAD_CALL)?,
            ],
            load: self.site(place::DESCRIPTIONS_LOAD)?,
            insert: self.site(place::DESCRIPTION_INSERT)?,
            copy: self.site(place::STRING_COPY)?,
            assign: self.site(place::STRING_MOVE_ASSIGN)?,
            destroy: self.site(place::STRING_DESTROY)?,
        })
    }

    pub(super) fn piece_parts(&self) -> Result<PiecePartSites, Missing> {
        let load = |at| self.call_to(at, function::CHARACTER_PART_LOAD);
        Ok(PiecePartSites {
            load_calls: [
                load(place::CHARACTER_PART_LOAD_CALL)?,
                load(place::CHARACTER_PART_LOAD_BY_ID_CALL)?,
            ],
            load: self.site(place::CHARACTER_PART_LOAD)?,
        })
    }

    pub(super) fn piece_wire(&self) -> Result<PieceWireSites, Missing> {
        Ok(PieceWireSites {
            serialize_calls: [
                self.call_to(place::CHARACTER_SAVE_CALL, function::CHARACTER_SERIALIZE)?,
                self.call_to(place::JOIN_PACKET_CALL, function::CHARACTER_SERIALIZE)?,
                self.call_to(
                    place::CHARACTER_CHANGE_SEND_CALL,
                    function::CHARACTER_SERIALIZE,
                )?,
                self.call_to(place::PLAYER_SERIALIZE_CALL, function::CHARACTER_SERIALIZE)?,
            ],
            deserialize_calls: [
                self.call_to(place::CHARACTER_LOAD_CALL, function::CHARACTER_DESERIALIZE)?,
                self.call_to(
                    place::HOST_CHARACTER_CHANGE_CALL,
                    function::CHARACTER_DESERIALIZE,
                )?,
                self.call_to(
                    place::PLAYER_DESERIALIZE_CALL,
                    function::CHARACTER_DESERIALIZE,
                )?,
                self.call_to(place::HOST_JOIN_CALL, function::CHARACTER_DESERIALIZE)?,
            ],
            serialize: self.site(place::CHARACTER_SERIALIZE)?,
            deserialize: self.site(place::CHARACTER_DESERIALIZE)?,
        })
    }

    pub(super) fn piece_redress(&self) -> Result<PieceRedressSites, Missing> {
        let sites = PieceRedressSites {
            tick_call: self.call_to(
                place::PLAYER_MANAGER_TICK_CALL,
                function::PLAYER_MANAGER_TICK,
            )?,
            tick: self.site(place::PLAYER_MANAGER_TICK)?,
        };
        // The lookup's digest pins the player list's offsets.
        self.accepted(function::PLAYER_LOOKUP)?;
        Ok(sites)
    }
}
