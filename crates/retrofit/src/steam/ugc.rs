//! The MODS panel's view of Steam (`retrofit_ugc::steam::Steam`), implemented over the game's steam_api64.dll through
//! the SDK 1.53 flat API, whose interface versions the game's DLL exports.
//!
//! Call it only on the game's thread while the game runs Steam: the game dispatches Steam's callbacks there, and a
//! call result is read with `IsAPICallCompleted` and `GetAPICallResult`, never through a dispatch of Retrofit's own.
//! The exception is one item's facts (`details_query`, `facts`) and metadata (`metadata_query`, `metadata`), which
//! worker threads (`pieces::seen`, `update::behind`) also ask for, each through its own `GameSteam`. Every accessor
//! returns null until the game has started Steam, and every call then behaves as if Steam refused.

use std::ffi::{CStr, CString, c_char, c_void};

use retrofit_ugc::item::{Details, Item, RESULT_OK};
use retrofit_ugc::steam::{Call, Outcome, Page, Polled, Query, Steam, Vote};

use super::structs::{
    CallResult, QueryCompleted, SetVoteResult, UgcDetails, UnsubscribeResult, VoteResult,
};
use super::{loaded, missing};
use windows_sys::Win32::Foundation::HMODULE;

use crate::{log, module};

/// `k_EUserUGCList_Subscribed`.
const LIST_SUBSCRIBED: u32 = 6;
/// `k_EUGCMatchingUGCType_Items`.
const MATCH_ITEMS: u32 = 0;
/// `k_EUserUGCListSortOrder_SubscriptionDateDesc`.
const SORT_SUBSCRIBED_DESC: u32 = 4;
/// `k_EItemStatistic_NumSubscriptions`.
const STAT_SUBSCRIPTIONS: u32 = 0;
/// `k_uAppIdInvalid`. A query names only the consumer app: items made with the Mod Tool carry the tool's app id
/// (588870) as their creator, not the game's.
const APP_INVALID: u32 = 0;
/// `k_UGCQueryHandleInvalid`, `k_uAPICallInvalid`.
const QUERY_INVALID: u64 = u64::MAX;
const CALL_INVALID: u64 = 0;
/// `k_EActivateGameOverlayToWebPageMode_Default`.
const OVERLAY_DEFAULT: u32 = 0;
/// Buffer size for a preview URL, `k_cchPublishedFileURLMax`.
const URL_ROOM: u32 = 256;
/// Buffer size for an item's metadata: `k_cchDeveloperMetadataMax` plus the NUL.
const METADATA_ROOM: u32 = 5000 + 1;
/// Guard bytes after `SteamUGCDetails_t`, filled with a mark. `GetQueryUGCResult` takes no size, so a DLL built
/// against a later SDK with a larger struct writes into them; once the mark changes, no further result is read.
const OVERRUN_ROOM: usize = 64;
const OVERRUN_MARK: u8 = 0xA5;

type Accessor = unsafe extern "C" fn() -> *mut c_void;
type CreateUserQueryFn =
    unsafe extern "C" fn(*mut c_void, u32, u32, u32, u32, u32, u32, u32) -> u64;
type CreateDetailsQueryFn = unsafe extern "C" fn(*mut c_void, *const u64, u32) -> u64;
type SetBoolFn = unsafe extern "C" fn(*mut c_void, u64, bool) -> bool;
type SetAgeFn = unsafe extern "C" fn(*mut c_void, u64, u32) -> bool;
type HandleFn = unsafe extern "C" fn(*mut c_void, u64) -> u64;
type GetResultFn = unsafe extern "C" fn(*mut c_void, u64, u32, *mut UgcDetails) -> bool;
type GetTextFn = unsafe extern "C" fn(*mut c_void, u64, u32, *mut c_char, u32) -> bool;
type GetStatFn = unsafe extern "C" fn(*mut c_void, u64, u32, u32, *mut u64) -> bool;
type ReleaseQueryFn = unsafe extern "C" fn(*mut c_void, u64) -> bool;
type CountFn = unsafe extern "C" fn(*mut c_void) -> u32;
type ItemCallFn = unsafe extern "C" fn(*mut c_void, u64) -> u64;
type SetVoteFn = unsafe extern "C" fn(*mut c_void, u64, bool) -> u64;
type CompletedFn = unsafe extern "C" fn(*mut c_void, u64, *mut bool) -> bool;
type CallResultFn =
    unsafe extern "C" fn(*mut c_void, u64, *mut c_void, i32, i32, *mut bool) -> bool;
