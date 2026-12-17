//! Short messages between two players' copies of Retrofit, carried by Steam's own network
//! (`ISteamNetworkingMessages`). Steam vouches for the sender and shows neither player the other's address. The game
//! talks through `SteamNetworkingSockets` instead, so these channels are Retrofit's alone.
//!
//! Steam holds an incoming message until the receiver answers or accepts the sender. No callback reports a new
//! session here, so callers `accept` every player who may be sending.

use std::ffi::{CStr, c_int, c_void};
use std::{ptr, slice};

use retrofit_ugc::item::RESULT_OK;

use super::{InterfaceFn, RELEASE_THREAD_MEMORY, ReleaseFn, loaded, missing, with_interface};
use crate::module;

const MESSAGES: &CStr = c"SteamAPI_SteamNetworkingMessages_SteamAPI_v002";
const SEND: &CStr = c"SteamAPI_ISteamNetworkingMessages_SendMessageToUser";
const RECEIVE: &CStr = c"SteamAPI_ISteamNetworkingMessages_ReceiveMessagesOnChannel";
const ACCEPT: &CStr = c"SteamAPI_ISteamNetworkingMessages_AcceptSessionWithUser";
const CLOSE: &CStr = c"SteamAPI_ISteamNetworkingMessages_CloseChannelWithUser";
const RELEASE_MESSAGE: &CStr = c"SteamAPI_SteamNetworkingMessage_t_Release";
/// The Steam channel a message travels on. Each feature has its own, so one never receives another's messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    /// The skins of a look (`hooks::outfit::pieces::share`).
    Skins,
    /// The host's settings, sent to the players who joined (`hooks::physics_level::from_host`).
    HostSettings,
}

impl Channel {
    const fn number(self) -> c_int {
        match self {
            // "RF".
            Self::Skins => 0x5246,
            // "RH".
            Self::HostSettings => 0x5248,
        }
    }
}
/// `k_nSteamNetworkingSend_Reliable` and `_AutoRestartBrokenSession`.
const SEND_FLAGS: c_int = 8 | 32;
/// `k_ESteamNetworkingIdentityType_SteamID`.
const STEAM_ID: c_int = 16;
/// How many messages one `receive` asks Steam for.
const AT_ONCE: usize = 16;

/// `SteamNetworkingIdentity`.
#[repr(C, packed)]
#[derive(Clone, Copy)]
struct Identity {
    kind: c_int,
    size: c_int,
    steam_id: u64,
    rest: [u8; 120],
}

/// The head of `SteamNetworkingMessage_t`, up to and including the sender.
#[repr(C)]
struct Message {
    data: *const u8,
    size: c_int,
    connection: u32,
    sender: Identity,
}

const _: () = assert!(size_of::<Identity>() == 136 && std::mem::offset_of!(Message, sender) == 16);

type SendFn = unsafe extern "C" fn(
    messages: *mut c_void,
    to: *const Identity,
    data: *const u8,
    size: u32,
    flags: c_int,
    channel: c_int,
) -> c_int;
type ReceiveFn = unsafe extern "C" fn(
    messages: *mut c_void,
    channel: c_int,
    out: *mut *mut Message,
    most: c_int,
) -> c_int;
type SessionFn = unsafe extern "C" fn(messages: *mut c_void, with: *const Identity) -> bool;
type ChannelFn =
    unsafe extern "C" fn(messages: *mut c_void, with: *const Identity, channel: c_int) -> bool;
type ReleaseMessageFn = unsafe extern "C" fn(message: *mut Message);

/// The messaging exports of the game's steam_api64.dll, bound to one channel.
pub struct Messages {
    channel: Channel,
    interface: InterfaceFn,
    send: SendFn,
    receive: ReceiveFn,
    accept: SessionFn,
    close: ChannelFn,
    release_message: ReleaseMessageFn,
    release: ReleaseFn,
}

/// A message and the Steam ID it came from.
pub type Received = (u64, Vec<u8>);

impl Messages {
    pub fn find(channel: Channel) -> Result<Self, String> {
        let dll = loaded()?;
        // SAFETY: each type is that export's signature in Steamworks' steam_api_flat.h (SDK 1.53, whose messages
        // interface is version 002).
        unsafe {
            Ok(Self {
                channel,
                interface: module::export::<InterfaceFn>(dll, MESSAGES).map_err(missing)?,
                send: module::export::<SendFn>(dll, SEND).map_err(missing)?,
                receive: module::export::<ReceiveFn>(dll, RECEIVE).map_err(missing)?,
                accept: module::export::<SessionFn>(dll, ACCEPT).map_err(missing)?,
                close: module::export::<ChannelFn>(dll, CLOSE).map_err(missing)?,
                release_message: module::export::<ReleaseMessageFn>(dll, RELEASE_MESSAGE)
                    .map_err(missing)?,
                release: module::export::<ReleaseFn>(dll, RELEASE_THREAD_MEMORY)
                    .map_err(missing)?,
            })
        }
    }

