# unpdf

[![Crates.io](https://img.shields.io/crates/v/unpdf.svg)](https://crates.io/crates/unpdf)
[![PyPI](https://img.shields.io/pypi/v/unpdf-markdown.svg)](https://pypi.org/project/unpdf-markdown/)
[![NuGet](https://img.shields.io/nuget/v/Unpdf.svg)](https://www.nuget.org/packages/Unpdf/)
[![npm](https://img.shields.io/npm/v/@iyulab/unpdf.svg)](https://www.npmjs.com/package/@iyulab/unpdf)
[![Documentation](https://docs.rs/unpdf/badge.svg)](https://docs.rs/unpdf)
[![CI](https://github.com/iyulab/unpdf/actions/workflows/ci.yml/badge.svg)](https://github.com/iyulab/unpdf/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)

A Rust library for extracting content from PDF documents to structured Markdown, plain text, and JSON — pure Rust, with no native PDF engine to install. How fast and how accurate, measured against other engines on public benchmarks: [docs/BENCHMARKS.md](docs/BENCHMARKS.md).

Background article: [Text out of PDF, office and HWP documents, with the structure kept](https://research.iyulab.com/en/technology/document-parsers/) ([한국어](https://research.iyulab.com/technology/document-parsers/)).

## Features

- **Comprehensive PDF support**: PDF 1.0-2.0, including compressed object streams
- **Encrypted PDF support**: RC4, AES-128 and AES-256 (standard security handler revisions 2–6; auto-tries the empty password)
- **Damaged files**: a cross-reference table that cannot be used (a truncated download, wrong offsets) is rebuilt from the objects in the file, and reported
- **Multiple output formats**: Markdown, Plain Text, JSON (with full metadata)
- **Structure preservation**: Headings, paragraphs, lists, tables, inline formatting
- **CJK text support**: Adobe CMap resources; a paragraph's lines join without a space inside a
  word — always between Chinese or Japanese characters, and between Hangul syllables where the
  page shows the break falls inside a word (a space written only at word breaks, or how full a
  justified column's line is)
- **Page numbers left out**: bare page numbers in the header, the footer or a side margin are not
  read into the text. A number beside other words is told from a value (`Total  840`) by the numbers
  of the pages near it, and `Page::omitted_page_numbers` lists what was left out, with the words
  that share its line
- **RTL text support**: Arabic and Hebrew with Unicode BiDi reordering
- **Form field extraction**: AcroForm fields (text, checkbox, radio, dropdown) with values
- **Text in annotations**: what a filled field, a text box or a stamp shows is read where it stands on
  the page
- **Multi-column layout**: Recursive XY-Cut algorithm for N-column detection
- **Asset extraction**: Images, fonts, and embedded resources
- **Extraction quality diagnostics**: Automatic detection and reporting of extraction issues
- **Text cleanup**: Multiple presets for LLM training data preparation
- **Self-update**: Built-in update mechanism via GitHub releases
- **WebAssembly / npm** (0.7.0+): `@iyulab/unpdf` — browser and Node.js via wasm-bindgen; [live playground](https://iyulab.github.io/unpdf/)
- **C-ABI FFI**: Native library for C#, Python, and other languages
- **Parallel processing**: Uses Rayon for multi-page documents
- **Streaming pipeline** (0.4.0+): `PdfParser::for_each_page` yields pages as they parse; peak memory bounded by window size regardless of document size
- **Deterministic page ordering**: Parallel page parsing emits results in `page_num` ASC order via internal reorder buffer
- **Image deduplication** (0.6.0+): Identical images across pages are written to disk only once; duplicate references are resolved to the canonical copy

---

## Table of Contents

- [Installation](#installation)
- [CLI Usage](#cli-usage)
- [Rust Library Usage](#rust-library-usage)
- [WebAssembly / JavaScript](#webassembly--javascript)
- [Python Integration](#python-integration)
- [C# / .NET Integration](#c--net-integration)
- [Output Formats](#output-formats)
- [Feature Flags](#feature-flags)
- [License](#license)

---

## Installation

### Pre-built Binaries (Recommended)

Download the latest release from [GitHub Releases](https://github.com/iyulab/unpdf/releases/latest).

#### Windows (x64)

```powershell
# Download and extract (replace VERSION with the actual version, e.g. v0.7.0)
$VERSION = (Invoke-RestMethod "https://api.github.com/repos/iyulab/unpdf/releases/latest").tag_name
Invoke-WebRequest -Uri "https://github.com/iyulab/unpdf/releases/latest/download/unpdf-windows-x86_64-${VERSION}.zip" -OutFile "unpdf.zip"
Expand-Archive -Path "unpdf.zip" -DestinationPath "."

# Move to a directory in PATH (optional)
Move-Item -Path "unpdf.exe" -Destination "$env:LOCALAPPDATA\Microsoft\WindowsApps\"

# Verify installation
unpdf version
```

#### Linux (x64)

```bash
# Download and extract (replace VERSION with the actual version, e.g. v0.7.0)
VERSION=$(curl -s "https://api.github.com/repos/iyulab/unpdf/releases/latest" | grep '"tag_name"' | cut -d'"' -f4)
curl -LO "https://github.com/iyulab/unpdf/releases/latest/download/unpdf-linux-x86_64-${VERSION}.tar.gz"
tar -xzf "unpdf-linux-x86_64-${VERSION}.tar.gz"

# Install to /usr/local/bin (requires sudo)
sudo mv unpdf /usr/local/bin/

# Or install to user directory
mkdir -p ~/.local/bin
mv unpdf ~/.local/bin/
echo 'export PATH="$HOME/.local/bin:$PATH"' >> ~/.bashrc
source ~/.bashrc

# Verify installation
unpdf version
```

#### macOS

```bash
# Intel Mac (replace VERSION with the actual version, e.g. v0.7.0)
VERSION=$(curl -s "https://api.github.com/repos/iyulab/unpdf/releases/latest" | grep '"tag_name"' | cut -d'"' -f4)
curl -LO "https://github.com/iyulab/unpdf/releases/latest/download/unpdf-macos-x86_64-${VERSION}.tar.gz"
tar -xzf "unpdf-macos-x86_64-${VERSION}.tar.gz"

# Apple Silicon (M1/M2/M3/M4)
curl -LO "https://github.com/iyulab/unpdf/releases/latest/download/unpdf-macos-aarch64-${VERSION}.tar.gz"
tar -xzf "unpdf-macos-aarch64-${VERSION}.tar.gz"

# Install
sudo mv unpdf /usr/local/bin/

# Verify
unpdf version
```

#### Available Binaries

| Platform | Architecture | File |
|----------|--------------|------|
| Windows | x64 | `unpdf-windows-x86_64-{version}.zip` |
| Windows | ARM64 | `unpdf-windows-aarch64-{version}.zip` |
| Linux | x64 | `unpdf-linux-x86_64-{version}.tar.gz` |
| Linux | x64 (musl) | `unpdf-linux-x86_64-musl-{version}.tar.gz` |
| Linux | ARM64 | `unpdf-linux-aarch64-{version}.tar.gz` |
| Linux | ARM64 (musl) | `unpdf-linux-aarch64-musl-{version}.tar.gz` |
| macOS | Intel | `unpdf-macos-x86_64-{version}.tar.gz` |
| macOS | Apple Silicon | `unpdf-macos-aarch64-{version}.tar.gz` |

### Updating

unpdf includes a built-in self-update mechanism:

```bash
# Check for updates
unpdf update --check

# Update to latest version
unpdf update

# Force reinstall (even if on latest)
unpdf update --force
```

**Network access.** Apart from `unpdf update`, the only request the CLI makes on its own is the
update notice: at most once a day it asks the GitHub releases API
(`api.github.com/repos/iyulab/unpdf/releases`) whether a newer version exists, and caches the
answer in your user cache directory, so the other runs make no request and wait for nothing.
It is not made at all when `--no-update-check` is passed, when `UNPDF_NO_UPDATE_CHECK=1` (or
`UNPARSER_NO_UPDATE_CHECK=1`, for every tool of the family) is set, in CI (`CI` set), or when
stderr is not a terminal (scripts, batch jobs, redirected runs).

### Install via Cargo

If you have Rust installed:

```bash
# Install CLI
cargo install unpdf-cli

# Add library to your project
cargo add unpdf
```

---

## CLI Usage

### Quick Start

```bash
# Extract to Markdown + images (default)
unpdf document.pdf

# Specify output directory
unpdf document.pdf ./output

# With text cleanup for LLM training
unpdf document.pdf --cleanup aggressive
```

### Output Structure

```
document_pdf_output/
├── extract.md      # Markdown output with frontmatter
└── images/         # Extracted images (if any)
    ├── page1_img1.png
    └── page2_img1.jpg
```

Use `unpdf convert <file> --all` to produce all three formats at once:

```
document_pdf_output/
├── extract.md      # Markdown output with frontmatter
├── extract.txt     # Plain text output
├── content.json    # Full structured JSON
└── images/
```

### Commands

```bash
unpdf <file> [output]              # Convert to Markdown + extract images (default)
unpdf convert <file> [OPTIONS]     # Convert with full format/streaming control
unpdf markdown <file> [OPTIONS]    # Convert to Markdown only (alias: md)
unpdf text <file> [OPTIONS]        # Convert to plain text only
unpdf json <file> [OPTIONS]        # Convert to JSON only
unpdf info <file>                  # Show document information
unpdf extract <file> [OPTIONS]     # Extract images only
unpdf tables <file> [OPTIONS]      # Extract tables as CSV
unpdf update [OPTIONS]             # Self-update to latest version
unpdf version                      # Show version information
```

### Convert (multi-format streaming pipeline)

```bash
# Markdown only (default)
unpdf convert document.pdf

# All formats + images
unpdf convert document.pdf --all -o ./output

# Specific formats
unpdf convert document.pdf --formats md,txt,json

# Skip image extraction
unpdf convert document.pdf --no-images

# Custom image directory
unpdf convert document.pdf --image-dir ./assets

# Drop images smaller than 128px (filter decorative icons)
unpdf convert document.pdf --min-image-size 128

# Tune streaming window size (pages in-flight, default: auto)
unpdf convert document.pdf --window 4
```

#### Convert Options

| Option | Description | Default |
|--------|-------------|---------|
| `-o, --output` | Output directory | `<stem>_<ext>_output/` next to the input |
| `--formats` | Comma-separated formats: `md,txt,json` | `md` |
| `--all` | Output all formats (MD + TXT + JSON) | false |
| `--no-images` | Skip image extraction | false |
| `--image-dir` | Custom image output directory | `<out>/images` |
| `--min-image-size` | Min pixel dimension; smaller images skipped | 64 |
| `--window` | Streaming window size (pages in-flight) | auto |
| `--keep-ocr-text` | Keep a scan's OCR text layer even when it recognised nothing readable | false |
| `--cleanup` | Text cleanup: `minimal`, `standard`, `aggressive` | none |
| `--page-markers` | Insert `<!-- page N -->` markers | false |
| `--ai-base-url`, `--ai-api-key`, `--ai-model`, `--ai-image-scope`, `--ai-refine` | See [AI-assisted extraction](#ai-assisted-extraction). Configuring these switches `convert` to a buffered parse | off |
| `-q, --quiet` | Suppress progress and warnings | false |

### Convert to Markdown

```bash
# Basic conversion (output to stdout)
unpdf markdown document.pdf

# Save to file
unpdf markdown document.pdf -o output.md

# With YAML frontmatter
unpdf markdown document.pdf --frontmatter -o output.md

# With text cleanup for LLM training
unpdf markdown document.pdf --cleanup standard -o cleaned.md

# Table rendering options
unpdf markdown document.pdf --table-mode html -o output.md

# Specify page range
unpdf markdown document.pdf --pages 1-10 -o output.md

# Insert page boundary markers for AI pipeline / RAG use
unpdf markdown document.pdf --page-markers -o output.md
```

#### Markdown Options

| Option | Description | Default |
|--------|-------------|---------|
| `-o, --output` | Output file path | stdout |
| `-f, --frontmatter` | Include YAML frontmatter | false |
| `--table-mode` | Table rendering: `markdown`, `html`, `repeat` | markdown |
| `--cleanup` | Text cleanup: `minimal`, `standard`, `aggressive` | none |
| `--refine` | Apply the markdown shape-refinement pass | false |
| `--max-heading` | Maximum heading level (1-6) | 6 |
| `--pages` | Page range (e.g., `1-10`, `1,3,5`) | all |
| `--page-markers` | Insert `<!-- page N -->` markers at page boundaries | false |
| `--ai-base-url`, `--ai-api-key`, `--ai-model`, `--ai-image-scope`, `--ai-refine` | See [AI-assisted extraction](#ai-assisted-extraction) | off |
| `-q, --quiet` | Suppress quality warnings (root-level flag: `unpdf --quiet markdown ...`) | false |

### Convert to Plain Text

```bash
# Basic extraction
unpdf text document.pdf

# With cleanup
unpdf text document.pdf --cleanup standard -o output.txt

# Specific pages
unpdf text document.pdf --pages 1-5 -o output.txt
```

### Convert to JSON

```bash
# Pretty-printed JSON
unpdf json document.pdf -o output.json

# Compact JSON
unpdf json document.pdf --compact -o output.json
```

### AI-assisted extraction

Optional, off by default, and entirely inert until an endpoint is configured — without
these flags the output is byte-identical to a build that never had them.

Pointing `unpdf` at an OpenAI-compatible endpoint lets a vision model describe images
the text layer cannot represent: a full-page scan with no extractable text, a chart, a
photo. Tables recovered this way keep their merged-cell structure, which Markdown's own
table syntax cannot express.

```bash
# Describe every parsed image
unpdf markdown document.pdf \
  --ai-base-url https://api.example.com/v1 \
  --ai-api-key "$MY_KEY" \
  --ai-model some-vision-model \
  -o output.md

# Only pages the low-confidence OCR gate flagged (cheaper, narrower)
unpdf markdown scan.pdf --ai-image-scope low-confidence-only ... -o out.md

# Additionally run the rendered markdown through an AI refine pass
unpdf markdown document.pdf --ai-refine ... -o out.md
```

| Option | Description | Default |
|--------|-------------|---------|
| `--ai-base-url` | Endpoint base URL, without a trailing `/chat/completions` | — |
| `--ai-api-key` | Bearer token. Also read from `UNPDF_AI_API_KEY` | — |
| `--ai-model` | Model name to request | — |
| `--ai-image-scope` | `all`, or `low-confidence-only` | `all` |
| `--ai-refine` | Run an AI refine pass over the rendered markdown | false |

The first three go together: supplying only some of them is an error rather than a
silent fallback, so a typo cannot look like a model that simply found nothing to say.

**Availability.** The passes run over a fully assembled document, so they are offered on
every command that produces one: `convert`, `markdown`, `text` and `json`. `convert`
normally streams pages to keep memory flat; configuring AI switches it to a buffered
parse, since a run making a vision-model call per page is not one whose bottleneck is
resident memory. Output is otherwise unchanged — same files, same bytes. `--ai-refine`
rewrites markdown, so it is offered only where markdown is rendered (`convert` and
`markdown`). When a call fails, extraction still succeeds with the original content and
the failure is counted in `extraction_quality.ai_fallback_count`.

Requires the `ai` cargo feature, which is on by default. Library consumers who want
neither the feature nor its HTTP dependency can opt out with `default-features = false`.

### Show Document Information

```bash
unpdf info document.pdf
```

Output:
```
Document Information
────────────────────────────────────────
File: document.pdf
Format: PDF 1.7
Pages: 42
Encrypted: No
Title: My Document
Author: John Doe
Creator: Microsoft Word
Producer: Adobe PDF Library
Created: 2025-01-15T10:30:00Z
Modified: 2025-01-20T14:45:00Z

Content Statistics
────────────────────────────────────────
Words: 12500
Characters: 75000
Images: 15
```

### Extract Images

```bash
# Extract to current directory
unpdf extract document.pdf

# Extract to specific directory
unpdf extract document.pdf -o ./images

# Extract specific pages
unpdf extract document.pdf --pages 1-5 -o ./images
```

### Extract Tables as CSV

```bash
# Every table to standard output, a blank line between two
unpdf tables document.pdf > tables.csv

# One file per table, named for its page and place: p3-t1.csv, p3-t2.csv, ...
unpdf tables document.pdf -o ./tables --pages 3-5

# Tab-separated instead (files named .tsv)
unpdf tables document.pdf --tsv -o ./tables
```

The output is RFC 4180 CSV: a field holding a comma, a quote or a line break is quoted.
A merged cell's text is in its top-left position and the positions it covers are empty, so
every row has the same number of fields. From Rust, the same comes from `Table::to_csv()`.

### Self-Update

```bash
# Check for updates
unpdf update --check

# Update to latest version
unpdf update

# Force reinstall
unpdf update --force
```

### Examples

```bash
# Convert PDF to Markdown with frontmatter
unpdf md report.pdf --frontmatter -o report.md

# Convert with aggressive cleanup for AI training
unpdf md document.pdf --cleanup aggressive -o cleaned.md

# Batch conversion (shell)
for f in *.pdf; do unpdf md "$f" -o "${f%.pdf}.md"; done

# Batch conversion (PowerShell)
Get-ChildItem *.pdf | ForEach-Object { unpdf md $_.FullName -o "$($_.BaseName).md" }
```

---

## Rust Library Usage

### Quick Start

```rust
use unpdf::{parse_file, render};

fn main() -> unpdf::Result<()> {
    // Parse PDF document
    let doc = parse_file("document.pdf")?;

    // Convert to Markdown
    let options = render::RenderOptions::default();
    let markdown = render::to_markdown(&doc, &options)?;
    println!("{}", markdown);

    // Get plain text
    let text = render::to_text(&doc, &options)?;

    // Get JSON
    let json = render::to_json(&doc, render::JsonFormat::Pretty)?;

    Ok(())
}
```

### Builder API

`Unpdf` provides a fluent builder for the common parse-then-render workflow:

```rust
use unpdf::{Unpdf, CleanupPreset, TableFallback, PageSelection};

let markdown = Unpdf::new()
    .lenient()
    .with_frontmatter()
    .with_cleanup(CleanupPreset::Aggressive)
    .with_table_fallback(TableFallback::Html)
    .with_pages(PageSelection::Range(1..=20))
    .parse("document.pdf")?
    .to_markdown()?;
```

### Convenience Functions

```rust
// Parse from bytes or a reader
let doc = unpdf::parse_bytes(&pdf_bytes)?;
let doc = unpdf::parse_reader(std::fs::File::open("doc.pdf")?)?;

// Password-protected PDF
let doc = unpdf::parse_file_with_password("protected.pdf", "secret")?;

// One-shot conversions without building a Document first
let text     = unpdf::extract_text("document.pdf")?;
let markdown = unpdf::to_markdown("document.pdf")?;
let json     = unpdf::to_json("document.pdf", unpdf::JsonFormat::Pretty)?;
```

### Render Options

```rust
use unpdf::render::{RenderOptions, CleanupPreset, TableFallback};
use unpdf::PageMarkerStyle;

let options = RenderOptions::new()
    .with_frontmatter(true)
    .with_table_fallback(TableFallback::Html)
    .with_cleanup_preset(CleanupPreset::Aggressive)
    .with_max_heading(3)
    .with_page_range(1..=10)
    .with_page_markers(PageMarkerStyle::Comment); // <!-- page N --> at each page boundary

let markdown = render::to_markdown(&doc, &options)?;
```

A table with merged cells has three renderings. `TableFallback::Markdown` (the default) puts a
merged cell's text in the first position it covers and leaves the positions it covers empty;
`TableFallback::Html` writes an HTML table with `rowspan` and `colspan` -- and does so too for a
table with a header of several rows, of which Markdown has one; `TableFallback::Repeat`
writes a Markdown table with the merged cell's text in every position it covers, so each row reads
on its own -- for search indexes and retrieval chunks that take a row at a time. Other tables
render the same either way.

### Working with Document Structure

```rust
use unpdf::parse_file;

let doc = parse_file("document.pdf")?;

// Access metadata
println!("Title: {:?}", doc.metadata.title);
println!("Author: {:?}", doc.metadata.author);
println!("Pages: {}", doc.page_count());
println!("PDF Version: {}", doc.metadata.pdf_version);

// Iterate pages
for (page_num, page) in doc.pages.iter().enumerate() {
    println!("Page {}: {} blocks", page_num + 1, page.elements.len());
    for element in &page.elements {
        // Process paragraphs, tables, images, etc.
    }
}

// Extract images
for (id, resource) in &doc.resources {
    if resource.is_image() {
        let filename = resource.suggested_filename(id);
        std::fs::write(&filename, &resource.data)?;
    }
}
```

### Page Range Selection

```rust
use unpdf::{parse_file, PageSelection};

// Parse only specific pages
let doc = parse_file_with_options("large.pdf", ParseOptions {
    pages: PageSelection::Range(1..=10),
    ..Default::default()
})?;

// Or parse all and render specific pages
let doc = parse_file("document.pdf")?;
let options = RenderOptions::new()
    .with_pages(vec![1, 3, 5, 7]);
let markdown = render::to_markdown(&doc, &options)?;
```

### Handling Encrypted PDFs

unpdf tries the empty user password first, which opens owner-password-only documents. When that
does not authenticate, the password you supplied is tried; if it does not work either, the error
is `ErrorKind::InvalidPassword` rather than `ErrorKind::Encrypted`, so "wrong password" and "no
password given" stay distinguishable.

```rust
use unpdf::{parse_file, parse_file_with_options, ParseOptions};

// Auto-decrypts owner-password-only PDFs
let doc = parse_file("restricted.pdf")?;

// Provide a password for user-password-protected PDFs
let options = ParseOptions::new().with_password("secret");
let doc = parse_file_with_options("protected.pdf", options)?;

// Check extraction quality
if let Some(warning) = doc.extraction_quality.warning_message() {
    eprintln!("{}", warning);
}
```

### Working with Form Fields

```rust
use unpdf::parse_file;

let doc = parse_file("form.pdf")?;
for field in &doc.form_fields {
    println!("{}: {}", field.name, field.display_value());
}
```

### Error Handling Defaults

**Parsing is lenient by default.** A PDF that is damaged in one place still yields the pages
and text that could be read, rather than failing whole. That is the useful default for a
format where partial damage is common and a caller usually wants whatever survived.

The cost of a lenient default is that a successful call can return less than the document
held, so every kind of loss is counted rather than swallowed — see
[Detecting Incomplete Extraction](#detecting-incomplete-extraction) below, and check
`extraction_quality` on any result you intend to index or archive.

Opt into failing instead:

```rust
use unpdf::{parse_file_with_options, ErrorMode, ParseOptions};

let options = ParseOptions::new().with_error_mode(ErrorMode::Strict);
let doc = parse_file_with_options("document.pdf", options)?;
```

Under `Strict` the same damage is an error: a content stream that cannot be decoded fails the
document instead of leaving a shorter page. A page that legitimately has no content at all is
not damage and stays a success in both modes.

Its sibling parsers answer this differently, because the formats do: `unhwp` defaults to
strict, and `undoc` has no error mode at all. Code that drives all three should not assume a
shared default.

### Classifying Failures

`Error::kind()` returns a stable `ErrorKind` so you can branch on *why* a call failed
without matching on the message — useful when several failures reach the user as the
same "extraction failed":

```rust
use unpdf::{parse_file, ErrorKind};

match parse_file("document.pdf") {
    Ok(doc) => println!("{}", doc.page_count()),
    Err(e) => match e.kind() {
        ErrorKind::Encrypted | ErrorKind::InvalidPassword => eprintln!("Password required"),
        ErrorKind::Corrupted | ErrorKind::PdfParse => eprintln!("The file is damaged"),
        ErrorKind::UnknownFormat => eprintln!("Not a PDF"),
        _ => eprintln!("Extraction failed: {e}"),
    },
}
```

There is one `ErrorKind` variant per `Error` variant. The discriminants are explicit
and part of the public contract — they cross the C ABI as `unpdf_last_error_kind`
return values, so existing values are never renumbered.

### Rendering a Page

With the `raster` feature (included in the C ABI, .NET and Python packages), a page renders
to an image — painted from the same content interpretation text extraction reads, so it is
the same page, box and rotation:

```rust
use unpdf::parser::raster::RasterOptions;
use unpdf::parser::PdfParser;

let parser = PdfParser::open("document.pdf")?;
let page = parser.render_page(3, &RasterOptions { dpi: 150.0, ..Default::default() })?;
std::fs::write("page3.png", page.to_png())?;
if !page.gaps.is_empty() {
    // Something on the page could not be painted — see `RasterGaps`.
}
```

`PdfParser::page_size` reads the size a page is painted at — its crop box (or the media box,
with `PageRegion::Media`), `/Rotate` applied, in points — before painting, and
`PageSize::pixels(dpi)` gives the pixels `render_page` paints it in at a `dpi`, by the same
arithmetic. `72 * edge / longest side` is a candidate `dpi` for a long edge of `edge` pixels:
rounding in `f32` can land it a pixel off, so check it with `pixels`:

```rust
use unpdf::parser::raster::{PageRegion, RasterOptions};

let size = parser.page_size(3, PageRegion::Crop)?;
let dpi = 72.0 * 1024.0 / size.width.max(size.height);
let (width, height) = size.pixels(dpi);
let page = parser.render_page(3, &RasterOptions { dpi, ..Default::default() })?;
assert_eq!((page.width, page.height), (width, height));
```

Painted: text in embedded Type 1, TrueType, OpenType and CFF fonts and in Type 3 fonts, paths,
clipping, colors (device, `Lab`, `Indexed`, and `Separation` and `DeviceN` through their tint
transforms), axial and radial shadings (`sh` and shading patterns), tiling patterns (colored
and uncolored), and images, inline ones included (Flate-family, JPEG, JPEG 2000, CCITT fax and
JBIG2, with soft and stencil masks), blend modes (all sixteen of ISO 32000-1 §11.3.5), soft
masks (`/SMask`, luminosity and alpha) and annotations: their normal appearance (`/AP /N`, the
state `/AS` selects) is fitted to `/Rect` and painted over the page, except for annotations
flagged Hidden or NoView, Invisible ones of a type the standard does not define, and pop-ups.
Not yet: mesh and function-based shadings and a soft mask's transfer function — each is
counted in `gaps`, as is an annotation appearance that cannot be painted
(`gaps.annotations`), and the rest of the page is still painted.
Text in a font the PDF does not embed is painted in a standard Latin face, or in the first of
`RasterOptions::fallback_fonts` that has the character — fonts the caller gives, for text such as
Korean; the machine's own are not looked for — and counted in `substituted_text_runs`.
Text filled with a pattern that is not painted is painted in black. Text it cannot draw — in a font
that nothing stands in for, a glyph
with no outline whose text is more than whitespace and default-ignorable characters, a Type 3 glyph nested past four deep, text shown before any `Tf` — and forms nested
past 32 deep are counted in `gaps` too.
A color in a space it does not read (a `DeviceN` or `Separation` whose transform or alternate
space it cannot evaluate) is painted in the shade of its ink and counted in `gaps.colors`.

Text in a font the PDF names but does not embed — the standard 14, or a system font such as
Arial or Times New Roman — is painted in a stand-in face of the same class (sans, serif or
fixed-pitch, its weight and slant) fitted to the font's own widths, with the `standard-fonts`
feature (included in the C ABI, .NET and Python packages; about 265 KB, the faces PDFium ships,
BSD-3-Clause). Such runs are counted in `substituted_text_runs`, not in `gaps`: the text is
there, in a face that is not the page's own. A symbolic font of unknown design has no stand-in
and stays a gap, as does a composite (CID) font that is not embedded.

### Detecting Incomplete Extraction

A damaged PDF does not always fail. When the cross-reference table survives but the
objects it points at do not, the parser recovers the pages it can read and returns
them — a success over an incomplete page set. `extraction_quality` reports that:

```rust
let doc = unpdf::parse_file("document.pdf")?;
let q = &doc.extraction_quality;

if q.pages_incomplete {
    // Extraction succeeded, but pages are missing from the output.
    eprintln!(
        "incomplete: extracted {} page(s), document declares {:?}",
        doc.page_count(),
        q.declared_page_count
    );
}
```

| Field | Meaning |
|-------|---------|
| `pages_incomplete` | Pages are known to be missing. The one bit to branch on. |
| `declared_page_count` | Page count the document declares (`/Count`), or `None` if that was unreadable too. |
| `unresolved_page_nodes` | Unreadable page-tree *nodes*. Non-zero means incomplete — **not** a count of lost pages. |
| `skipped_object_count` | Objects that could not be loaded. Most cost no page (fonts, annotations), so this alone does not imply missing text. |
| `xref_reconstructed` | The cross-reference table could not be used (a truncated file, wrong offsets, a damaged cross-reference stream) and was rebuilt from the objects in the file. What was read is what the file holds; compare `declared_page_count` with the pages extracted. |
| `suppressed_text_runs` | Text runs the font decoder could not read and discarded. Non-zero means text is missing from an otherwise successful extraction. |
| `undecodable_content_streams` | Page content streams that could not be decoded whole, those of the Form XObjects a page paints among them, and forms left out for nesting more than 32 deep or being painted over a million operators again. Lenient parsing keeps what can be read — nothing of a stream that does not decode (an empty page when it was the page's only one), the decoded part of one whose compressed data stops before its end or fails its checksum — so non-zero means content is missing or wrong. Strict parsing fails instead. |
| `damaged_font_pages` | Pages with text in a font whose data is damaged: a `/ToUnicode`, an `/Encoding` CMap or a font program that does not decode, or whose compressed data stops before its end or fails its checksum. The text is read with what is left, so non-zero means it may be wrong or missing. A page's `damaged_fonts` names the fonts. |
| `unsupported_image_count` | Embedded images recognized as image XObjects but not extractable (unsupported color space/bit depth), so dropped. Distinguishes "no image" from "image present but couldn't be extracted". |
| `ai_fallback_count` | Times VLM image understanding fell back to the non-AI result (transport failure, non-success status, malformed response, or retries exhausted). Only ever non-zero when AI parse options are configured; extraction still succeeds, so treat it as a quality signal, not a failure. The render-side refine pass is not counted here. |

`Document::omissions()` (`unpdf_omissions` in C, `get_omissions()` in Python, `GetOmissions()` in .NET, `omissions()` in
JavaScript) sums up what the output leaves out, one `{reason, unit, count, lost, option}` to each reason, in the shape
`undoc` and `unhwp` report it too. `lost` is true for `unreadable`, `damaged` and `unsupported` content: the output is
incomplete. It is false for what is left out on purpose: `hidden` layers, text `out_of_view`, `page_furniture` such as page
numbers. `option` names the parse option that decides it, if there is one. An empty list means that nothing is known to
be missing; treat a `reason` you do not recognise as a generic "left out".

`suppressed_text_runs` covers a second way content goes missing without an error. When a
font's character codes cannot be resolved — a composite (Type0/CID) font with no usable
`ToUnicode` map, most often — the decoder discards the run rather than emit the raw bytes
as mojibake. That is the right call, but the discarded text is content the document had
and the output does not. The count is in *runs* (a `Tj` operand, or one element of a `TJ`
array), not characters: text that was never decoded has no knowable length. Treat any
non-zero value as "incomplete"; compare run magnitudes between documents, not against a total.
A page's `suppressed_text_codes` counts the codes in its discarded runs, whatever their
rendering mode, to weigh the text lost against its `painted_text_chars` and
`invisible_text_chars`. A simple font's code is a byte; a composite font's is as long as its
`/Encoding` makes it and counts only when its glyph advances; a string the `/Encoding` cannot
split counts none.

To say *which* font could not be read, use the page's `unreadable_fonts`
(`Page::unreadable_fonts` in Rust, `unreadable_fonts` in `get_page_stats` / the
`unpdf_page_stats` JSON, `PageStats.UnreadableFonts` in C#): one `{name, reason, runs, codes}` entry
per font and reason, in the order each first lost a run on the page. `name` is the font's
`/BaseFont` (its resource name when it has none); `reason` is `composite_unresolved` (a Type0/CID font whose codes map to no text), `binary_density` (a simple font whose decode was binary noise) or `unmapped_codes` (a font that draws glyphs for codes it gives no character, its text lost); and the
`runs` and `codes` of a page's entries sum to its `suppressed_text_runs` and
`suppressed_text_codes`, so `unmapped_codes` entries, whose glyphs the page may show, can be
left out. Treat a `reason` you do not recognise as a generic "unreadable" — new values may be
added.

```python
for font in get_page_stats("report.pdf", 3)["unreadable_fonts"]:
    print(f"text in font {font['name']} could not be read ({font['reason']}, {font['runs']} run(s))")
```

Worth surfacing wherever extraction feeds an index or archive: a page that silently
never arrived is indistinguishable from a page that never existed, so the omission
shows up later as a search result that isn't there rather than as an error.
`warning_message()` already includes this case, ahead of the other warnings.

### Text a Viewer Does Not Show

Layers (optional content) the document leaves off are left out of the text and out of rendered
pages: a viewer does not show them when it opens the file. A page's `hidden_layer_text_chars` says
how many characters that was. `ParseOptions::with_hidden_layers(true)` reads them as if they were on
(`include_hidden_layers` in Python, JSON and the C ABI, `IncludeHiddenLayers` in C#,
`withHiddenLayers` in JavaScript, `--include-hidden-layers` on the command line). The document's
default configuration decides, as a viewer applies it: the group states, `/AS` usage for viewing,
membership dictionaries and visibility expressions.

Text outside the page box or the clipping path is left out too, and counted in
`clipped_text_runs`.

Other text nobody sees stays in the output -- the OCR layer of a scan is such text -- and is listed
per page in `unseen_text`, each with its `reason`, for the caller to judge. Text can be put on a
page this way to be read by a language model and not by a person.

| `reason` | The text is |
|---|---|
| `invisible_mode` | drawn in rendering mode 3, which paints nothing. |
| `transparent` | filled with an opacity of 0. |
| `tiny` | at most 1 point high. |
| `background_color` | filled with the color of what is under it, where that is one plain color: the page, taken as white, or a filled rectangle. |
| `covered` | painted over with an opaque rectangle, as a box drawn to redact it does. |

```python
for text in get_page_stats("report.pdf", 1)["unseen_text"]:
    print(text["reason"], text["text"])
```

The layer of a scan -- a page an image covers and nearly all of whose text is unseen -- is not
listed, however it was hidden. The layer of an image that covers less of the page is listed with
`image_layer` set: what it says may be seen, in the image.

`ParseOptions::with_omit_unseen_text(true)` leaves the listed text out, except what has `image_layer`,
before lines, paragraphs and tables are made, so that it does not run into text that shows; the list
stays (`omit_unseen_text` in Python, JSON and the C ABI, `OmitUnseenText` in C#, `withOmitUnseenText` in
JavaScript, `--omit-unseen-text` on the command line).

An empty list does not prove that everything shows: not judged are
text over an image, a shading, a pattern or a shape that is not a rectangle, or painted over with
one, text drawn sideways or only outlined, and glyphs a font draws empty. `invisible_text_chars` counts rendering
modes 3 and 7 alone: 0 says nothing about the other reasons.

---

## WebAssembly / JavaScript

```bash
npm install @iyulab/unpdf
```

**[Live playground →](https://iyulab.github.io/unpdf/)**  Drag and drop a PDF in the browser; no install required.

### Browser / Bundler (webpack, vite)

```js
import { parse } from '@iyulab/unpdf';

const response = await fetch('document.pdf');
const bytes = new Uint8Array(await response.arrayBuffer());

const doc = parse(bytes);
console.log(doc.toMarkdown());
console.log(doc.toText());
console.log(`Pages: ${doc.pageCount()}`);
```

### Node.js

```js
const { parse } = require('@iyulab/unpdf');
const fs = require('fs');

const bytes = new Uint8Array(fs.readFileSync('document.pdf'));
const doc = parse(bytes);
console.log(doc.toText());
```

### With Options

```js
import { parseWithOptions, ParseOptions } from '@iyulab/unpdf';

const opts = new ParseOptions()
  .lenient()
  .withPassword('secret')
  .withPages(1, 10);

const doc = parseWithOptions(bytes, opts);
console.log(doc.toMarkdown());
```

`RenderOptions` says how the Markdown is written. With a marker before each page, `<!-- page N -->`,
a passage can be traced back to its page:

```js
import { parse, RenderOptions } from '@iyulab/unpdf';

const markdown = parse(bytes).toMarkdownWithOptions(
  new RenderOptions().withPageMarkers(true).withTableFallback('html')
);
```

### API Reference

**Functions**

| Function | Signature | Description |
|----------|-----------|-------------|
| `parse` | `(data: Uint8Array) => PdfDocument` | Parse PDF bytes |
| `parseWithOptions` | `(data: Uint8Array, opts: ParseOptions) => PdfDocument` | Parse with options |

**PdfDocument**

| Method | Returns | Description |
|--------|---------|-------------|
| `PdfDocument.fromBytes(data)` | `PdfDocument` | Parse PDF bytes (static; same as `parse`) |
| `toMarkdown()` | `string` | Convert to Markdown |
| `toMarkdownWithOptions(opts: RenderOptions)` | `string` | Convert to Markdown, written as the options ask |
| `toText()` | `string` | Convert to plain text |
| `toJson()` | `string` | Convert to JSON |
| `pageCount()` | `number` | Total page count |
| `metadata()` | `string` | Metadata as JSON string |
| `extractionQuality()` | `string` | Extraction diagnostics as JSON string — check `pages_incomplete` before indexing the result |

**ParseOptions**

| Method | Description |
|--------|-------------|
| `new ParseOptions()` | Default options |
| `lenient()` | Ignore recoverable errors |
| `withResources(extract: boolean)` | Extract embedded images (off by default) |
| `withPassword(pw: string)` | Set decryption password |
| `withPages(from: number, to: number)` | Page range (1-indexed) |

**RenderOptions**

| Method | Description |
|--------|-------------|
| `new RenderOptions()` | Default options |
| `withPageMarkers(enabled: boolean)` | Write `<!-- page N -->` before each page |
| `withTableFallback(name: string)` | A table with merged cells: `"markdown"` (default), `"html"` or `"repeat"` |
| `withFrontmatter(include: boolean)` | Start with a YAML front matter of the metadata |
| `withMaxHeadingLevel(level: number)` | Deepest heading level written (1–6) |
| `withLineBreaks(preserve: boolean)` | Keep line breaks inside paragraphs |
| `withCleanup(name: string)` | `"none"`, `"minimal"`, `"standard"` (default) or `"aggressive"` |

---

## Python Integration

Install the Python package:

```bash
pip install unpdf-markdown
```

### Basic Usage

```python
from unpdf import to_markdown, to_text, to_json, get_info

# Convert PDF to Markdown
markdown = to_markdown("document.pdf")

# Convert to plain text
text = to_text("document.pdf")

# Convert to JSON
json_data = to_json("document.pdf")

# Get document information
info = get_info("document.pdf")
print(f"Title: {info.get('title')}")
print(f"Pages: {info.get('section_count')}")
```

`get_info` returns only the keys it found: `title` and `author` are absent when the
document does not set them, and the page count is `section_count`.

### Working with Paths and Bytes

Every function accepts a path (`str` or any `os.PathLike`, so `pathlib.Path` works) or
the PDF's own bytes. The two are told apart by type, so there is no ambiguity:

```python
from pathlib import Path
from unpdf import to_markdown

to_markdown("document.pdf")           # str path
to_markdown(Path("document.pdf"))     # pathlib.Path
to_markdown(pdf_bytes)                # bytes — parsed in memory, no temp file
```

Bytes input goes through the native in-memory parser, so uploads and blobs need no
detour through the filesystem.

### Check PDF Validity

```python
from unpdf import is_pdf

# Check if file is a valid PDF
if is_pdf("document.pdf"):
    markdown = to_markdown("document.pdf")
```

### Detecting Scanned (Image-only) PDFs

Empty extraction output can mean a scanned document (no text layer), a genuinely
blank page, or a parse failure. The introspection surface tells them apart:

```python
from unpdf import get_extraction_quality, get_page_stats

# Document level
quality = get_extraction_quality("scan.pdf")
if quality["is_scan_pdf"]:
    print("Scanned document - OCR required")

# Page level (works for mixed documents too)
stats = get_page_stats("scan.pdf", 1)
if stats["text_op_count"] == 0 and stats["image_op_count"] > 0:
    print("Page 1 is image-only (scanned)")
elif stats["text_op_count"] == 0 and stats["fill_op_count"] + stats["stroke_op_count"] > 0:
    print("Page 1 is drawn in paths - any text on it is outlines, OCR required")
elif stats["text_op_count"] == 0:
    print("Page 1 is blank")
```

Note: a *searchable* scan (page image plus an invisible OCR text layer) reports
`text_op_count > 0` — combine the check with `ocr_text_suppressed`, which flags
pages whose unreadable OCR layer was dropped.

The same call reports whether the document was damaged badly enough to lose pages —
extraction can succeed over an incomplete page set:

```python
quality = get_extraction_quality("document.pdf")
if quality["pages_incomplete"]:
    print(f"incomplete - document declares {quality['declared_page_count']} page(s)")
```

`unresolved_page_nodes` counts unreadable page-tree *nodes*, not lost pages — one
unreadable node can cost a whole subtree, so treat any non-zero value as "incomplete"
and nothing more.

### Handling Failures

The checks above need a parsed document. When parsing itself fails, `UnpdfError`
carries a `kind` so you can branch on the reason instead of matching on message text:

```python
from unpdf import to_text, ErrorKind, UnpdfError

try:
    text = to_text("document.pdf")
except UnpdfError as e:
    if e.kind == ErrorKind.ENCRYPTED:
        print("Password required")
    elif e.kind in (ErrorKind.CORRUPTED, ErrorKind.PDF_PARSE):
        print("The file is damaged")
    elif e.kind == ErrorKind.UNKNOWN_FORMAT:
        print("Not a PDF")
    else:
        print(f"Extraction failed ({e.kind.name}): {e}")
```

`UnpdfError` subclasses `RuntimeError`, so existing `except RuntimeError` handlers
keep working. `ErrorKind` values are part of the native ABI: new reasons take new
numbers and existing ones are never renumbered, so treat an unrecognised value as a
generic failure.

---

## C# / .NET Integration

unpdf provides C-ABI compatible bindings for integration with C# and .NET applications.

### Installation via NuGet

```bash
dotnet add package Unpdf
```

Or via Package Manager Console:

```powershell
Install-Package Unpdf
```

### Getting the Native Library (Manual)

Alternatively, download from [GitHub Releases](https://github.com/iyulab/unpdf/releases):

| Platform | Archive | Library |
|----------|---------|---------|
| Windows x64 | `libunpdf-windows-x86_64-v<version>.zip` | `unpdf.dll` |
| Windows arm64 | `libunpdf-windows-aarch64-v<version>.zip` | `unpdf.dll` |
| Linux x64 (glibc) | `libunpdf-linux-x86_64-v<version>.tar.gz` | `libunpdf.so` |
| Linux x64 (musl) | `libunpdf-linux-x86_64-musl-v<version>.tar.gz` | `libunpdf.so` |
| Linux arm64 (glibc) | `libunpdf-linux-aarch64-v<version>.tar.gz` | `libunpdf.so` |
| Linux arm64 (musl) | `libunpdf-linux-aarch64-musl-v<version>.tar.gz` | `libunpdf.so` |
| macOS x64 | `libunpdf-macos-x86_64-v<version>.tar.gz` | `libunpdf.dylib` |
| macOS arm64 | `libunpdf-macos-aarch64-v<version>.tar.gz` | `libunpdf.dylib` |

Each archive holds the library and its C header, `unpdf.h`.

The glibc builds -- the `unpdf` command-line binary, `libunpdf.so` in the glibc archive, and the
Linux library inside the NuGet and PyPI packages -- need **glibc 2.35 or newer** (Ubuntu 22.04,
Debian 12, and later releases). The release build checks this: it stops when a binary asks for
more. On an older system, or one without glibc (Alpine), use the musl archive.

Or build from source:

```bash
cargo build --release --features ffi
```

The C API is declared in [include/unpdf.h](include/unpdf.h). Failures return `NULL` (or
`-1`); call `unpdf_last_error()` for the message and `unpdf_last_error_kind()` for the
`UnpdfErrorKind` classification.

### C# Wrapper Usage

The API is handle-based: parse once into an `UnpdfDocument`, then read from it. The
handle owns native memory, so dispose it (`using`).

```csharp
using Unpdf;

using var doc = UnpdfDocument.ParseFile("document.pdf");

string markdown = doc.ToMarkdown();
string text = doc.ToText();
string json = doc.ToJson(compact: false);
string plain = doc.PlainText();

// Document facts
Console.WriteLine($"Title: {doc.Title}, Pages: {doc.SectionCount}");

// Markdown options
string withFrontmatter = doc.ToMarkdown(new MarkdownOptions
{
    IncludeFrontmatter = true,
    PageMarkers = true,
    TableFallback = TableFallback.Html,
});

// A single page (1-indexed)
string page1 = doc.PageToMarkdown(1);

// Embedded resources (images and the like), by id
foreach (var id in doc.GetResourceIds())
{
    byte[]? bytes = doc.GetResourceData(id);
    if (bytes is not null)
        File.WriteAllBytes(Path.Combine("./images", id), bytes);
}
```

Parsing from memory works the same way: `UnpdfDocument.ParseBytes(byte[])`.

Note: `SectionCount` is the page count. `ResourceCount` counts embedded resources,
which is not the same as the number of images — filter with `GetResourceInfo(id)` if
you need images specifically. Its `page` field is the page a resource was collected
from (1-based, the numbering of the page markers).

### Detecting Scanned (Image-only) PDFs

Empty extraction output can mean a scanned document (no text layer), a genuinely
blank page, or a parse failure. The introspection surface tells them apart:

```csharp
using Unpdf;

using var doc = UnpdfDocument.ParseFile("scan.pdf");

// Document level
var quality = doc.GetExtractionQuality();
if (quality.IsScanPdf)
    Console.WriteLine("Scanned document - OCR required");

// Page level (works for mixed documents too)
var stats = doc.GetPageStats(1);
if (stats.TextOpCount == 0 && stats.ImageOpCount > 0)
    Console.WriteLine("Page 1 is image-only (scanned)");
else if (stats.TextOpCount == 0 && stats.FillOpCount + stats.StrokeOpCount > 0)
    Console.WriteLine("Page 1 is drawn in paths - any text on it is outlines, OCR required");
else if (stats.TextOpCount == 0)
    Console.WriteLine("Page 1 is blank");
```

Note: a *searchable* scan (page image plus an invisible OCR text layer) reports
`TextOpCount > 0` — combine the check with `OcrTextSuppressed`, which flags
pages whose unreadable OCR layer was dropped.

The same object reports whether the document was damaged badly enough to lose pages.
Extraction can succeed over an incomplete page set, and a page that silently never
arrived looks exactly like a page that never existed:

```csharp
var quality = doc.GetExtractionQuality();
if (quality.PagesIncomplete)
    Console.WriteLine(
        $"incomplete: got {doc.SectionCount} page(s), " +
        $"document declares {quality.DeclaredPageCount}");
```

`UnresolvedPageNodes` counts unreadable page-tree *nodes*, not lost pages — one
unreadable node can cost a whole subtree. Treat any non-zero value as "incomplete".

### Handling Failures

The checks above need a parsed document. When parsing itself fails,
`UnpdfException.Kind` says why, so you can branch on the reason instead of matching
on `Message`:

```csharp
try
{
    using var doc = UnpdfDocument.ParseFile("document.pdf");
    Console.WriteLine(doc.ToMarkdown());
}
catch (UnpdfException e)
{
    switch (e.Kind)
    {
        case UnpdfErrorKind.Encrypted:
            Console.WriteLine("Password required");
            break;
        case UnpdfErrorKind.Corrupted:
        case UnpdfErrorKind.PdfParse:
            Console.WriteLine("The file is damaged");
            break;
        case UnpdfErrorKind.UnknownFormat:
            Console.WriteLine("Not a PDF");
            break;
        default:
            Console.WriteLine($"Extraction failed ({e.Kind}): {e.Message}");
            break;
    }
}
```

`UnpdfErrorKind` values are part of the native ABI: new reasons take new numbers and
existing ones are never renumbered, so treat an unrecognised value as a generic
failure. A failure raised by the managed wrapper rather than the native library
reports `UnpdfErrorKind.Other`.

### ASP.NET Core Example

```csharp
[ApiController]
[Route("api/[controller]")]
public class PdfController : ControllerBase
{
    [HttpPost("convert")]
    public async Task<IActionResult> ConvertPdf(IFormFile file)
    {
        if (file == null) return BadRequest("No file");

        // Parse straight from the uploaded bytes — no temp file needed.
        using var buffer = new MemoryStream();
        await file.CopyToAsync(buffer);

        try
        {
            using var doc = UnpdfDocument.ParseBytes(buffer.ToArray());
            var markdown = doc.ToMarkdown(new MarkdownOptions { IncludeFrontmatter = true });

            // Success is not the same as complete: report a damaged page set instead of
            // returning a short document as if it were whole.
            var quality = doc.GetExtractionQuality();
            return Ok(new
            {
                markdown,
                pages = doc.SectionCount,
                incomplete = quality.PagesIncomplete,
                declaredPages = quality.DeclaredPageCount,
            });
        }
        catch (UnpdfException ex)
        {
            return BadRequest(new { error = ex.Message, kind = ex.Kind.ToString() });
        }
    }

    [HttpPost("extract-images")]
    public async Task<IActionResult> ExtractImages(IFormFile file)
    {
        if (file == null) return BadRequest("No file");

        using var buffer = new MemoryStream();
        await file.CopyToAsync(buffer);

        try
        {
            using var doc = UnpdfDocument.ParseBytes(buffer.ToArray());
            var ids = doc.GetResourceIds();
            return Ok(new { count = ids.Length, ids });
        }
        catch (UnpdfException ex)
        {
            return BadRequest(new { error = ex.Message, kind = ex.Kind.ToString() });
        }
    }
}
```

---

## Output Formats

### Markdown

Structured Markdown with preserved formatting:

- **Headings**: Document headings (detected from font size/style) -> `#`, `##`, `###`
- **Paragraphs**: Text blocks with proper spacing
- **Lists**: Detected ordered and unordered lists
- **Tables**: Markdown tables (with an HTML fallback for merged cells and headers of several rows)
- **Inline styles**: Bold (`**`), italic (`*`)
- **Hyperlinks**: URI annotations become links on covered text; internal PDF destinations stay text. Markdown and HTML activate HTTP(S), FTP, mailto, tel and ordinary relative targets; other URI targets stay in JSON and render as styled labels. A page's `link_annotations_incomplete` marks limited coverage: text and proven links remain unless annotation reading or indexing was incomplete.
- **Images**: Reference-style image links

### Plain Text

Pure text content without formatting markers.

### JSON

Complete document structure with metadata:

```json
{
  "metadata": {
    "title": "Document Title",
    "author": "Author Name",
    "creator": "Application Name",
    "producer": "PDF Library",
    "pdf_version": "1.7",
    "page_count": 42,
    "created": "2025-01-15T10:30:00Z",
    "modified": "2025-01-20T14:45:00Z"
  },
  "pages": [...],
  "resources": [...]
}
```

---

## Supported PDF Features

| Feature | Status |
|---------|--------|
| PDF 1.0 - 2.0 | Supported |
| Compressed object streams (ObjStm) | Supported |
| Cross-reference streams (XRef streams) | Supported |
| Linearized PDFs | Supported |
| Encrypted PDFs (RC4, AES-128 — revisions 2-4) | Supported |
| Encrypted PDFs (AES-256 — AESV3, revisions 5-6) | Supported |
| Damaged cross-reference tables | Rebuilt from the file's objects (`xref_reconstructed` in the extraction quality) |
| Text extraction | Supported |
| CJK text (Korean, Chinese, Japanese) | Supported (Adobe CMap) |
| RTL text (Arabic, Hebrew) | Supported (BiDi) |
| CIDFont / ToUnicode CMap decoding | Supported |
| Replacement text (`/ActualText`) | Supported |
| Embedded TrueType font decoding | Supported |
| Multi-column layout detection | Supported (XY-Cut) |
| Table detection | Supported |
| Form fields (AcroForms) | Supported |
| Image extraction (JPEG, JP2) | Supported |
| Bookmarks/Outlines | Supported |
| Extraction quality diagnostics | Supported |
| Digital signatures | Metadata only |
| OCR (image-based PDFs) | Planned |

---

## Feature Flags

| Feature | Description | Default |
|---------|-------------|---------|
| `fast-parse` | Enable optimised nom-based PDF tokeniser | Yes |
| `refine` | Markdown shape-refinement pass (`RenderOptions::refine`) | Yes |
| `ai` | VLM image understanding and AI refine — see [AI-assisted extraction](#ai-assisted-extraction). Inert without an endpoint; adds an HTTP dependency | Yes |
| `ffi` | C-ABI foreign function interface | No |

```bash
cargo add unpdf --features ffi
```

---

## Benchmarks

<!-- benchmarks:start -->
On [opendataloader-bench](https://github.com/opendataloader-project/opendataloader-bench) (200 PDFs, official evaluator), unpdf 0.71.0 scores **0.918** overall (NID 0.937 · TEDS 0.899 · MHS 0.875), rank 5 of 24 engines compared (each at its newest version listed; the benchmark's own runs, outputs submitted to it and not merged, plus engines re-measured here), at 18.6 ms per page (AMD Ryzen 5 3500U with Radeon Vega Mobile Gfx (8 threads)). Details, speed against the engines measured on the same machine, olmOCR-Bench results and how to reproduce: [docs/BENCHMARKS.md](docs/BENCHMARKS.md).
<!-- benchmarks:end -->

## Performance

Measured speed (ms per page, on a named machine, next to the engines measured on the same machine) is in [docs/BENCHMARKS.md](docs/BENCHMARKS.md).

- Custom zero-dependency PDF parser (no external C libraries)
- Parallel page processing with Rayon
- Memory-efficient handling of large documents
- Streaming support for very large files

---

## License

MIT License - see [LICENSE](LICENSE) for details.

## Contributing

Contributions are welcome! Please feel free to submit a Pull Request.

## Related Projects

- [unhwp](https://github.com/iyulab/unhwp) - Korean HWP document extraction
- [undoc](https://github.com/iyulab/undoc) - Microsoft Office document extraction (DOCX, XLSX, PPTX)
