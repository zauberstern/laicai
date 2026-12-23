//! A fixed number of pages kept in memory.

use std::collections::HashMap;

use super::tree::Page;

/// Keeps the pages used of late, by the clock rule: a hand goes round, takes
/// the first page nobody has asked for since it last came by, and forgives
/// the others once (Corbató, 1968).
#[derive(Debug)]
pub(crate) struct Cache {
    room: usize,
    slots: Vec<Slot>,
    places: HashMap<(u64, u64), usize>,
    hand: usize,
}

#[derive(Debug)]
struct Slot {
    key: (u64, u64),
    page: Page,
    used: bool,
}

impl Cache {
    /// Room for `room` pages, and for one at the least.
    pub(crate) fn new(room: usize) -> Cache {
        Cache {
            room: room.max(1),
            slots: Vec::new(),
            places: HashMap::new(),
            hand: 0,
        }
    }

    /// A page of a run, if it is here.
    pub(crate) fn get(&mut self, run: u64, at: u64) -> Option<Page> {
        let slot = &mut self.slots[*self.places.get(&(run, at))?];
        slot.used = true;
        Some(slot.page.clone())
    }

    /// Takes a page in, in the place of another if there is no room.
    pub(crate) fn put(&mut self, run: u64, at: u64, page: Page) {
        let key = (run, at);
        let slot = Slot {
            key,
            page,
            used: false,
        };
        if self.slots.len() < self.room {
            self.places.insert(key, self.slots.len());
            self.slots.push(slot);
            return;
        }
        while std::mem::take(&mut self.slots[self.hand].used) {
            self.hand = (self.hand + 1) % self.room;
        }
        self.places.remove(&self.slots[self.hand].key);
        self.places.insert(key, self.hand);
        self.slots[self.hand] = slot;
        self.hand = (self.hand + 1) % self.room;
    }
}
