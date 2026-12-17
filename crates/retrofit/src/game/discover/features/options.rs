//! The options pages' places: their rows, a joining client's Gameplay page, the On/Off row and the readout's dropdown.

use super::Places;
use crate::game::build::{
    ClientPageSites, FittedPageSites, OnOffRowSites, PageRowSites, ReadoutRowSites,
    RowFunctionSites,
};
use crate::game::discover::Missing;
use crate::game::discover::reference::{function, place};

impl Places<'_> {
    pub(super) fn page_rows(&self) -> Result<PageRowSites, Missing> {
        Ok(PageRowSites {
            physics_row_push: self.site(place::PHYSICS_ROW_PUSH)?,
            rows_address: self.site(place::ROWS_ADDRESS)?,
            slot_address: self.site(place::SLOT_ADDRESS)?,
            functions: self.row_functions()?,
        })
    }

    pub(super) fn display_page(&self) -> Result<FittedPageSites, Missing> {
        Ok(FittedPageSites {
            fit_call: self.call_to(place::DISPLAY_FIT_CALL, function::PAGE_FIT)?,
            rows_address: self.site(place::DISPLAY_ROWS_ADDRESS)?,
            slot_address: self.site(place::DISPLAY_SLOT_ADDRESS)?,
            fit: self.site(place::PAGE_FIT)?,
            functions: self.row_functions()?,
        })
    }

    pub(super) fn client_page(&self) -> Result<ClientPageSites, Missing> {
        Ok(ClientPageSites {
            in_game_check: self.site(place::IN_GAME_CHECK)?,
            options_call: self.call_to(place::IN_GAME_OPTIONS_CALL, function::OPTIONS_MAKE)?,
            server_check: self.site(place::SERVER_CHECK)?,
            multiplayer_slot_call: self.site(place::MULTIPLAYER_SLOT_CALL)?,
            set_enabled: self.site(place::WIDGET_SET_ENABLED).ok(),
        })
    }

    fn row_functions(&self) -> Result<RowFunctionSites, Missing> {
        Ok(RowFunctionSites {
            push: self.site(place::ROW_PUSH)?,
            stack_add: self.site(place::STACK_ADD)?,
            release: self.site(place::ROW_RELEASE)?,
            alloc: self.site(place::GAME_ALLOC)?,
        })
    }

    pub(super) fn on_off_row(&self) -> Result<OnOffRowSites, Missing> {
        let on_off = self.slot(function::ON_OFF_REFRESH)?;
        Ok(OnOffRowSites {
            row_size: self.site(place::ROW_SIZE)?,
            constructor: self.site(place::ON_OFF_CONSTRUCTOR)?,
            callback_storage: self.site(place::CALLBACK_STORAGE)?,
            callback_pointer: self.site(place::CALLBACK_POINTER)?,
            maker: self.site(place::ON_OFF_MAKER)?,
            refresh: self.site(place::ON_OFF_REFRESH)?,
            set_look: self.site(place::ON_OFF_SET_LOOK)?,
            on_off_vtable_rva: on_off.vtable,
        })
    }

    pub(super) fn readout_row(&self) -> Result<ReadoutRowSites, Missing> {
        // The sizes and offsets the row is built with (`build::readout_row`) are baked into the factory, the
        // destructor, the Holder's clone and the constructor; their digests pin them.
        self.accepted(function::DROPDOWN_FACTORY)?;
        let dropdown = self.slot(function::DROPDOWN_DESTRUCTOR)?;
        let holder = self.slot(function::HOLDER_CLONE)?;
        let sites = ReadoutRowSites {
            constructor: self.site(place::DROPDOWN_CONSTRUCTOR)?,
            maker: self.site(place::DROPDOWN_MAKER)?,
            add_item: self.site(place::DROPDOWN_ADD_ITEM)?,
            select: self.site(place::DROPDOWN_CAPTION_SELECT)?,
            dropdown_vtable_rva: dropdown.vtable,
            holder_vtable_rva: holder.vtable,
        };
        // The click handler calls the row's std::function with the item's value. Retrofit never calls it, but its
        // code defines the contract our callable keeps (who frees the key and the value).
        self.accepted(function::DROPDOWN_ON_SELECT)?;
        Ok(sites)
    }
}
