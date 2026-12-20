//! What an unlock gained, kept until a workstation lock forgets it
//! (OpenSpec change `secrets-unlock-on-request`, "The store is asked again
//! after a workstation lock"): the Windows store's derived key, and the
//! stand-in's open state.
//!
//! An unlock runs with the slot's lock released, since its prompt waits on
//! the person; a workstation lock's `forget` can run meanwhile. Each forget
//! starts a new generation, an unlock takes a [`Ticket`] of the generation
//! it began in, and it keeps what it gained only if no forget came since
//! and its cancel hasn't fired. Otherwise a key that Hello gave just as the
//! workstation locked would outlive the lock.
//!
//! Pure: no clock, no thread, no platform type; the store holds the slot
//! under its own mutex.

use super::StoreError;

/// The key an unlock gained, if any, and how many workstation locks
/// forgot one.
#[derive(Debug)]
pub struct KeySlot<K> {
    key: Option<K>,
    generation: u64,
}

/// The generation an unlock began in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub struct Ticket(u64);

impl<K> KeySlot<K> {
    /// Holding nothing: locked.
    pub const fn empty() -> Self {
        Self { key: None, generation: 0 }
    }

    /// Holding `key`: open (the stand-in's fixture that starts unlocked).
    pub const fn holding(key: K) -> Self {
        Self { key: Some(key), generation: 0 }
    }

    /// The key, while one is held.
    #[cfg_attr(not(any(windows, test)), allow(dead_code, reason = "the Windows store's"))]
    pub fn key(&self) -> Option<&K> {
        self.key.as_ref()
    }

    /// Whether a key is held.
    pub fn is_held(&self) -> bool {
        self.key.is_some()
    }

    /// An unlock begins: `None` while a key is held already (nothing to
    /// unlock), else the ticket it ends with.
    pub fn begin(&self) -> Option<Ticket> {
        match self.key {
            Some(_) => None,
            None => Some(Ticket(self.generation)),
        }
    }

    /// The unlock that took `ticket` gained `key`: kept, unless a forget
    /// came since or the unlock was `cancelled`, when it is dropped and the
    /// unlock counts as dismissed.
    pub fn finish(&mut self, ticket: Ticket, key: K, cancelled: bool) -> Result<(), StoreError> {
        if cancelled || ticket.0 != self.generation {
            return Err(StoreError::Dismissed);
        }
        self.key = Some(key);
        Ok(())
    }

    /// The workstation locked: the key goes, and every unlock under way
    /// keeps nothing.
    pub fn forget(&mut self) {
        self.key = None;
        self.generation = self.generation.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unlock_keeps_its_key_and_a_held_key_needs_no_unlock() {
        let mut slot = KeySlot::empty();
        let ticket = slot.begin().expect("nothing held");
        assert_eq!(slot.finish(ticket, 7, false), Ok(()));
        assert_eq!(slot.key(), Some(&7));
        assert_eq!(slot.begin(), None, "held: nothing to unlock");
        assert!(KeySlot::holding(1).is_held());
    }

    /// B1 of the change's review: a workstation lock's forget that runs
    /// between an unlock's start and its keeping the key wins, so no key
    /// is held after the lock.
    #[test]
    fn a_forget_between_an_unlocks_start_and_its_end_leaves_nothing_held() {
        let mut slot = KeySlot::empty();
        let ticket = slot.begin().expect("nothing held");
        slot.forget();
        assert_eq!(slot.finish(ticket, 7, false), Err(StoreError::Dismissed));
        assert!(!slot.is_held());
        // The next unlock, begun after the lock, keeps its key.
        let ticket = slot.begin().expect("nothing held");
        assert_eq!(slot.finish(ticket, 8, false), Ok(()));
        assert_eq!(slot.key(), Some(&8));
    }

    #[test]
    fn a_cancelled_unlock_keeps_nothing_and_a_forget_drops_a_held_key() {
        let mut slot = KeySlot::empty();
        let ticket = slot.begin().expect("nothing held");
        assert_eq!(slot.finish(ticket, 7, true), Err(StoreError::Dismissed));
        assert!(!slot.is_held());
        let mut slot = KeySlot::holding(1);
        slot.forget();
        assert_eq!(slot.key(), None);
    }
}