type InterfaceBoolFn = unsafe extern "C" fn(*mut c_void) -> bool;
type AppIdFn = unsafe extern "C" fn(*mut c_void) -> u32;
type SteamIdFn = unsafe extern "C" fn(*mut c_void) -> u64;
type RequestUserFn = unsafe extern "C" fn(*mut c_void, u64, bool) -> bool;
type PersonaNameFn = unsafe extern "C" fn(*mut c_void, u64) -> *const c_char;
type OpenPageFn = unsafe extern "C" fn(*mut c_void, *const c_char, u32);

/// The exports the panel uses, resolved once; each signature is from steam_api_flat.h (SDK 1.53).
pub struct GameSteam {
    ugc: Accessor,
    utils: Accessor,
    friends: Accessor,
    user: Accessor,
    create_user_query: CreateUserQueryFn,
    create_details_query: CreateDetailsQueryFn,
    long_description: SetBoolFn,
    return_metadata: SetBoolFn,
    allow_cached: SetAgeFn,
    send: HandleFn,
    get_result: GetResultFn,
    preview_url: GetTextFn,
    metadata: GetTextFn,
    statistic: GetStatFn,
    release: ReleaseQueryFn,
    subscribed_count: CountFn,
    get_vote: ItemCallFn,
    set_vote: SetVoteFn,
    unsubscribe: ItemCallFn,
    completed: CompletedFn,
    call_result: CallResultFn,
    overlay_enabled: InterfaceBoolFn,
    app_id: AppIdFn,
    steam_id: SteamIdFn,
    request_user: RequestUserFn,
    persona_name: PersonaNameFn,
    open_page: OpenPageFn,
    /// Set once a result overran `SteamUGCDetails_t`.
    overrun: bool,
}

/// What Steam reports about one Workshop item before it is downloaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Facts {
    /// Steam's `EResult` for the item: 1 (OK), or the reason it has no details.
    pub result: u32,
    /// The game the item is for.
    pub app: u32,
    /// `EWorkshopFileType`: 0 for an ordinary item.
    pub kind: u32,
    pub banned: bool,
    pub bytes: i32,
}

/// `SteamUGCDetails_t` followed by the guard bytes.
#[repr(C)]
struct GuardedDetails {
    details: UgcDetails,
    room: [u8; OVERRUN_ROOM],
}

impl GameSteam {
    /// Resolves the exports from the game's steam_api64.dll; the error names the first one missing.
    pub fn find() -> Result<Self, String> {
        let dll = loaded()?;
        // SAFETY: each type is that export's signature in steam_api_flat.h of SDK 1.53, whose interface versions
        // (UGC 016, Utils 010, Friends 017, User 021) the names carry; enums pass as u32, `CSteamID` as u64.
        unsafe {
            Ok(Self {
                ugc: Self::export(dll, c"SteamAPI_SteamUGC_v016")?,
                utils: Self::export(dll, c"SteamAPI_SteamUtils_v010")?,
                friends: Self::export(dll, c"SteamAPI_SteamFriends_v017")?,
                user: Self::export(dll, c"SteamAPI_SteamUser_v021")?,
                create_user_query: Self::export(
                    dll,
                    c"SteamAPI_ISteamUGC_CreateQueryUserUGCRequest",
                )?,
                create_details_query: Self::export(
                    dll,
                    c"SteamAPI_ISteamUGC_CreateQueryUGCDetailsRequest",
                )?,
                long_description: Self::export(
                    dll,
                    c"SteamAPI_ISteamUGC_SetReturnLongDescription",
                )?,
                return_metadata: Self::export(dll, c"SteamAPI_ISteamUGC_SetReturnMetadata")?,
                allow_cached: Self::export(dll, c"SteamAPI_ISteamUGC_SetAllowCachedResponse")?,
                send: Self::export(dll, c"SteamAPI_ISteamUGC_SendQueryUGCRequest")?,
                get_result: Self::export(dll, c"SteamAPI_ISteamUGC_GetQueryUGCResult")?,
                preview_url: Self::export(dll, c"SteamAPI_ISteamUGC_GetQueryUGCPreviewURL")?,
                metadata: Self::export(dll, c"SteamAPI_ISteamUGC_GetQueryUGCMetadata")?,
                statistic: Self::export(dll, c"SteamAPI_ISteamUGC_GetQueryUGCStatistic")?,
                release: Self::export(dll, c"SteamAPI_ISteamUGC_ReleaseQueryUGCRequest")?,
                subscribed_count: Self::export(dll, c"SteamAPI_ISteamUGC_GetNumSubscribedItems")?,
                get_vote: Self::export(dll, c"SteamAPI_ISteamUGC_GetUserItemVote")?,
                set_vote: Self::export(dll, c"SteamAPI_ISteamUGC_SetUserItemVote")?,
                unsubscribe: Self::export(dll, c"SteamAPI_ISteamUGC_UnsubscribeItem")?,
                completed: Self::export(dll, c"SteamAPI_ISteamUtils_IsAPICallCompleted")?,
                call_result: Self::export(dll, c"SteamAPI_ISteamUtils_GetAPICallResult")?,
                overlay_enabled: Self::export(dll, c"SteamAPI_ISteamUtils_IsOverlayEnabled")?,
                app_id: Self::export(dll, c"SteamAPI_ISteamUtils_GetAppID")?,
                steam_id: Self::export(dll, c"SteamAPI_ISteamUser_GetSteamID")?,
                request_user: Self::export(dll, c"SteamAPI_ISteamFriends_RequestUserInformation")?,
                persona_name: Self::export(dll, c"SteamAPI_ISteamFriends_GetFriendPersonaName")?,
                open_page: Self::export(
                    dll,
                    c"SteamAPI_ISteamFriends_ActivateGameOverlayToWebPage",
                )?,
                overrun: false,
            })
        }
    }

