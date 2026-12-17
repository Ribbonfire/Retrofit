//! `fetch::Workshop` over the game's Steam, used only by the worker thread. Nothing is asked of Steam once no tick
//! looks for skins (`looking`), so the worker is already quiet when the player leaves the world or the game exits.

use std::thread;
use std::time::Duration;

use retrofit_ugc::steam::{Polled, Query, Steam};

use super::fetch::{LOOK_EVERY, Workshop};
use super::looking;
use crate::steam;
use crate::steam::ugc::{Facts, GameSteam};

/// How many times a query is polled before it is given up: 20 s.
const MOST_LOOKS: usize = 80;
const _: () =
    assert!(LOOK_EVERY.as_millis() * MOST_LOOKS as u128 == Duration::from_secs(20).as_millis());

pub struct GameWorkshop(GameSteam);

impl GameWorkshop {
    pub fn find() -> Result<Self, String> {
        GameSteam::find().map(Self)
    }

    fn answer(&mut self, query: Query) -> Result<Facts, String> {
        let call = (self.0.send(query)).ok_or("Steam did not send the query for it")?;
        for _ in 0..MOST_LOOKS {
            self.wait();
            still()?;
            match self.0.poll_page(call) {
                Polled::Pending => {}
                Polled::Failed(why) => return Err(why),
                Polled::Done(_) => {
                    return (self.0.facts(query))
                        .ok_or_else(|| "Steam's answer about it did not read".to_owned());
                }
            }
        }
        Err("Steam did not answer about it in 20 s".to_owned())
    }
}

fn still() -> Result<(), String> {
    if looking() {
        Ok(())
    } else {
        Err("nobody looks for skins now".to_owned())
    }
}

impl Workshop for GameWorkshop {
    fn facts(&mut self, item: u64) -> Result<Facts, String> {
        still()?;
        let query = (self.0.details_query(item)).ok_or("Steam made no query for it")?;
        let facts = self.answer(query);
        self.0.release(query);
        steam::release_thread_memory();
        facts
    }

    fn request(&mut self, item: u64) -> Result<(), String> {
        still()?;
        steam::request_download(item)
    }

    fn state(&mut self, item: u64) -> Result<u32, String> {
        still()?;
        steam::item_state(item)?.ok_or_else(|| "Steam gave no Workshop interface".to_owned())
    }

    fn coming(&mut self, item: u64) -> Result<u64, String> {
        still()?;
        steam::download_bytes(item)
    }

    fn stop_downloads(&mut self) {
        steam::stop_downloads();
    }

    fn wait(&mut self) {
        thread::sleep(LOOK_EVERY);
    }
}
