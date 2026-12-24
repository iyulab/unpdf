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

#[test]
fn a_drawing_is_held_once() {
    const CURVES: usize = 200_000;
    let mut content = String::from("BT /F1 11 Tf 60 800 Td (Drawing 7) Tj ET 0 0 m\n");
    for i in 0..CURVES {
        let at = i % 500;
        content.push_str(&format!("{at}.25 {at}.5 {at}.75 {at} {at}.5 {at}.25 c\n"));
    }
    content.push_str("S\n");
    let pdf = common::page_pdf("", "/MediaBox[0 0 595 842]", content.as_bytes());
    drop(content);

    let before = HELD.load(Relaxed);
    MOST.store(before, Relaxed);
    let doc = unpdf::parse_bytes(&pdf).unwrap();
    let most = MOST.load(Relaxed) - before;
    assert!(doc.plain_text().contains("Drawing 7"));
    // An operator and its six numbers take some 230 bytes, and a growing list twice its length.
    assert!(
        most < CURVES * 400,
        "{} bytes for each operator",
        most / CURVES
    );
}