    // # Safety
    // `F` is the export's signature.
    unsafe fn export<F: Copy>(dll: HMODULE, name: &'static CStr) -> Result<F, String> {
        // SAFETY: the caller's contract.
        unsafe { module::export(dll, name) }.map_err(missing)
    }

    // `None` while the game has not started Steam.
    fn interface(accessor: Accessor) -> Option<*mut c_void> {
        // SAFETY: an accessor takes nothing and returns its interface or null.
        let interface = unsafe { accessor() };
        (!interface.is_null()).then_some(interface)
    }

    // Reads the result struct of `call` once Steam has it.
    fn poll_call<T: CallResult>(&self, call: Call) -> Polled<T> {
        let Some(utils) = Self::interface(self.utils) else {
            return Polled::Failed("Steam gave no utils interface".to_owned());
        };
        let mut failed = false;
        // SAFETY: a live interface, a call id Steam gave, and a bool to write.
        if !unsafe { (self.completed)(utils, call.0, &raw mut failed) } {
            return if failed {
                Polled::Failed("Steam lost the call".to_owned())
            } else {
                Polled::Pending
            };
        }
        let mut answer = std::mem::MaybeUninit::<T>::zeroed();
        let Ok(size) = i32::try_from(size_of::<T>()) else {
            return Polled::Failed("a call result's struct too large to name".to_owned());
        };
        // SAFETY: `answer` has room for `T`, whose size and callback id are passed, so Steam writes at most that.
        let read = unsafe {
            (self.call_result)(
                utils,
                call.0,
                answer.as_mut_ptr().cast(),
                size,
                T::ID,
                &raw mut failed,
            )
        };
        if !read || failed {
            return Polled::Failed("Steam could not give the call's result".to_owned());
        }
        // SAFETY: zeroed, then written by Steam; every field takes any bytes (integers, floats, byte bools).
        let answer = unsafe { answer.assume_init() };
        match answer.result() {
            RESULT_OK => Polled::Done(answer),
            other => Polled::Failed(format!("Steam's result {other}")),
        }
    }

    /// Creates a details query for the single item `item`.
    pub fn details_query(&mut self, item: u64) -> Option<Query> {
        let ugc = Self::interface(self.ugc)?;
        // SAFETY: a live interface and one item id, which Steam copies.
        let query = unsafe { (self.create_details_query)(ugc, &raw const item, 1) };
        (query != QUERY_INVALID).then_some(Query(query))
    }

    /// Like `details_query`, but also returns the item's metadata, fresh from the Workshop rather than Steam's cache.
    pub fn metadata_query(&mut self, item: u64) -> Option<Query> {
        let query = self.details_query(item)?;
        let ugc = Self::interface(self.ugc)?;
        // SAFETY: a live interface and a query Steam just gave, not yet sent.
        if unsafe {
            (self.return_metadata)(ugc, query.0, true) && (self.allow_cached)(ugc, query.0, 0)
        } {
            Some(query)
        } else {
            self.release(query);
            None
        }
    }

