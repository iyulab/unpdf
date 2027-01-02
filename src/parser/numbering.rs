//! The page numbers of a document's pages beside one another.
//!
//! One page does not always tell a page number from a value: `Total  840` at the head of a page is
//! the last row of a table that began on the page before, or a running head. Its neighbours do:
//! page numbers count on from page to page, at one height.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

/// A number standing where a page number may, the only one on its line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Folio {
    pub value: u64,
    pub place: Place,
}

/// What the page numbers of a document's pages have in common.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Place {
    /// In a margin, this far up the page, as a share of its height.
    Up(f32),
    /// Alone on the page's last line, wherever that is: its middle this far across the page, as a
    /// share of its width. A web page printed with the breaks it asks for ends each page with its
    /// number right under the text.
    LastLine(f32),
}

impl Place {
    fn is_near(self, other: Self) -> bool {
        match (self, other) {
            (Self::Up(a), Self::Up(b)) | (Self::LastLine(a), Self::LastLine(b)) => {
                (a - b).abs() <= LEVEL
            }
            _ => false,
        }
    }
}

/// How many pages before and after a page are asked: a book may number one side of its leaves.
const REACH: u32 = 2;
/// Two numbers this close, as a share of the page, stand at one place.
const LEVEL: f32 = 0.01;

/// The [`Folio`]s of the pages read so far, shared by the pages of a document.
///
/// What a page's folios are depends on the page alone, so that an answer does not depend on which
/// pages were read first.
#[derive(Debug, Default)]
pub(crate) struct Folios(Mutex<HashMap<u32, Arc<[Folio]>>>);

