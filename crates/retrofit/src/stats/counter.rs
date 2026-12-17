//! The counter types the hooks use. Physics threads bump them concurrently, thousands of times a second, so each
//! counter sits on a cache line of its own.

use std::array;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

#[repr(align(64))]
pub struct Counter(AtomicU64);

impl Counter {
    pub const fn new() -> Self {
        Self(AtomicU64::new(0))
    }

    pub fn bump(&self) {
        self.add(1);
    }

    pub fn add(&self, count: u64) {
        self.0.fetch_add(count, Ordering::Relaxed);
    }

    pub fn get(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

/// One counter per kind of thing. Callers index it with literals, so an index past the end is a compile error
/// (`unconditional_panic`) rather than a panic on a physics thread outside `catch_unwind`.
pub struct Kinds<const N: usize>(pub [Counter; N]);

impl<const N: usize> Kinds<N> {
    pub const fn new() -> Self {
        Self([const { Counter::new() }; N])
    }
}

/// A count set whole, not added to.
pub struct Gauge(AtomicU64);

impl Gauge {
    pub const fn new() -> Self {
        Self(AtomicU64::new(0))
    }

    pub fn set(&self, count: u64) {
        self.0.store(count, Ordering::Relaxed);
    }
}

/// The largest non-negative float seen so far, kept as f64 bits; non-negative floats order the same way as their
/// bits.
pub struct Largest(AtomicU64);

impl Largest {
    pub const fn new() -> Self {
        Self(AtomicU64::new(0))
    }

    pub fn show(&self, value: f64) {
        self.0.fetch_max(value.to_bits(), Ordering::Relaxed);
    }
}

/// Reads a `counters!` field into its snapshot.
pub trait Counted {
    type Read;

    fn read(&self) -> Self::Read;
}

impl Counted for Counter {
    type Read = u64;

    fn read(&self) -> u64 {
        self.get()
    }
}

impl<const N: usize> Counted for Kinds<N> {
    type Read = [u64; N];

    fn read(&self) -> [u64; N] {
        array::from_fn(|at| self.0[at].get())
    }
}

impl Counted for Gauge {
    type Read = u64;

    fn read(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

impl Counted for Largest {
    /// The float's bits.
    type Read = u64;

    fn read(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

impl<T: Copy> Counted for OnceLock<T> {
    type Read = Option<T>;

    fn read(&self) -> Option<T> {
        self.get().copied()
    }
}

/// Declares a struct of counters, all zero from `new`, and its snapshot type: the same fields read at one moment.
macro_rules! counters {
    (
        $(#[$about:meta])*
        $Counters:ident, $Snapshot:ident {
            $($(#[$field_about:meta])* $visible:vis $field:ident: $Type:ty,)*
        }
    ) => {
        $(#[$about])*
        pub struct $Counters {
            $($(#[$field_about])* $visible $field: $Type,)*
        }

        impl $Counters {
            pub const fn new() -> Self {
                Self { $($field: <$Type>::new(),)* }
            }

            pub fn snapshot(&self) -> $Snapshot {
                use $crate::stats::counter::Counted;
                $Snapshot { $($field: self.$field.read(),)* }
            }
        }

        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub struct $Snapshot {
            $($field: <$Type as $crate::stats::counter::Counted>::Read,)*
        }
    };
}

pub(super) use counters;