    /// The item's metadata from a completed `metadata_query`, or `None` when Steam returns none.
    pub fn metadata(&mut self, query: Query) -> Option<String> {
        let ugc = Self::interface(self.ugc)?;
        let mut text = vec![0_u8; METADATA_ROOM as usize];
        // SAFETY: a live interface, a completed query, and `text` with its size; Steam NUL-terminates within it.
        if !unsafe { (self.metadata)(ugc, query.0, 0, text.as_mut_ptr().cast(), METADATA_ROOM) } {
            return None;
        }
        let end = text.iter().position(|&byte| byte == 0)?;
        String::from_utf8(text[..end].to_vec()).ok()
    }

    /// The item's facts from a completed `details_query`.
    pub fn facts(&mut self, query: Query) -> Option<Facts> {
        let ugc = Self::interface(self.ugc)?;
        let details = self.details(ugc, query, 0)?;
        Some(Facts {
            result: details.result,
            app: details.consumer_app,
            kind: details.file_type,
            banned: details.banned != 0,
            bytes: details.file_size,
        })
    }

    // Result `index` of a completed `query`. Refuses every read once a result has overrun the guard bytes.
    fn details(&mut self, ugc: *mut c_void, query: Query, index: u32) -> Option<UgcDetails> {
        if self.overrun {
            return None;
        }
        let mut guarded = GuardedDetails {
            // SAFETY: every field of `UgcDetails` is an integer, a float or a byte array, so all zeroes is a value.
            details: unsafe { std::mem::MaybeUninit::<UgcDetails>::zeroed().assume_init() },
            room: [OVERRUN_MARK; OVERRUN_ROOM],
        };
        // SAFETY: a live interface, a completed query, and room for SDK 1.53's struct plus guard bytes that catch a
        // larger one.
        let read = unsafe { (self.get_result)(ugc, query.0, index, &raw mut guarded.details) };
        if guarded.room != [OVERRUN_MARK; OVERRUN_ROOM] {
            self.overrun = true;
            log::line(
                "workshop: steam_api64.dll wrote past SDK 1.53's SteamUGCDetails_t, so no result is read",
            );
            return None;
        }
        read.then_some(guarded.details)
    }

    fn statistic(&self, ugc: *mut c_void, query: Query, index: u32, stat: u32) -> Option<u64> {
        let mut value = 0;
        // SAFETY: a live interface, a completed query, and a u64 to write.
        unsafe { (self.statistic)(ugc, query.0, index, stat, &raw mut value) }.then_some(value)
    }
}

impl Steam for GameSteam {
    fn account(&mut self) -> Option<u32> {
        let user = Self::interface(self.user)?;
        // SAFETY: a live interface; the flat API returns the `CSteamID` as its 64 bits.
        let id = unsafe { (self.steam_id)(user) };
        // The account id is the Steam ID's low 32 bits (`CSteamID::GetAccountID`); 0 is no account.
        let account = u32::try_from(id & u64::from(u32::MAX)).ok()?;
        (account != 0).then_some(account)
    }

    fn subscribed_query(&mut self, account: u32, page: u32) -> Option<Query> {
        let ugc = Self::interface(self.ugc)?;
        let utils = Self::interface(self.utils)?;
        // SAFETY: a live interface.
        let app = unsafe { (self.app_id)(utils) };
        // SAFETY: a live interface and plain values; the game's app as the consumer, no creator app (`APP_INVALID`).
        let query = unsafe {
            (self.create_user_query)(
                ugc,
                account,
                LIST_SUBSCRIBED,
                MATCH_ITEMS,
                SORT_SUBSCRIBED_DESC,
                APP_INVALID,
                app,
                page,
            )
        };
        if query == QUERY_INVALID {
            return None;
        }
        // SAFETY: a query Steam just gave, not yet sent.
        let _ = unsafe { (self.long_description)(ugc, query, true) };
        Some(Query(query))
    }

    fn send(&mut self, query: Query) -> Option<Call> {
        let ugc = Self::interface(self.ugc)?;
        // SAFETY: a live interface and a query Steam gave.
        let call = unsafe { (self.send)(ugc, query.0) };
        (call != CALL_INVALID).then_some(Call(call))
    }

    fn poll_page(&mut self, call: Call) -> Polled<Page> {
        self.poll_call::<QueryCompleted>(call).map(|page| Page {
            returned: page.returned,
            total: page.total_matching,
        })
    }

