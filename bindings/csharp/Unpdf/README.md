# Unpdf

.NET bindings for [unpdf](https://github.com/iyulab/unpdf) - High-performance PDF content extraction to Markdown, text, and JSON.

## Installation

```bash
dotnet add package Unpdf
```

## Quick Start

The API is handle-based: parse once into an `UnpdfDocument`, query it, then dispose it.

```csharp
using Unpdf;

using var doc = UnpdfDocument.ParseFile("document.pdf");

// Markdown
Console.WriteLine(doc.ToMarkdown());

// Plain text
Console.WriteLine(doc.ToText());

// JSON
Console.WriteLine(doc.ToJson(compact: false));

// Metadata
Console.WriteLine($"Title: {doc.Title}");
Console.WriteLine($"Author: {doc.Author}");
Console.WriteLine($"Pages: {doc.SectionCount}");

// Native library version
Console.WriteLine(UnpdfDocument.Version);
```

Parse from memory instead of a path with `UnpdfDocument.ParseBytes(byte[])`.

## Advanced Usage

### Markdown options

```csharp
using var doc = UnpdfDocument.ParseFile("document.pdf");

var markdown = doc.ToMarkdown(new MarkdownOptions
{
    IncludeFrontmatter = true,
    PageMarkers = true,
    TableFallback = TableFallback.Html,
    MaxHeadingLevel = 3,
    Cleanup = null,          // no cleanup; the default is CleanupPreset.Standard
    Pages = new[] { 1, 2 },  // null (the default) renders every page
});
```

Every `MarkdownOptions` property reaches the native library and defaults to the library's own
value: `IncludeFrontmatter`, `EscapeSpecialChars` (on), `PageMarkers`, `Refine`,
`ImagePathPrefix`, `TableFallback` (`Markdown` · `Html` · `Repeat`), `MaxHeadingLevel` (1-6,
default 6), `PreserveLineBreaks`, `ListMarker` (default `'-'`), `Cleanup` (a `CleanupPreset`, or
`null` for none), `LineWidth` (0 = no wrapping) and `Pages`. A value the library cannot honour
throws `UnpdfException` with `UnpdfErrorKind.InvalidArgument`; a page the document does not have,
with `UnpdfErrorKind.PageOutOfRange`.

Markdown has no merged cells. With the default `TableFallback.Markdown` a merged cell's text is in
the first position it covers and the positions it covers are empty, so a value spanning columns —
a dimension spanning Min, Typ and Max — reads as the first of them. `TableFallback.Html` writes a
table with merged cells, or with a header of several rows, as an HTML table that keeps them; `ToJson` keeps them too.
`TableFallback.Repeat` writes a Markdown table with a merged cell's text in every position it covers,
so each row reads on its own -- for search indexes and retrieval chunks that take a row at a time.

### Per-page extraction

```csharp
using var doc = UnpdfDocument.ParseFile("document.pdf");

for (int page = 1; page <= doc.SectionCount; page++)
{
    Console.WriteLine(doc.PageToText(page));
}
```

### Detecting scanned (image-only) PDFs

Empty output can mean a scanned document, a genuinely blank page, or a parse
failure. The introspection surface tells them apart:

```csharp
using var doc = UnpdfDocument.ParseFile("scan.pdf");

// Document level
if (doc.GetExtractionQuality().IsScanPdf)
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
`TextOpCount > 0` — combine the check with `OcrTextSuppressed`, which flags pages
whose unreadable OCR layer was dropped.

### Handling failures

`UnpdfException.Kind` says why a call failed, so you can branch on the reason
instead of matching on `Message`:

```csharp
try
{
    using var doc = UnpdfDocument.ParseFile("document.pdf");
    Console.WriteLine(doc.ToMarkdown());
}
catch (UnpdfException e) when (e.Kind == UnpdfErrorKind.Encrypted)
{
    Console.WriteLine("Password required");
}
catch (UnpdfException e)
{
    Console.WriteLine($"Extraction failed ({e.Kind}): {e.Message}");
}
```

`UnpdfErrorKind` values are part of the native ABI: new reasons take new numbers and
existing ones are never renumbered, so treat an unrecognised value as a generic
failure. A failure raised by the managed wrapper rather than the native library
reports `UnpdfErrorKind.Other`.

### Embedded resources

Resource extraction is off by default (it bounds peak memory on large PDFs), so
`ResourceCount` is 0 and `GetResourceIds()` is empty unless you opt in:

```csharp
using var doc = UnpdfDocument.ParseFile(path, new ParseOptions
{
    ExtractResources = true,
    MinImageDimension = 0, // keep every image regardless of size; default 64 drops decorative ones
});

foreach (var id in doc.GetResourceIds())
{
    using var info = doc.GetResourceInfo(id); // page, width, height, mime_type, ...
    var data = doc.GetResourceData(id);
    // ...
}
```

Use `GetPageStats` instead of `ResourceCount` to detect image-only pages without
paying the extraction cost.

### Choosing pages and the AI pass

`Pages` parses only the pages listed (1-indexed); one the document does not have throws
`UnpdfException` with `UnpdfErrorKind.PageOutOfRange`:

```csharp
using var doc = UnpdfDocument.ParseFile(path, new ParseOptions { Pages = [1, 2, 3] });
```

`AiBaseUrl`, `AiApiKey` and `AiModel` (all three, or none) configure the AI pass that
describes images and re-reads pages whose text layer is unreadable; `AiImageScope` limits
it to the images on low-confidence pages. The native library in this package includes the
AI pass; an incomplete configuration throws `UnpdfException` naming what is missing, and a
native library built without the `ai` feature names the setting it cannot honour — neither
parses as if the setting were not there.

### Rendering a page

`RenderPage` paints a page of the parsed document to a PNG — the same page text extraction
reads, without reading the file again. Pick the pages to re-read from their statistics:

```csharp
using var doc = UnpdfDocument.ParseFile("report.pdf");
for (var n = 1; n <= doc.SectionCount; n++)
{
    if (doc.GetPageStats(n).ImageCoverage > 0.9)
    {
        var page = doc.RenderPage(n, new RenderPageOptions { Dpi = 150 });
        File.WriteAllBytes($"page{n}.png", page.Png);
        // page.Gaps counts what could not be painted (text in fonts that are not embedded
        // or are Type 3, some image codecs, inline images, shadings).
    }
}
```

`GetPageSize` reads a page's size in points as displayed, its `/Rotate` applied, without
painting, and `size.Pixels(dpi)` gives the pixels `RenderPage` paints at that `Dpi`.
`72f * edge / Math.Max(size.Width, size.Height)` is a candidate `Dpi` for a long edge of `edge`
pixels: rounding can land it a pixel off, so check it with `Pixels`.

## API Reference

### `UnpdfDocument`

| Member | Description |
|--------|-------------|
| `static UnpdfDocument ParseFile(string path, ParseOptions? options = null)` | Parse a PDF from disk. |
| `static UnpdfDocument ParseBytes(byte[] data, ParseOptions? options = null)` | Parse a PDF from memory. |
| `static UnpdfDocument OpenFile(string path, ParseOptions? options = null)` / `OpenBytes(byte[] data, ...)` | Open without extracting: content is extracted on first use; `PageCount`, `GetPageSize` and `RenderPage` never need it. |
| `int PageCount` | Pages in the page tree (every page, whatever `ParseOptions` selects); no extraction. |
| `PageSize GetPageSize(int pageNumber, PageRegion region = PageRegion.Crop)` | A page's `Width` and `Height` in points as `RenderPage` paints it; no extraction. `Pixels(float dpi)` gives its pixels at a `Dpi`. |
| `static string Version` | Native library version. |
| `string ToMarkdown(MarkdownOptions? options = null)` | Render the whole document as Markdown. |
| `string ToText()` | Render the whole document as plain text. |
| `string ToJson(bool compact = false)` | Render the whole document as JSON. |
| `string PlainText()` | Text without the render pipeline — faster, simpler output. |
| `string PageToMarkdown(int pageNumber, MarkdownOptions? options = null)` | Render one page (1-indexed). |
| `string PageToText(int pageNumber)` | Text of one page (1-indexed). |
| `string? Title` / `string? Author` | Document metadata, or `null` when unset. |
| `int SectionCount` | Number of pages. |
| `int ResourceCount` | Size of the extracted-resource inventory — see above. |
| `ExtractionQuality GetExtractionQuality()` | Document-level extraction diagnostics. |
| `PageStats GetPageStats(int pageNumber)` | Per-page content-stream operator counts. |
| `IReadOnlyList<TableText> GetTables(bool tsv = false)` | Every table as CSV (RFC 4180), or tab-separated — `Page`, `Index` (its place on the page, from 1) and `Text`. A merged cell's text is in its top-left position and the positions it covers are empty. |
| `string[] GetResourceIds()` | Ids in the resource inventory, in reading order — the same ids the rendered Markdown references (`page1_Im0.jpg`). |
| `JsonDocument? GetResourceInfo(string resourceId)` | Metadata for one resource. |
| `byte[]? GetResourceData(string resourceId)` | Raw bytes of one resource. |
| `void Dispose()` | Release the native handle. |

### `MarkdownOptions`

| Property | Type | Default | Description |
|----------|------|---------|-------------|
| `IncludeFrontmatter` | `bool` | `false` | Emit YAML frontmatter with document metadata |
| `EscapeSpecialChars` | `bool` | `false` | Escape Markdown special characters |
| `PageMarkers` | `bool` | `false` | Mark each page boundary with `<!-- page N -->` |

### `ExtractionQuality`

`CharCount`, `WordCount`, `ReplacementCharCount`, `Encrypted`, `IsScanPdf`,
`SuppressedOcrPages`, plus the structural-integrity signals below.

| Property | Meaning |
|----------|---------|
| `PagesIncomplete` | Pages are known to be missing from the output. The one property to branch on. |
| `DeclaredPageCount` | Page count the document declares, or `null` when that was unreadable too. |
| `UnresolvedPageNodes` | Unreadable page-tree *nodes* — non-zero means incomplete, **not** a count of lost pages. |
| `SkippedObjectCount` | Objects that could not be loaded. Most cost no page (fonts, annotations). |

A damaged PDF does not always fail: when the cross-reference table survives but the
objects it points at do not, parsing succeeds over a short page set. Check
`PagesIncomplete` before indexing or archiving — a page that silently never arrived is
indistinguishable from a page that never existed.

```csharp
using var doc = UnpdfDocument.ParseFile("document.pdf");
var quality = doc.GetExtractionQuality();
if (quality.PagesIncomplete)
    Console.WriteLine(
        $"incomplete: got {doc.SectionCount} page(s), " +
        $"document declares {quality.DeclaredPageCount}");
```

### `PageStats`

`Page`, `TextOpCount`, `ImageOpCount`, `FormOpCount`, `FillOpCount`,
`StrokeOpCount`, `OcrTextSuppressed`,
`SuppressedTextRuns`, `UndecodableContentStreams`. Text and images a page paints
through Form XObjects count as the page's own; `FormOpCount` counts the form paints.
`FillOpCount` counts path fills: many with no text operator can be glyphs drawn as
outlines. `StrokeOpCount` counts path strokes: a chart or a diagram drawn in lines has many.

`UnreadableFonts` says which fonts `SuppressedTextRuns` came from: a list of
`UnreadableFont` (`Name`, `Reason`, `Runs`, `Codes`), one per font and reason in order of first
loss (empty when nothing was discarded). `Name` is the font's `/BaseFont`, or its resource
name when it has none. `Reason` is `"composite_unresolved"` (a Type0/CID font whose codes
map to no text), `"binary_density"` (a simple font whose decode was binary noise) or
`"unmapped_codes"` (a font that draws glyphs for codes it gives no character, its text lost); treat any other value as a generic "unreadable". The `Runs` sum to
`SuppressedTextRuns`, the `Codes` to `SuppressedTextCodes`, so `"unmapped_codes"` entries,
whose glyphs the page may show, can be left out. `SuppressedTextCodes` counts the codes in the
discarded runs, whatever their rendering mode, to weigh the text lost against
`PaintedTextChars` and `InvisibleTextChars`. A simple font's code is a byte; a composite
font's is as long as its `/Encoding` makes it and counts only when its glyph advances; a
string the `/Encoding` cannot split counts none.
`UndecodedTextCodes` counts codes a composite font's `ToUnicode` and own data give no
character although their glyph advances, in runs that give other text.

How well the page was read: `Rotation` (its `/Rotate`), `ImageCoverage` (share of the
page painted by images, 0–1 — a full-page scan is near 1, a logo a few hundredths),
`BilevelImageCoverage` (the part of it that image masks, one-bit images and CCITT or JBIG2
coded images make up — a black-and-white scan, not a photograph), `RotatedTextRuns`,
`InvisibleTextChars` / `PaintedTextChars` (characters drawn in a
rendering mode that paints nothing, still counted when the OCR layer was dropped, and in
one that paints them), `MarginTextChars` (painted characters in the top or bottom tenth
of the page, where running heads and page numbers sit), `HiddenLayerTextChars` (text of layers the
document leaves off, left out unless `IncludeHiddenLayers` is set), `UnseenText` (text a
viewer does not show although it is in the page's text, each with its reason; `OmitUnseenText` leaves it
out of the text, except for the text layer of an image, `ImageLayer`), `ClippedTextRuns` (text the
clipping path hides), `BlankTextRuns` (runs that are only whitespace), `RuledGrids` /
`RuledTables` (ruling-line grids drawn vs. tables built from them), `ReadingRegions`,
`ColumnCount` and `AmbiguousLayoutRegions` (regions read across although their text
looked like two columns — where the reading order guessed).

### `UnpdfException`

`Message` plus `Kind` (`UnpdfErrorKind`) — see "Handling failures".

## License

MIT License
