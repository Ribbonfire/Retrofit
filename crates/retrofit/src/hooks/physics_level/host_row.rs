//! The Keep Advanced row on a joining client's Gameplay page. It shows the host's setting (`from_host`) on a closed
//! On/Off row: the row takes no clicks and shows neither button state until the host's message arrives.

use std::path::Path;
use std::sync::OnceLock;

use super::{from_host, labels};
use crate::hooks::option_rows::Row;
use crate::hooks::option_rows::on_off::{Closed, Feature, RowMaker, Switch};

pub(crate) struct HostLevelRow;

impl Feature for HostLevelRow {
    const SWITCH: Switch = Switch {
        row: Row::HostLevel,
        key: c"RetrofitHostPhysicsLevel",
        label: labels::current,
        is_on: || from_host::host_keeps() == Some(true),
        set: |_| false,
        save: |_: &Path| {},
        closed: Some(Closed {
            known: || from_host::host_keeps().is_some(),
        }),
    };

    fn maker() -> &'static OnceLock<RowMaker> {
        static MAKER: OnceLock<RowMaker> = OnceLock::new();
        &MAKER
    }
}
