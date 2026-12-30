//! The characters a hyphen is written with.
//!
//! What a font calls its hyphen reaches the text as one of three characters: `-` (U+002D), the
//! hyphen proper (U+2010) or the non-breaking hyphen (U+2011). They look the same and producers
//! choose among them freely -- a word broken at a line's end may show any of the three -- so
//! what holds of one holds of all.

/// The hyphens.
pub(crate) const HYPHENS: [char; 3] = ['-', '\u{2010}', '\u{2011}'];

/// The hyphens and the en and em dashes: what is set beside a number or before a list item.
pub(crate) const DASHES: [char; 5] = ['-', '\u{2010}', '\u{2011}', '\u{2013}', '\u{2014}'];
