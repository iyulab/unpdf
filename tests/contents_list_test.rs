//! A contents list without leaders: each title and its page number are one line, however few
//! there are and however wide the room between them.

mod common;

/// The Markdown of a page with `lines` of runs, each `(x, y, text)`, in Helvetica at 11 points.
fn markdown(runs: &[(f32, f32, &str)]) -> String {
    let content: String = runs
        .iter()
        .map(|(x, y, text)| format!("BT /F1 11 Tf {x} {y} Td ({text}) Tj ET\n"))
        .collect();
    let pdf = common::page_pdf("", "/MediaBox[0 0 595 842]", content.as_bytes());
    let doc = unpdf::parse_bytes(&pdf).unwrap();
    unpdf::render::to_markdown(&doc, &unpdf::RenderOptions::default()).unwrap()
}

/// A list of `entries` from the top of the page, its numbers at `edge`.
fn contents(entries: &[(&str, &str)], pitch: f32, edge: f32) -> String {
    let mut runs = Vec::new();
    for (i, (title, number)) in entries.iter().enumerate() {
        let y = 700.0 - pitch * i as f32;
        runs.push((60.0, y, *title));
        // Helvetica's advances at 11 points.
        let width: f32 = number
            .chars()
            .map(|c| match c {
                'i' => 2.44,
                'v' => 5.5,
                _ => 6.12,
            })
            .sum();
        runs.push((edge - width, y, *number));
    }
    markdown(&runs)
}

/// Two entries can pass for a table of two rows, which keeps them apart just as well.
fn assert_an_entry_a_line(md: &str, entries: &[(&str, &str)]) {
    let is_table = entries.len() == 2 && md.contains('|');
    for (title, number) in entries {
        let entry = format!("{title} {number}");
        assert!(
            md.lines().any(|line| {
                let words = line.split_whitespace().filter(|w| !is_table || *w != "|");
                words.collect::<Vec<_>>().join(" ") == entry
            }),
            "{entry}\n---\n{md}"
        );
    }
}

const ENTRIES: [(&str, &str); 6] = [
    ("Introduction", "3"),
    ("Model architecture, data and training", "4"),
    ("Capabilities", "9"),
    ("Safety", "12"),
    ("Evaluation on public benchmarks", "15"),
    ("Limitations", "21"),
];

#[test]
fn every_entry_has_its_number() {
    for count in [2, 3, 6] {
        for pitch in [14.0, 22.0] {
            for edge in [320.0, 535.0] {
                let entries = &ENTRIES[..count];
                assert_an_entry_a_line(&contents(entries, pitch, edge), entries);
            }
        }
    }
}

#[test]
fn the_pages_before_the_first_come_before_it() {
    let entries = [
        ("Foreword", "v"),
        ("About the authors", "viii"),
        ("Introduction", "1"),
        ("Methods", "2"),
    ];
    assert_an_entry_a_line(&contents(&entries, 14.0, 535.0), &entries);
}

#[test]
fn a_section_to_a_page_is_still_a_list() {
    let entries = [
        ("Types of statistical variables", "3"),
        ("Descriptive statistics", "4"),
        ("Missing data", "5"),
        ("Normality", "6"),
        ("Self-test", "7"),
    ];
    assert_an_entry_a_line(&contents(&entries, 14.0, 535.0), &entries);
}

/// The numbers down the margin of a manuscript count its lines: the sentence goes on.
#[test]
fn numbered_lines_are_a_paragraph() {
    let lines = [
        "The imaging data were averaged across all three of the",
        "subjects, and the integrity of the data required that",
        "each of them was at rest for the length of a session of",
        "the scan while the pressure of the blood was recorded.",
    ];
    let mut runs = Vec::new();
    let numbers = ["450", "451", "452", "453"];
    for (i, (line, number)) in lines.iter().zip(numbers).enumerate() {
        let y = 700.0 - 14.0 * i as f32;
        runs.push((60.0, y, *line));
        runs.push((380.0, y, number));
    }
    let md = markdown(&runs);
    assert!(md.trim().lines().count() == 1, "{md}");
}
