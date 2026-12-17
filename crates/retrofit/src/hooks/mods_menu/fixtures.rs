//! Fake Workshop data for the panel's tests: made-up subscriptions at a fixed current time.

use std::collections::HashMap;
use std::sync::Arc;

use retrofit_ugc::fake;
use retrofit_ugc::reading::Subscriptions;

use crate::subscriptions::{Listing, Snapshot};

/// The tests' current time, in Unix seconds.
pub const NOW: u32 = 1_765_000_000;

/// Items 1 to `count`, titled "Mod N" and subscribed N minutes ago, so newest first is 1, 2, 3... Only item 1's
/// author (Steam ID 1001) has a name, Kestrel.
pub fn ready(count: u64) -> Snapshot {
    let items = (1..=count)
        .map(|id| {
            let mut item = fake::item(id);
            item.title = format!("Mod {id}");
            item.subscribed = NOW - 60 * id as u32;
            item
        })
        .collect();
    Snapshot {
        listing: Listing::Ready(Arc::new(Subscriptions {
            items,
            unread: 0,
            total: count as u32,
            counted: Some(count as u32),
            listed_ms: 1,
            authors: HashMap::from([(1001, "Kestrel".to_owned())]),
        })),
        ..Snapshot::default()
    }
}

/// `snapshot` with every item titled `title`.
pub fn titled(mut snapshot: Snapshot, title: &str) -> Snapshot {
    if let Listing::Ready(found) = &snapshot.listing {
        let mut found = Subscriptions::clone(found);
        for item in &mut found.items {
            item.title = title.to_owned();
        }
        snapshot.listing = Listing::Ready(Arc::new(found));
    }
    snapshot
}

/// `snapshot` with item N's preview at the URL "preview N", except item 2, which has none.
pub fn previewed(mut snapshot: Snapshot) -> Snapshot {
    if let Listing::Ready(found) = &snapshot.listing {
        let mut found = Subscriptions::clone(found);
        for item in &mut found.items {
            item.preview_url = (item.id != 2).then(|| format!("preview {}", item.id));
        }
        snapshot.listing = Listing::Ready(Arc::new(found));
    }
    snapshot
}

/// A listing that Steam failed to return.
pub fn failed() -> Snapshot {
    Snapshot {
        listing: Listing::Failed("Steam gave no list: timed out".to_owned()),
        ..Snapshot::default()
    }
}
