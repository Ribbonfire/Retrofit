//! The shape of what discovery carries from the reference build (`reference`): how each function is reached, what
//! its body hashes to, and where each place sits inside its function. Functions are named by their index in
//! `reference::FUNCTIONS`, and a route only names functions before its own.

/// How a function is reached in the loaded exe.
#[derive(Debug)]
pub enum Route {
    /// Slot `slot` of the primary vtable of the class whose decorated RTTI name is `class`.
    RttiSlot { class: &'static str, slot: u32 },
    /// The one .pdata function of the reference's size whose rel32 call at `call_at` reaches `function`.
    SingleCallerOf { function: usize, call_at: u32 },
    /// The target of the rel32 call at `offset` inside `function`.
    CallIn { function: usize, offset: u32 },
    /// The function holding the target of the rel32 jump at `offset` inside `function`.
    JumpIn { function: usize, offset: u32 },
    /// The function whose address the RIP-relative `lea` at `offset` inside `function` loads.
    LeaIn { function: usize, offset: u32 },
    /// Slot `slot` of the vtable without RTTI whose slot `held_at` is the one .rdata qword holding `function`.
    HeldSlot {
        function: usize,
        held_at: u32,
        slot: u32,
    },
    /// The one .pdata function, not a fragment, whose body is the reference's; for a function no other route reaches.
    ByHash,
}

/// A function as the reference build has it. No game code: where to look, and what its masked body hashes to.
#[derive(Debug)]
pub struct Function {
    pub name: &'static str,
    pub route: Route,
    /// It has no .pdata entry (it touches neither the stack nor a callee-saved register).
    pub leaf: bool,
    /// (offset from the root, length) of its own range and each chained fragment, by offset; a leaf's one range runs
    /// to its last `ret` or tail jump.
    pub ranges: &'static [(u32, u32)],
    /// (offset from the root, width) of every rel32 branch target and RIP-relative displacement: what moves when the
    /// code around the function moves, zeroed before hashing.
    pub fields: &'static [(u32, u8)],
    /// Offset from the root of every 4-byte RVA its code adds to the image base (a jump table's entries, and the
    /// displacement of the read that indexes the table): hashed as its distance from the root, so the function may
    /// move whole, while an entry that leads elsewhere changes the digest.
    pub based: &'static [u32],
    /// Offset from the root of every 4-byte RVA of a data table its code adds to the image base: hashed as its
    /// distance from the first of them, so the data may move, while tables that moved apart change the digest.
    pub data: &'static [u32],
    /// FNV-1a 64 over each range's offset and length (two little-endian u32s) and its masked bytes.
    pub digest: u64,
}

/// A place the hooks work at: `offset` bytes into `function`, and the `len` bytes they copy or patch there (0 for a
/// place used only as an address).
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub function: usize,
    pub offset: u32,
    pub len: u32,
}

/// The game's tick counters, read by RIP-relative instructions inside `function`: each read is (its offset in the
/// function, the displacement's offset in the instruction, the instruction's length).
#[derive(Debug)]
pub struct TickReads {
    pub function: usize,
    pub reads: &'static [(u32, u8, u8)],
}
