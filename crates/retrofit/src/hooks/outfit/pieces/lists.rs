//! The customization manager's category lists, in the order the menu's grid shows each category. A slot's under mark
//! indexes into them (`under`).

use super::{records, slots, under};

#[derive(Debug, Clone, Copy)]
pub struct Lists {
    manager: *mut u8,
}

impl Lists {
    /// # Safety
    /// `manager` is the customization manager with its items and ours in. It lives for the process, and its lists no
    /// longer change.
    pub unsafe fn new(manager: *mut u8) -> Self {
        Self { manager }
    }

    pub fn manager(&self) -> *mut u8 {
        self.manager
    }

    fn uuids(&self, category: usize) -> impl Iterator<Item = [u8; 16]> {
        let entries = if category < slots::SLOTS {
            // SAFETY: `new`'s contract.
            unsafe { records::category(self.manager, category) }
        } else {
            &[]
        };
        entries.iter().map(|&entry| {
            // SAFETY: every element of a category's list is a live record.
            unsafe { records::uuid(entry) }
        })
    }
}

impl under::Catalogue for Lists {
    fn uuid_at(&self, category: usize, index: usize) -> Option<[u8; 16]> {
        self.uuids(category).nth(index)
    }

    fn index_of(&self, category: usize, uuid: &[u8; 16]) -> Option<usize> {
        self.uuids(category).position(|listed| listed == *uuid)
    }
}
