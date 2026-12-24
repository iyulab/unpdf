//! What reading a page holds in memory stays in proportion to the page: a drawing is hundreds of
//! thousands of operators, and holding each several times over is hundreds of megabytes.

mod common;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Counting;

static HELD: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every request goes to `System` unchanged; only the sizes are counted.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let held = HELD.fetch_add(layout.size(), Relaxed) + layout.size();
        MOST.fetch_max(held, Relaxed);
        System.alloc(layout)
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        HELD.fetch_sub(layout.size(), Relaxed);
        System.dealloc(at, layout)
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The most held at once above what was held before `read`, and what it returned.
fn most_held<T>(read: impl FnOnce() -> T) -> (usize, T) {
    let before = HELD.load(Relaxed);
    MOST.store(before, Relaxed);
    let result = read();
    (MOST.load(Relaxed) - before, result)
}

/// The operators of a page are read as they come and none is kept: what reading holds is the
/// page's content and what was found in it. One test, for the count is the process's.
#[test]
fn a_drawing_is_not_held_as_operators() {
    const CURVES: usize = 200_000;
    let mut content = String::from("BT /F1 11 Tf 60 800 Td (Drawing 7) Tj ET 0 0 m\n");
    for i in 0..CURVES {
        let at = i % 500;
        content.push_str(&format!("{at}.25 {at}.5 {at}.75 {at} {at}.5 {at}.25 c\n"));
    }
    content.push_str("S\n");
    let curves = common::page_pdf("", "/MediaBox[0 0 595 842]", content.as_bytes());
    let size = content.len();
    let (most, doc) = most_held(|| unpdf::parse_bytes(&curves).unwrap());
    assert!(doc.plain_text().contains("Drawing 7"));
    // The file read, its content and the copy it grew from.
    assert!(most < size * 5, "{most} bytes for a content of {size}");

    // Hatching: small filled rectangles written as lines, many to a path.
    const SHAPES: usize = 100_000;
    let mut content = String::from("BT /F1 11 Tf 60 800 Td (Drawing 8) Tj ET\n");
    for i in 0..SHAPES {
        let (x, y) = (i % 500, i / 500);
        content.push_str(&format!(
            "{x}.000000 {y}.000000 m {x}.500000 {y}.000000 l {x}.500000 {y}.500000 l {x}.000000 {y}.500000 l h\n"
        ));
        if i % 500 == 499 {
            content.push_str("f*\n");
        }
    }
    let shapes = common::page_pdf("", "/MediaBox[0 0 595 842]", content.as_bytes());
    let size = content.len();
    let (most, doc) = most_held(|| unpdf::parse_bytes(&shapes).unwrap());
    assert!(doc.plain_text().contains("Drawing 8"));
    assert!(most < size * 5, "{most} bytes for a content of {size}");
}
