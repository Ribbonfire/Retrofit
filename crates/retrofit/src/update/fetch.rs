//! The HTTP feed. It is opened only when a check is due, so it is never touched while auto-update is off.

use std::time::{Duration, Instant};

use super::check::Feed;
use crate::http::url::Url;
use crate::http::{FetchError, Get, Session};

const STEP_TIME: Duration = Duration::from_secs(15);

/// The feed at `base`, asked over one HTTP session.
pub struct HttpFeed {
    session: Session,
    base: Url,
    deadline: Instant,
}

impl HttpFeed {
    /// Opens a feed that starts no request after `deadline`.
    pub fn open(base: Url, deadline: Instant) -> Result<Self, String> {
        Ok(Self {
            session: Session::open(STEP_TIME)?,
            base,
            deadline,
        })
    }
}

impl Feed for HttpFeed {
    fn get(&mut self, name: &str, most: u64) -> Result<Vec<u8>, FetchError> {
        self.session.get(&Get {
            folder: &self.base,
            name,
            most,
            redirects: true,
            deadline: self.deadline,
        })
    }
}
