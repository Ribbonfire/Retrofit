//! The Steamworks SDK 1.53 structs that the Workshop calls in `ugc` fill, as `#[repr(C)]`.
//!
//! Windows builds them under `#pragma pack(8)` (`VALVE_CALLBACK_PACK_LARGE`), which on x64 is natural alignment. Field
//! order and array sizes follow isteamugc.h and isteamremotestorage.h; the sizes and offsets asserted at the bottom are
//! what MSVC x64 gives, so a wrong field fails the build. Steam's `bool` is a `u8` here and `EResult` a `u32`, so any
//! bytes Steam writes are a valid value.

use std::mem::{offset_of, size_of};

const TITLE: usize = 128 + 1;
const DESCRIPTION: usize = 8000;
const TAGS: usize = 1024 + 1;
const FILE_NAME: usize = 260;
const URL: usize = 256;

/// `SteamUGCDetails_t`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct UgcDetails {
    pub id: u64,
    pub result: u32,
    pub file_type: u32,
    pub creator_app: u32,
    pub consumer_app: u32,
    pub title: [u8; TITLE],
    pub description: [u8; DESCRIPTION],
    pub owner: u64,
    pub created: u32,
    pub updated: u32,
    pub added_to_user_list: u32,
    pub visibility: u32,
    pub banned: u8,
    pub accepted_for_use: u8,
    pub tags_truncated: u8,
    pub tags: [u8; TAGS],
    pub file: u64,
    pub preview_file: u64,
    pub file_name: [u8; FILE_NAME],
    pub file_size: i32,
    pub preview_file_size: i32,
    pub url: [u8; URL],
    pub votes_up: u32,
    pub votes_down: u32,
    pub score: f32,
    pub children: u32,
}

/// `SteamUGCQueryCompleted_t`, the answer to `SendQueryUGCRequest`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct QueryCompleted {
    pub handle: u64,
    pub result: u32,
    pub returned: u32,
    pub total_matching: u32,
    pub cached: u8,
    pub next_cursor: [u8; URL],
}

/// `GetUserItemVoteResult_t`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct VoteResult {
    pub item: u64,
    pub result: u32,
    pub voted_up: u8,
    pub voted_down: u8,
    pub vote_skipped: u8,
}

/// `SetUserItemVoteResult_t`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SetVoteResult {
    pub item: u64,
    pub result: u32,
    pub vote_up: u8,
}

/// `RemoteStorageUnsubscribePublishedFileResult_t`. Unlike the others, the result comes before the item.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct UnsubscribeResult {
    pub result: u32,
    pub item: u64,
}

/// A call-result struct and its callback id (`k_iCallback`), which `GetAPICallResult` checks.
pub trait CallResult: Copy {
    const ID: i32;
    fn result(&self) -> u32;
}

impl CallResult for QueryCompleted {
    const ID: i32 = 3401;
    fn result(&self) -> u32 {
        self.result
    }
}

impl CallResult for VoteResult {
    const ID: i32 = 3409;
    fn result(&self) -> u32 {
        self.result
    }
}

impl CallResult for SetVoteResult {
    const ID: i32 = 3408;
    fn result(&self) -> u32 {
        self.result
    }
}

impl CallResult for UnsubscribeResult {
    const ID: i32 = 1315;
    fn result(&self) -> u32 {
        self.result
    }
}

const _: () = {
    assert!(size_of::<UgcDetails>() == 9776);
    assert!(offset_of!(UgcDetails, title) == 24);
    assert!(offset_of!(UgcDetails, description) == 153);
    assert!(offset_of!(UgcDetails, owner) == 8160);
    assert!(offset_of!(UgcDetails, visibility) == 8180);
    assert!(offset_of!(UgcDetails, banned) == 8184);
    assert!(offset_of!(UgcDetails, tags) == 8187);
    assert!(offset_of!(UgcDetails, file) == 9216);
    assert!(offset_of!(UgcDetails, file_name) == 9232);
    assert!(offset_of!(UgcDetails, file_size) == 9492);
    assert!(offset_of!(UgcDetails, url) == 9500);
    assert!(offset_of!(UgcDetails, votes_up) == 9756);
    assert!(offset_of!(UgcDetails, score) == 9764);
    assert!(offset_of!(UgcDetails, children) == 9768);
    assert!(size_of::<QueryCompleted>() == 280);
    assert!(offset_of!(QueryCompleted, cached) == 20);
    assert!(offset_of!(QueryCompleted, next_cursor) == 21);
    assert!(size_of::<VoteResult>() == 16);
    assert!(offset_of!(VoteResult, voted_up) == 12);
    assert!(size_of::<SetVoteResult>() == 16);
    assert!(size_of::<UnsubscribeResult>() == 16);
    assert!(offset_of!(UnsubscribeResult, item) == 8);
};
