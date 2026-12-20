//! Pages of short Hangul lines, printed by Chrome: headings, one-line paragraphs, list items.
//!
//! The words of such lines are drawn as runs of their own, and every syllable is as wide as the
//! next, so the words of two lines with as many syllables begin at exactly the same places.

use unpdf::model::{Block, ListStyle, Paragraph};

const ALIGNED_WORDS: &str = "tests/fixtures/hangul-aligned-words.pdf";
const LIST_MARKERS: &str = "tests/fixtures/hangul-list-markers.pdf";

#[test]
fn words_that_line_up_from_line_to_line_are_not_a_table() {
    let markdown = unpdf::to_markdown(ALIGNED_WORDS).unwrap();
    assert_eq!(
        markdown.trim_end(),
        "# 정원 관리 안내\n\n\
         ## 제1장 준비\n\n\
         이 안내는 봄부터 가을까지 정원에서 할 일을 정리한다.\n\n\
         ## 제2장 물주기\n\n\
         ### 여름 물주기 때\n\n\
         날씨가 더워져 마르면은 아침에 물을 준다.\n\n\
         ### 기록\n\n\
         물주기 끝나면 공책에다 적는다."
    );
}

fn paragraphs(path: &str) -> Vec<Paragraph> {
    let document = unpdf::parse_file(path).unwrap();
    document.pages[0]
        .elements
        .iter()
        .filter_map(|block| match block {
            Block::Paragraph(p) => Some(p.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_list_item_keeps_its_marker_as_printed() {
    let markers: Vec<String> = paragraphs(LIST_MARKERS)
        .iter()
        .filter_map(|p| p.style.list_info.as_ref())
        .map(|info| info.marker_text.clone().unwrap())
        .collect();
    assert_eq!(markers, ["1.", "3)", "①", "-", "•", "*"]);
}

#[test]
fn plain_text_reads_list_items_as_printed() {
    let text = unpdf::parse_file(LIST_MARKERS).unwrap().plain_text();
    let lines: Vec<&str> = text.lines().filter(|l| !l.is_empty()).collect();
    assert_eq!(
        lines[..10],
        [
            "심는 순서",
            "1. 흙을 고른다.",
            "3) 구멍을 판다.",
            "(4) 모종을 넣는다.",
            "가. 물을 준다.",
            "① 이름표를 단다.",
            "- 장갑을 낀다.",
            "• 모자를 쓴다.",
            "※ 비가 오면 미룬다.",
            "* 별표로 시작한다.",
        ]
    );
}

#[test]
fn an_item_number_is_still_read_from_its_marker() {
    let numbers: Vec<u32> = paragraphs(LIST_MARKERS)
        .iter()
        .filter_map(|p| p.style.list_info.as_ref())
        .filter(|info| matches!(info.style, ListStyle::Ordered { .. }))
        .filter_map(|info| info.item_number)
        .collect();
    assert_eq!(numbers, [1, 3]);
}