impl Folios {
    pub fn note(&self, page: u32, folios: Vec<Folio>) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(page, folios.into());
    }

    fn noted(&self, page: u32) -> Option<Arc<[Folio]>> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&page)
            .cloned()
    }

    /// Whether on at least `enough` of the pages near `page`, of `pages`, a number stands where
    /// `folio` does that counts on to it. Those not noted yet are read with `read`, as few as the
    /// answer takes.
    pub fn count_on(
        &self,
        folio: Folio,
        page: u32,
        pages: u32,
        enough: usize,
        read: impl Fn(u32) -> Vec<Folio>,
    ) -> bool {
        let counts = |of: u32, folios: &[Folio]| {
            folios.iter().any(|f| {
                f.value.checked_add(page.into()) == folio.value.checked_add(of.into())
                    && f.place.is_near(folio.place)
            })
        };
        let near: Vec<u32> = (1..=REACH)
            .flat_map(|d| [page.checked_sub(d), page.checked_add(d)])
            .flatten()
            .filter(|p| (1..=pages).contains(p))
            .collect();
        let mut found = 0;
        let mut unread = Vec::new();
        for of in near {
            match self.noted(of) {
                Some(folios) => found += usize::from(counts(of, &folios)),
                None => unread.push(of),
            }
        }
        for of in unread {
            if found >= enough {
                break;
            }
            let folios = read(of);
            found += usize::from(counts(of, &folios));
            self.note(of, folios);
        }
        found >= enough
    }

    /// Whether the pages near `page` leave no doubt that `folio` is its page number, for a caller
    /// that would sooner keep a page number than lose a value.
    ///
    /// The last figures of tables that end on page after page stand at one place too, and two of
    /// any five count on by chance. So either three pages in a row count on, or `enough` of the
    /// pages near do and none of them has another number at the same place.
    pub fn count_on_unbroken(
        &self,
        folio: Folio,
        page: u32,
        pages: u32,
        enough: usize,
        read: impl Fn(u32) -> Vec<Folio>,
    ) -> bool {
        /// What a page says: whether its number there counts on, if it has one.
        fn said(folios: &[Folio], of: u32, folio: Folio, page: u32) -> Option<bool> {
            let mut there = folios
                .iter()
                .filter(|f| f.place.is_near(folio.place))
                .map(|f| f.value.checked_add(page.into()) == folio.value.checked_add(of.into()))
                .peekable();
            there.peek()?;
            Some(there.any(|counts| counts))
        }
        let at = |of: Option<u32>| {
            let of = of.filter(|p| (1..=pages).contains(p))?;
            let folios = self.noted(of).unwrap_or_else(|| {
                self.note(of, read(of));
                self.noted(of).unwrap_or_default()
            });
            said(&folios, of, folio, page)
        };
        let counts = |said: Option<bool>| said == Some(true);
        let (before, after) = (at(page.checked_sub(1)), at(page.checked_add(1)));
        if counts(before) && counts(after) {
            return true;
        }
        let (earlier, later) = (at(page.checked_sub(2)), at(page.checked_add(2)));
        if counts(before) && counts(earlier) || counts(after) && counts(later) {
            return true;
        }
        let near = [before, after, earlier, later];
        near.into_iter().filter(|&s| counts(s)).count() >= enough && !near.contains(&Some(false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folio(value: u64, place: f32) -> Folio {
        Folio {
            value,
            place: Place::Up(place),
        }
    }

    /// A number in the margin and one on a last line are not one another's, near as the two shares
    /// may be.
    #[test]
    fn a_number_on_a_last_line_counts_on_to_others_on_theirs() {
        let last = |value| Folio {
            value,
            place: Place::LastLine(0.5),
        };
        let ends = |p: u32| vec![last(u64::from(p) + 40)];
        assert!(Folios::default().count_on(last(43), 3, 9, 2, ends));
        assert!(!Folios::default().count_on(folio(43, 0.5), 3, 9, 1, ends));
    }

    #[test]
    fn a_page_number_counts_on_from_page_to_page_at_one_height() {
        let book = |p: u32| vec![folio(u64::from(p) + 40, 0.05)];
        let ask = |f, page, enough| Folios::default().count_on(f, page, 9, enough, book);
        assert!(ask(folio(43, 0.05), 3, 2));
        assert!(!ask(folio(840, 0.05), 3, 1));
        assert!(!ask(folio(43, 0.95), 3, 1), "at another height");
        assert!(
            ask(folio(41, 0.05), 1, 2),
            "the first page has those after it"
        );
        assert!(!Folios::default().count_on(folio(41, 0.05), 1, 1, 1, book));
        assert!(!ask(folio(u64::MAX, 0.05), 3, 1));
    }

    /// Values at the foot of page after page are no page numbers because two of them count on.
    #[test]
    fn a_broken_count_confirms_no_number_that_is_to_be_kept() {
        let confirmed = |values: &[u64]| -> Vec<bool> {
            let pages = values.len() as u32;
            let read = |p: u32| match values[p as usize - 1] {
                0 => Vec::new(),
                value => vec![folio(value, 0.05)],
            };
            (1..=pages)
                .filter(|&p| values[p as usize - 1] != 0)
                .map(|p| {
                    let folio = folio(values[p as usize - 1], 0.05);
                    Folios::default().count_on_unbroken(folio, p, pages, 1, read)
                })
                .collect()
        };
        for values in [
            [5, 2, 5, 4, 3],
            [3, 9, 2, 5, 4],
            [8, 9, 4, 5, 2],
            [7, 3, 8, 9, 1],
        ] {
            assert_eq!(confirmed(&values), [false; 5], "{values:?}");
        }
        // A book, one numbered on every other page, one whose text starts over, one of two pages.
        assert_eq!(confirmed(&[11, 12, 13, 14, 15]), [true; 5]);
        assert_eq!(confirmed(&[1, 0, 3, 0, 5]), [true; 3]);
        assert_eq!(confirmed(&[8, 9, 10, 1, 2, 3]), [true; 6]);
        assert_eq!(confirmed(&[1, 2]), [true; 2]);
    }

    /// A page noted already is not read again, and none is read once the answer is known.
    #[test]
    fn no_more_pages_are_read_than_the_answer_takes() {
        let folios = Folios::default();
        folios.note(2, vec![folio(12, 0.05)]);
        let read = std::cell::RefCell::new(Vec::new());
        let page = |p: u32| {
            read.borrow_mut().push(p);
            vec![folio(u64::from(p) + 10, 0.05)]
        };
        assert!(folios.count_on(folio(13, 0.05), 3, 9, 1, page));
        assert!(read.borrow().is_empty());
        assert!(folios.count_on(folio(13, 0.05), 3, 9, 2, page));
        assert_eq!(*read.borrow(), [4]);
    }
}