    fn item(&mut self, query: Query, index: u32) -> Option<Item> {
        let ugc = Self::interface(self.ugc)?;
        let details = self.details(ugc, query, index)?;
        let mut url = [0_u8; URL_ROOM as usize];
        // SAFETY: a live interface, a completed query, and `url` with its size; Steam NUL-terminates within it.
        let has_url =
            unsafe { (self.preview_url)(ugc, query.0, index, url.as_mut_ptr().cast(), URL_ROOM) };
        let raw = Details {
            id: details.id,
            result: details.result,
            title: &details.title,
            description: &details.description,
            owner: details.owner,
            updated: details.updated,
            subscribed: details.added_to_user_list,
            file_size: details.file_size,
            votes_up: details.votes_up,
            votes_down: details.votes_down,
            score: details.score,
        };
        Item::read(
            &raw,
            if has_url { &url } else { &[] },
            self.statistic(ugc, query, index, STAT_SUBSCRIPTIONS),
        )
    }

    fn release(&mut self, query: Query) {
        if let Some(ugc) = Self::interface(self.ugc) {
            // SAFETY: a live interface and a query Steam gave, released once.
            let _ = unsafe { (self.release)(ugc, query.0) };
        }
    }

    fn subscribed_count(&mut self) -> Option<u32> {
        let ugc = Self::interface(self.ugc)?;
        // SAFETY: a live interface; SDK 1.53's `GetNumSubscribedItems` takes nothing else.
        Some(unsafe { (self.subscribed_count)(ugc) })
    }

    fn request_name(&mut self, user: u64) -> bool {
        let Some(friends) = Self::interface(self.friends) else {
            return true;
        };
        // SAFETY: a live interface and a Steam ID; only the name is asked for.
        unsafe { (self.request_user)(friends, user, true) }
    }

    fn name(&mut self, user: u64) -> String {
        let Some(friends) = Self::interface(self.friends) else {
            return String::new();
        };
        // SAFETY: a live interface. Steam returns a NUL-terminated string it owns; the header says never null, but it
        // is checked anyway.
        let name = unsafe { (self.persona_name)(friends, user) };
        if name.is_null() {
            return String::new();
        }
        // SAFETY: a NUL-terminated string that stays valid until Steam's next call, copied at once.
        unsafe { CStr::from_ptr(name) }
            .to_string_lossy()
            .into_owned()
    }

    fn get_vote(&mut self, item: u64) -> Option<Call> {
        let ugc = Self::interface(self.ugc)?;
        // SAFETY: a live interface and an item id.
        let call = unsafe { (self.get_vote)(ugc, item) };
        (call != CALL_INVALID).then_some(Call(call))
    }

    fn poll_vote(&mut self, call: Call) -> Polled<Vote> {
        self.poll_call::<VoteResult>(call).map(|vote| Vote {
            up: vote.voted_up != 0,
            down: vote.voted_down != 0,
        })
    }

    fn set_vote(&mut self, item: u64, up: bool) -> Option<Call> {
        let ugc = Self::interface(self.ugc)?;
        // SAFETY: a live interface and plain values.
        let call = unsafe { (self.set_vote)(ugc, item, up) };
        (call != CALL_INVALID).then_some(Call(call))
    }

    fn unsubscribe(&mut self, item: u64) -> Option<Call> {
        let ugc = Self::interface(self.ugc)?;
        // SAFETY: a live interface and an item id.
        let call = unsafe { (self.unsubscribe)(ugc, item) };
        (call != CALL_INVALID).then_some(Call(call))
    }

    fn poll_outcome(&mut self, call: Call, outcome: Outcome) -> Polled<()> {
        match outcome {
            Outcome::SetVote => self.poll_call::<SetVoteResult>(call).map(|_| ()),
            Outcome::Unsubscribe => self.poll_call::<UnsubscribeResult>(call).map(|_| ()),
        }
    }

    fn overlay_enabled(&mut self) -> bool {
        // SAFETY: a live interface.
        Self::interface(self.utils).is_some_and(|utils| unsafe { (self.overlay_enabled)(utils) })
    }

    fn open_page(&mut self, url: &str) {
        let (Some(friends), Ok(url)) = (Self::interface(self.friends), CString::new(url)) else {
            return;
        };
        // SAFETY: a live interface and a NUL-terminated URL, which Steam copies.
        unsafe { (self.open_page)(friends, url.as_ptr(), OVERLAY_DEFAULT) };
    }
}
