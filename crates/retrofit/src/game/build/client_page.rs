//! Where a joining client gets the Gameplay page. The pause menu builds its options "in a game" only where the game's
//! server object exists, and only the host has one, so a client's options have no Gameplay page. Without that object
//! the page's build also skips everything but the Multiplayer row. Both checks read the same pointer.

use super::Site;

#[derive(Debug, PartialEq, Eq)]
pub struct ClientPageSites {
    /// `cmp [rip + server], rax` in the pause menu's maker: "in a game" is whether the server object exists.
    pub in_game_check: Site,
    /// `call make_options(menu, _, &parent, &in_game)`: the pause menu's options, made with that flag.
    pub options_call: Site,
    /// `cmp [rip + server], rdi` at the start of the Gameplay page's build: without the object it builds the
    /// Multiplayer row alone.
    pub server_check: Site,
    /// `call stack_add` for the Multiplayer row's slot, where both of the build's ways meet.
    pub multiplayer_slot_call: Site,
    /// `Widget::setEnabled(this, bool)`: the rows the host sets take the game's disabled look. Without it they are
    /// closed all the same, in the enabled look.
    pub set_enabled: Option<Site>,
}

impl ClientPageSites {
    /// The game's pointer to its server object, which both checks read. None when either is not such a compare, or
    /// the two read different places.
    pub fn server_rva(&self) -> Option<u32> {
        let pointer = self.in_game_check.qword_compare_target()?;
        (self.server_check.qword_compare_target() == Some(pointer)).then_some(pointer)
    }

    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> Vec<(&'static str, &Site)> {
        let mut sites = vec![
            ("in-game options check", &self.in_game_check),
            ("in-game options call", &self.options_call),
            ("gameplay page server check", &self.server_check),
            ("multiplayer slot call", &self.multiplayer_slot_call),
        ];
        sites.extend(
            self.set_enabled
                .as_ref()
                .map(|site| ("widget set enabled", site)),
        );
        sites
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::stored_exe::stored;

    fn sites(in_game: &[u8], server: &[u8]) -> ClientPageSites {
        let site = |rva: u32, bytes: &[u8]| Site {
            rva,
            bytes: bytes.to_vec(),
        };
        ClientPageSites {
            in_game_check: site(0x1000, in_game),
            options_call: site(0, &[]),
            server_check: site(0x2000, server),
            multiplayer_slot_call: site(0, &[]),
            set_enabled: None,
        }
    }

    #[test]
    fn the_server_pointer_is_the_one_both_checks_read() {
        // cmp [rip + 0x0ff9], rax at 0x1000 and cmp [rip - 7], rdi at 0x2000: both 0x2000.
        let both = sites(
            &[0x48, 0x39, 0x05, 0xf9, 0x0f, 0, 0],
            &[0x48, 0x39, 0x3d, 0xf9, 0xff, 0xff, 0xff],
        );
        assert_eq!(both.server_rva(), Some(0x2000));
        let apart = sites(
            &[0x48, 0x39, 0x05, 0xf9, 0x0f, 0, 0],
            &[0x48, 0x39, 0x3d, 0xfa, 0xff, 0xff, 0xff],
        );
        assert_eq!(apart.server_rva(), None, "two places");
        let other = sites(
            &[0x48, 0x8b, 0x05, 0xf9, 0x0f, 0, 0],
            &[0x48, 0x39, 0x3d, 0xf9, 0xff, 0xff, 0xff],
        );
        assert_eq!(other.server_rva(), None, "a mov, no compare");
        // cmp [rip + 0x0ff9], r8 (REX.WR) reads the same place.
        let wide = sites(
            &[0x4c, 0x39, 0x05, 0xf9, 0x0f, 0, 0],
            &[0x48, 0x39, 0x3d, 0xf9, 0xff, 0xff, 0xff],
        );
        assert_eq!(wide.server_rva(), Some(0x2000), "r8");
    }

    #[test]
    #[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
    fn the_checks_read_one_pointer_and_the_slot_call_is_the_pages_stack_add() {
        for exe in stored() {
            let client = exe.client_page();
            let version = exe.version;
            assert!(client.server_rva().is_some(), "{version}");
            assert_eq!(
                client.multiplayer_slot_call.call_target(),
                Some(exe.page_rows().functions.stack_add.rva),
                "{version}"
            );
        }
    }
}