    /// Accepts messages from `player`, pending or still to come. Steam keeps one session per player, so this covers
    /// every channel.
    pub fn accept(&self, player: u64) {
        self.with_interface(|messages| {
            // SAFETY: the live interface; the identity is only read during the call. Returns false when the player
            // has sent nothing.
            unsafe { (self.accept)(messages, &Identity::of(player)) }
        });
    }

    /// Drops what `player` has sent on this channel. The session ends only once every channel with the player is
    /// closed, so other channels carry on.
    pub fn close(&self, player: u64) {
        self.with_interface(|messages| {
            // SAFETY: as in `accept`; returns false when there is no session.
            unsafe { (self.close)(messages, &Identity::of(player), self.channel.number()) }
        });
    }

    /// Sends `message` to `player`; returns whether Steam accepted it.
    pub fn send(&self, player: u64, message: &[u8]) -> bool {
        let Ok(size) = u32::try_from(message.len()) else {
            return false;
        };
        let result = self.with_interface(|messages| {
            // SAFETY: the live interface; the identity and the `size` bytes are copied during the call.
            unsafe {
                let to = Identity::of(player);
                (self.send)(
                    messages,
                    &to,
                    message.as_ptr(),
                    size,
                    SEND_FLAGS,
                    self.channel.number(),
                )
            }
        });
        result == Some(RESULT_OK as c_int)
    }

    /// Takes up to `AT_ONCE` waiting messages, each cut to `most_bytes`. Empty when nothing is waiting.
    pub fn receive(&self, most_bytes: usize) -> Vec<Received> {
        let received = self.with_interface(|messages| {
            let mut out = [ptr::null_mut::<Message>(); AT_ONCE];
            // SAFETY: the live interface; it writes at most `AT_ONCE` pointers.
            let count = unsafe {
                (self.receive)(
                    messages,
                    self.channel.number(),
                    out.as_mut_ptr(),
                    AT_ONCE as c_int,
                )
            };
            let count = usize::try_from(count).unwrap_or_default();
            let came = out.iter().take(count).filter(|message| !message.is_null());
            came.map(|&message| {
                // SAFETY: a message Steam just handed over; it is read first and released last.
                unsafe {
                    let received = read(&*message, most_bytes);
                    (self.release_message)(message);
                    received
                }
            })
            .collect()
        });
        received.unwrap_or_default()
    }

    fn with_interface<T>(&self, call: impl FnOnce(*mut c_void) -> T) -> Option<T> {
        // SAFETY: both pointers are steam_api64.dll's own exports, resolved in `find`.
        unsafe { with_interface(self.interface, self.release, call) }
    }
}

impl Identity {
    fn of(steam_id: u64) -> Self {
        Self {
            kind: STEAM_ID,
            size: size_of::<u64>() as c_int,
            steam_id,
            rest: [0; 120],
        }
    }
}

// Copies at most `most_bytes` of the message. A sender that is not a Steam user comes back as 0, which is no
// player's id.
//
// # Safety
// `message.data` points to at least `message.size` readable bytes.
unsafe fn read(message: &Message, most_bytes: usize) -> Received {
    let Identity { kind, steam_id, .. } = message.sender;
    let from = if kind == STEAM_ID { steam_id } else { 0 };
    let size = usize::try_from(message.size).unwrap_or_default();
    if message.data.is_null() || size == 0 {
        return (from, Vec::new());
    }
    // SAFETY: the caller's contract, and the length never exceeds the message's size.
    let data = unsafe { slice::from_raw_parts(message.data, size.min(most_bytes)) };
    (from, data.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(data: &[u8], size: c_int, kind: c_int) -> Received {
        let sender = Identity {
            kind,
            ..Identity::of(7)
        };
        let message = Message {
            data: data.as_ptr(),
            size,
            connection: 0,
            sender,
        };
        // SAFETY: every test's size is within its data, or not positive.
        unsafe { read(&message, 4) }
    }

    #[test]
    fn a_message_is_read_with_its_sender_and_cut_to_the_most() {
        assert_eq!(message(b"abc", 3, STEAM_ID), (7, b"abc".to_vec()));
        assert_eq!(message(b"abcdef", 6, STEAM_ID), (7, b"abcd".to_vec()));
        assert_eq!(message(b"abc", 3, 1), (0, b"abc".to_vec()));
        assert_eq!(message(b"abc", 0, STEAM_ID), (7, Vec::new()));
        assert_eq!(message(b"abc", -1, STEAM_ID), (7, Vec::new()));
    }
}
