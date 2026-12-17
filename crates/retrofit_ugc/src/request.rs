//! Asynchronous requests about a single item: reading the player's vote, casting a new one, unsubscribing. Each is
//! polled once a frame and fails if Steam has not answered within [`ANSWER_WAIT_MS`].
//!
//! Steam deletes an unsubscribed item's files only after the game quits.

use crate::steam::{Call, Outcome, Polled, Steam, Vote};

pub const ANSWER_WAIT_MS: u64 = 30_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    GetVote,
    SetVote { up: bool },
    Unsubscribe,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Vote(Vote),
    /// A new vote or an unsubscribe went through.
    Done,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Request {
    pub item: u64,
    pub kind: Kind,
    call: Call,
    since_ms: u64,
}

impl Request {
    /// Sends `kind` about `item` at `now_ms`, or returns why Steam refused it.
    pub fn send(
        steam: &mut impl Steam,
        item: u64,
        kind: Kind,
        now_ms: u64,
    ) -> Result<Self, String> {
        let call = match kind {
            Kind::GetVote => steam.get_vote(item),
            Kind::SetVote { up } => steam.set_vote(item, up),
            Kind::Unsubscribe => steam.unsubscribe(item),
        };
        let call = call.ok_or_else(|| format!("Steam refused the request about item {item}"))?;
        Ok(Self {
            item,
            kind,
            call,
            since_ms: now_ms,
        })
    }

    /// Checks once whether Steam has answered.
    pub fn poll(&self, steam: &mut impl Steam, now_ms: u64) -> Polled<Answer> {
        let polled = match self.kind {
            Kind::GetVote => steam.poll_vote(self.call).map(Answer::Vote),
            Kind::SetVote { .. } => steam
                .poll_outcome(self.call, Outcome::SetVote)
                .map(|()| Answer::Done),
            Kind::Unsubscribe => steam
                .poll_outcome(self.call, Outcome::Unsubscribe)
                .map(|()| Answer::Done),
        };
        match polled {
            Polled::Pending if now_ms.saturating_sub(self.since_ms) >= ANSWER_WAIT_MS => {
                Polled::Failed(format!(
                    "no answer about item {} in {} s",
                    self.item,
                    ANSWER_WAIT_MS / 1000
                ))
            }
            other => other,
        }
    }
}

#[cfg(test)]
mod tests;
