//! Room for the images being decoded at once.
//!
//! Pages are read side by side, and a large image takes its samples in memory -- tens of
//! megabytes from a stream of a few hundred kilobytes -- until it is written out again. Left to
//! themselves, as many of them are held as there are threads. Small images do not wait: a page of
//! them comes to little.

use std::sync::{Condvar, Mutex, PoisonError};

/// How many bytes of samples may be held at once, in the whole process. An image larger than
/// this is decoded alone.
const ROOM: u64 = 64 << 20;

static IN_USE: Mutex<u64> = Mutex::new(0);
static FREED: Condvar = Condvar::new();

/// The room one image takes, given back when it is dropped.
///
/// Whoever holds it must not take more: the room it waits for could be its own.
pub(super) struct ImageRoom(u64);

/// Take room for `bytes` of samples, waiting until there is some.
pub(super) fn take(bytes: u64) -> ImageRoom {
    let bytes = bytes.min(ROOM);
    let in_use = IN_USE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut in_use = FREED
        .wait_while(in_use, |in_use| *in_use + bytes > ROOM)
        .unwrap_or_else(PoisonError::into_inner);
    *in_use += bytes;
    ImageRoom(bytes)
}

impl Drop for ImageRoom {
    fn drop(&mut self) {
        *IN_USE.lock().unwrap_or_else(PoisonError::into_inner) -= self.0;
        FREED.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    #[test]
    fn no_more_than_the_room_is_held_at_once() {
        let (held, most) = (AtomicU64::new(0), AtomicU64::new(0));
        // Larger than the room together, and one larger than it alone.
        let sizes = [ROOM / 2, ROOM / 2, ROOM / 2, ROOM * 3, 1000, ROOM / 2];
        std::thread::scope(|scope| {
            for size in sizes {
                let (held, most) = (&held, &most);
                scope.spawn(move || {
                    let _room = take(size);
                    let now = held.fetch_add(size.min(ROOM), Ordering::SeqCst) + size.min(ROOM);
                    most.fetch_max(now, Ordering::SeqCst);
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    held.fetch_sub(size.min(ROOM), Ordering::SeqCst);
                });
            }
        });
        assert!(most.load(Ordering::SeqCst) <= ROOM);
    }
}
