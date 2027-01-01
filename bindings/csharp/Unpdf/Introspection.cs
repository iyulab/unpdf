using System.Text.Json.Serialization;

namespace Unpdf;

/// <summary>
/// Extraction quality diagnostics for a parsed document.
/// </summary>
/// <remarks>
/// Lets consumers tell <em>why</em> extraction produced little or no text:
/// <see cref="IsScanPdf"/> flags an image-only (scanned) document that needs OCR,
/// while <see cref="CharCount"/> == 0 without it points at a genuinely empty or
/// unsupported document. For page-level discrimination in mixed documents use
/// <see cref="UnpdfDocument.GetPageStats"/>.
/// </remarks>
public sealed class ExtractionQuality
{
    /// <summary>Total number of characters in the extracted text.</summary>
    [JsonPropertyName("char_count")]
    public long CharCount { get; init; }

    /// <summary>Total number of whitespace-delimited words.</summary>
    [JsonPropertyName("word_count")]
    public long WordCount { get; init; }

    /// <summary>Number of U+FFFD replacement characters (decoding failures).</summary>
    [JsonPropertyName("replacement_char_count")]
    public long ReplacementCharCount { get; init; }

    /// <summary>Whether the source PDF was encrypted.</summary>
    [JsonPropertyName("encrypted")]
    public bool Encrypted { get; init; }

    /// <summary>
    /// Whether the PDF appears to be a scanned image (no text layer).
    /// Detected by sampling content-stream operators across the first few pages:
    /// image draws present with no text-showing operators.
    /// </summary>
    [JsonPropertyName("is_scan_pdf")]
    public bool IsScanPdf { get; init; }

    /// <summary>Number of pages whose unreadable OCR text layer was dropped.</summary>
    [JsonPropertyName("suppressed_ocr_pages")]
    public long SuppressedOcrPages { get; init; }

    /// <summary>
    /// Number of text runs the font decoder could not read and discarded.
    /// <para>
    /// A run is one text string handed to the decoder — a <c>Tj</c> operand, or a
    /// single element of a <c>TJ</c> array. The decoder drops a run when the font's
    /// character codes cannot be resolved — emitting the raw bytes would produce
    /// mojibake rather than text. The dropped runs are content the document had and
    /// the output does not, so any non-zero value means the extraction is incomplete
    /// in a way no other property shows.
    /// </para>
    /// Counted in runs, not characters: the discarded text was never decoded, so its
    /// length is unknowable. Treat non-zero as "incomplete"; the magnitude only
    /// compares documents to each other.
    /// </summary>
    [JsonPropertyName("suppressed_text_runs")]
    public long SuppressedTextRuns { get; init; }

    /// <summary>
    /// Page content streams that could not be decoded whole.
    /// <para>
    /// Lenient parsing (the default) keeps what can be read: nothing of a stream that does
    /// not decode — an empty page when it was the page's only stream, which otherwise reads
    /// exactly like a blank page — and the decoded part of one whose compressed data stops
    /// before its end or fails its checksum. Any non-zero value means content is missing or
    /// wrong in an otherwise successful extraction. Strict parsing fails instead.
    /// </para>
    /// </summary>
    [JsonPropertyName("undecodable_content_streams")]
    public long UndecodableContentStreams { get; init; }

    /// <summary>
    /// Pages with text in a font whose data is damaged (see <see cref="PageStats.DamagedFonts"/>).
    /// Any non-zero value means text may be wrong or missing.
    /// </summary>
    [JsonPropertyName("damaged_font_pages")]
    public long DamagedFontPages { get; init; }

    /// <summary>
    /// Whether pages are known to be missing from the output.
    /// <para>
    /// <c>true</c> means the parser recovered what it could from a damaged document and
    /// some pages never made it — extraction "succeeded" over an incomplete page set.
    /// Check this before indexing or archiving: a page that silently never arrived is
    /// indistinguishable from a page that never existed.
    /// </para>
    /// Always <c>false</c> for intact documents, and unaffected by page-range selection.
    /// </summary>
    [JsonPropertyName("pages_incomplete")]
    public bool PagesIncomplete { get; init; }

    /// <summary>
    /// Page count the document declares (root <c>Pages</c> <c>/Count</c>), or <c>null</c>
    /// when that declaration was itself unreadable — which is a damage signal in its own
    /// right, reported via <see cref="UnresolvedPageNodes"/>.
    /// </summary>
    [JsonPropertyName("declared_page_count")]
    public long? DeclaredPageCount { get; init; }

    /// <summary>
    /// Page-tree nodes that could not be read, so their pages never reached the output.
    /// <para>
    /// Any non-zero value means the page set is incomplete. It is deliberately not a
    /// count of lost pages: one unusable intermediate node drops its whole subtree, so a
    /// single unresolved node can cost one page or a hundred. Do not surface it to users
    /// as "N pages lost".
    /// </para>
    /// </summary>
    [JsonPropertyName("unresolved_page_nodes")]
    public long UnresolvedPageNodes { get; init; }

    /// <summary>
    /// Objects the cross-reference table pointed at that could not be loaded. A damage
    /// indicator only — most skipped objects (fonts, annotations, metadata) cost no page,
    /// so this does not imply missing text. <see cref="PagesIncomplete"/> is the signal
    /// for lost content.
    /// </summary>
    [JsonPropertyName("skipped_object_count")]
    public long SkippedObjectCount { get; init; }

    /// <summary>
    /// The file's cross-reference table could not be used — cut short, offsets pointing where
    /// its objects are not, a damaged cross-reference stream — and was rebuilt from the
    /// objects in the file. The text read is what the file holds; a damaged file may hold less
    /// than it once did, so compare <see cref="DeclaredPageCount"/> with the pages extracted.
    /// </summary>
    [JsonPropertyName("xref_reconstructed")]
    public bool XrefReconstructed { get; init; }

    /// <summary>
    /// Embedded images recognized as image XObjects but not extractable in the current
    /// output format (an unsupported color space or bit depth), so they were dropped.
    /// <para>
    /// Distinguishes "this page has no image" from "this page has an image we couldn't
    /// materialize" — a resource inventory with zero entries looks the same either way
    /// unless this is checked.
    /// </para>
    /// </summary>
    [JsonPropertyName("unsupported_image_count")]
    public long UnsupportedImageCount { get; init; }

    /// <summary>
    /// Times VLM image understanding fell back to the non-AI result — a transport
    /// failure, a non-success status, a truncated or malformed response, or retries
    /// exhausted. The cause is not distinguished.
    /// <para>
    /// AI parse options must be configured for this to ever be non-zero, and extraction
    /// always succeeds regardless: a fallback lowers this count, it never turns the
    /// result into an error. Non-zero therefore means "the output is the non-AI result
    /// for N images", which is a quality signal rather than a failure.
    /// </para>
    /// The render-side AI refine pass is not counted here — it runs after this record is
    /// final and reports its own fallbacks through a warning log instead.
    /// </summary>
    [JsonPropertyName("ai_fallback_count")]
    public long AiFallbackCount { get; init; }
}

/// <summary>
/// Per-page content-stream operator statistics.
/// </summary>
/// <remarks>
/// <see cref="TextOpCount"/> == 0 with <see cref="ImageOpCount"/> &gt; 0 identifies an
/// image-only (scanned) page — OCR required. Both 0 means a blank page only when
/// <see cref="FillOpCount"/> and <see cref="StrokeOpCount"/> are 0 too: text drawn as
/// outlines shows and carries none.
/// <para>
/// A <em>searchable</em> scan (page image plus an invisible OCR text layer) reports
/// <see cref="TextOpCount"/> &gt; 0 — combine the check with <see cref="OcrTextSuppressed"/>,
/// which flags pages whose unreadable OCR layer was dropped.
/// </para>
/// </remarks>
public sealed class PageStats
{
    /// <summary>Page number (1-indexed).</summary>
    [JsonPropertyName("page")]
    public int Page { get; init; }

    /// <summary>The page's <c>/Rotate</c>: 0, 90, 180 or 270 degrees clockwise.</summary>
    [JsonPropertyName("rotation")]
    public int Rotation { get; init; }

    /// <summary>Number of text-showing operators (Tj/TJ/'/") on the page.</summary>
    [JsonPropertyName("text_op_count")]
    public uint TextOpCount { get; init; }

    /// <summary>
    /// Number of image paints on the page (<c>Do</c> of anything but a Form XObject, and
    /// inline images), including those inside the forms the page paints.
    /// </summary>
    [JsonPropertyName("image_op_count")]
    public uint ImageOpCount { get; init; }

    /// <summary>
    /// Number of Form XObject paints on the page. A form's content is part of the page —
    /// its text is in <see cref="TextOpCount"/>, its images in <see cref="ImageOpCount"/> —
    /// so this says how the page was assembled, not what it shows.
    /// </summary>
    [JsonPropertyName("form_op_count")]
    public uint FormOpCount { get; init; }

    /// <summary>
    /// Path-filling operators (<c>f</c>, <c>F</c>, <c>f*</c>, <c>B</c>, <c>B*</c>, <c>b</c>,
    /// <c>b*</c>), inside forms too. Many fills and no text operator can be glyphs drawn as
    /// filled outlines: text that shows but carries none.
    /// </summary>
    [JsonPropertyName("fill_op_count")]
    public uint FillOpCount { get; init; }

    /// <summary>
    /// Path-stroking operators (<c>S</c>, <c>s</c>, <c>B</c>, <c>B*</c>, <c>b</c>, <c>b*</c>),
    /// inside forms too; one that fills as well is in both counts. A chart or a diagram drawn
    /// in lines has many, and otherwise reads as a page of text.
    /// </summary>
    [JsonPropertyName("stroke_op_count")]
    public uint StrokeOpCount { get; init; }

    /// <summary>Whether this page's unreadable OCR text layer was dropped.</summary>
    [JsonPropertyName("ocr_text_suppressed")]
    public bool OcrTextSuppressed { get; init; }

    /// <summary>
    /// Number of text runs the font decoder could not read and discarded on this page.
    /// Same signal as <see cref="ExtractionQuality.SuppressedTextRuns"/>, broken down
    /// per page — the document-level total is the sum of this field across all pages.
    /// </summary>
    [JsonPropertyName("suppressed_text_runs")]
    public long SuppressedTextRuns { get; init; }

    /// <summary>
    /// The fonts behind <see cref="SuppressedTextRuns"/>: one entry per font and reason, in
    /// the order each first lost a run on this page. Empty when nothing was discarded. The
    /// <see cref="UnreadableFont.Runs"/> of all entries sum to <see cref="SuppressedTextRuns"/>.
    /// </summary>
    [JsonPropertyName("unreadable_fonts")]
    public IReadOnlyList<UnreadableFont> UnreadableFonts { get; init; } = System.Array.Empty<UnreadableFont>();

    /// <summary>
    /// Fonts whose text on this page was read with damaged data -- a <c>/ToUnicode</c>, an
    /// <c>/Encoding</c> CMap or a font program that does not decode, or whose compressed data is
    /// cut short or fails its checksum -- so may be wrong.
    /// </summary>
    [JsonPropertyName("damaged_fonts")]
    public IReadOnlyList<string> DamagedFonts { get; init; } = System.Array.Empty<string>();

    /// <summary>
    /// Codes in the runs counted by <see cref="SuppressedTextRuns"/>, whatever their rendering
    /// mode, to weigh the text lost against <see cref="PaintedTextChars"/> and
    /// <see cref="InvisibleTextChars"/>. A simple font's code is a byte; a composite font's is
    /// as long as its <c>/Encoding</c> makes it and counts only when its glyph advances; a
    /// string the <c>/Encoding</c> cannot split counts none. The
    /// <see cref="UnreadableFont.Codes"/> sum to it, so <c>unmapped_codes</c> entries, whose
    /// glyphs the page may show, can be left out.
    /// </summary>
    [JsonPropertyName("suppressed_text_codes")]
    public uint SuppressedTextCodes { get; init; }

    /// <summary>Codes a composite font's ToUnicode and own data give no character although their glyph advances, in runs that give other text.</summary>
    [JsonPropertyName("undecoded_text_codes")]
    public uint UndecodedTextCodes { get; init; }

    /// <summary>
    /// Content streams of this page that could not be decoded whole. This page's share of
    /// <see cref="ExtractionQuality.UndecodableContentStreams"/>.
    /// </summary>
    [JsonPropertyName("undecodable_content_streams")]
    public long UndecodableContentStreams { get; init; }

    /// <summary>
    /// Share of the page painted by images, 0 to 1: the union of the image paints'
    /// rectangles, clipped to what the page shows (its crop box and clipping paths). Tells a full-page scan (near 1) from a logo (a few
    /// hundredths) when both report one image paint.
    /// </summary>
    [JsonPropertyName("image_coverage")]
    public double ImageCoverage { get; init; }

    /// <summary>
    /// The part of <see cref="ImageCoverage"/> the bilevel images make up, 0 to 1: image
    /// masks, images of one bit per component, and CCITT or JBIG2 coded images. A
    /// black-and-white page scan is bilevel; a photograph is not.
    /// </summary>
    [JsonPropertyName("bilevel_image_coverage")]
    public double BilevelImageCoverage { get; init; }

    /// <summary>
    /// Text runs not set horizontally left to right (rotated, vertical or upside-down). The
    /// reading order treats them as horizontal, so their order may be wrong.
    /// </summary>
    [JsonPropertyName("rotated_text_runs")]
    public uint RotatedTextRuns { get; init; }

    /// <summary>
    /// Characters other than whitespace drawn in a rendering mode that paints nothing (3, or
    /// 7, which only adds to the clipping path, when nothing is painted inside that clip), as
    /// in the OCR layer of a searchable scan.
    /// Their text is extracted although nothing shows it, unless the OCR layer was dropped
    /// (<see cref="OcrTextSuppressed"/>), which leaves this count as it was.
    /// </summary>
    [JsonPropertyName("invisible_text_chars")]
    public uint InvisibleTextChars { get; init; }

    /// <summary>
    /// Characters other than whitespace drawn in a rendering mode that paints them.
    /// </summary>
    [JsonPropertyName("painted_text_chars")]
    public uint PaintedTextChars { get; init; }

    /// <summary>
    /// Painted characters whose baseline is in the top or bottom tenth of the page as shown
    /// (its /Rotate applied), where running heads and page numbers sit.
    /// </summary>
    [JsonPropertyName("margin_text_chars")]
    public uint MarginTextChars { get; init; }

    /// <summary>
    /// Non-whitespace Unicode scalar values removed by the page-number filters,
    /// including decorations. Saturates at <see cref="uint.MaxValue"/>.
    /// </summary>
    [JsonPropertyName("omitted_page_number_chars")]
    public uint OmittedPageNumberChars { get; init; }

    /// <summary>
    /// The page numbers left out of the text, each with what else its line says. Empty when
    /// none was.
    /// </summary>
    [JsonPropertyName("omitted_page_numbers")]
    public IReadOnlyList<OmittedPageNumber> OmittedPageNumbers { get; init; } = System.Array.Empty<OmittedPageNumber>();

    /// <summary>
    /// A link resource bound was reached or supported URI/text association was unresolved.
    /// Text and proven links remain; incomplete annotation reading or indexing clears links.
    /// </summary>
    [JsonPropertyName("link_annotations_incomplete")]
    public bool LinkAnnotationsIncomplete { get; init; }

    /// <summary>
    /// Text runs the clipping path or the page box hides entirely. Their text is left out.
    /// </summary>
    [JsonPropertyName("clipped_text_runs")]
    public uint ClippedTextRuns { get; init; }

    /// <summary>
    /// Non-whitespace characters of text in layers the document leaves off, which a viewer does
    /// not show. Left out unless <see cref="ParseOptions.IncludeHiddenLayers"/> is set.
    /// </summary>
    [JsonPropertyName("hidden_layer_text_chars")]
    public uint HiddenLayerTextChars { get; init; }

    /// <summary>
    /// Text a viewer does not show although it is in the page's text, with why, for the caller to
    /// judge. Text over an image, a shading or a pattern is not judged and never listed.
    /// </summary>
    [JsonPropertyName("unseen_text")]
    public IReadOnlyList<UnseenText> UnseenText { get; init; } = System.Array.Empty<UnseenText>();

    /// <summary>Text runs whose text is only whitespace.</summary>
    [JsonPropertyName("blank_text_runs")]
    public uint BlankTextRuns { get; init; }

    /// <summary>Ruling-line grids drawn on the page.</summary>
    [JsonPropertyName("ruled_grids")]
    public uint RuledGrids { get; init; }

    /// <summary>
    /// Tables built from the page's ruling-line grids. Fewer than <see cref="RuledGrids"/>
    /// means a drawn grid produced no table.
    /// </summary>
    [JsonPropertyName("ruled_tables")]
    public uint RuledTables { get; init; }

    /// <summary>Text regions the reading order read one after another.</summary>
    [JsonPropertyName("reading_regions")]
    public uint ReadingRegions { get; init; }

    /// <summary>
    /// The most text regions set side by side at any height: 1 for a single column, 2 for
    /// two columns, 0 for a page with no text.
    /// </summary>
    [JsonPropertyName("column_count")]
    public uint ColumnCount { get; init; }

    /// <summary>
    /// Regions read line by line across although their text looked like two columns —
    /// where the reading order had to guess.
    /// </summary>
    [JsonPropertyName("ambiguous_layout_regions")]
    public uint AmbiguousLayoutRegions { get; init; }
}

/// <summary>
/// Text of a page that a viewer does not show, with why.
/// </summary>
public sealed class UnseenText
{
    /// <summary>
    /// Why the text does not show. Known values: <c>invisible_mode</c> (drawn in a rendering mode
    /// that paints nothing; a scan's OCR layer is not listed), <c>transparent</c>, <c>tiny</c> (at
    /// most 1 point), <c>background_color</c> (in the color of a plain background) and
    /// <c>covered</c> (painted over with an opaque rectangle). Treat any
    /// other value as a generic "not seen".
    /// </summary>
    [JsonPropertyName("reason")]
    public string Reason { get; init; } = "";

    /// <summary>The text.</summary>
    [JsonPropertyName("text")]
    public string Text { get; init; } = "";

    /// <summary>
    /// Whether the text lies on an image, nearly all of whose text is unseen like it: the layer that
    /// makes a picture of text searchable. <see cref="ParseOptions.OmitUnseenText"/> keeps it.
    /// </summary>
    [JsonPropertyName("image_layer")]
    public bool ImageLayer { get; init; }
}

/// <summary>A page number left out of a page's text.</summary>
public sealed class OmittedPageNumber
{
    /// <summary>The number as the page writes it: <c>17</c>, <c>- 17 -</c>, <c>Page 17 of 20</c>.</summary>
    [JsonPropertyName("text")]
    public string Text { get; init; } = "";

    /// <summary>
    /// The other text on its line, which stays in the page: a running head or foot, or the label
    /// of a value taken for a page number. Empty when there is none.
    /// </summary>
    [JsonPropertyName("line")]
    public string Line { get; init; } = "";
}

/// <summary>
/// A font whose text runs were discarded on a page because its character codes could not
/// be turned into text. Lets a consumer say which font could not be read and why.
/// </summary>
public sealed class UnreadableFont
{
    /// <summary>
    /// The font's <c>/BaseFont</c> as written (a subset prefix such as <c>ABCDEF+</c> is
    /// kept), or its resource name in the page's <c>/Font</c> when it has no <c>/BaseFont</c>.
    /// </summary>
    [JsonPropertyName("name")]
    public string Name { get; init; } = "";

    /// <summary>
    /// Why the font's runs were discarded. Known values: <c>composite_unresolved</c> (a
    /// Type0/CID font whose codes map to no text), <c>binary_density</c> (a simple font
    /// whose decode was binary noise) and <c>unmapped_codes</c> (a font that draws glyphs
    /// for codes it gives no character, its text lost). More values may be added: treat
    /// an unknown one as a generic "unreadable".
    /// </summary>
    [JsonPropertyName("reason")]
    public string Reason { get; init; } = "";

    /// <summary>Text runs of this font discarded for this reason on the page.</summary>
    [JsonPropertyName("runs")]
    public long Runs { get; init; }

    /// <summary>
    /// Codes in those runs, as <see cref="PageStats.SuppressedTextCodes"/> counts them.
    /// </summary>
    [JsonPropertyName("codes")]
    public uint Codes { get; init; }
}

/// <summary>
/// One table of the document as delimited text — see <see cref="UnpdfDocument.GetTables"/>.
/// </summary>
public sealed class TableText
{
    /// <summary>The number of the page the table is on (1-indexed).</summary>
    [JsonPropertyName("page")]
    public int Page { get; init; }

    /// <summary>The table's place among that page's tables (from 1).</summary>
    [JsonPropertyName("index")]
    public int Index { get; init; }

    /// <summary>
    /// The table as CSV (RFC 4180), or tab-separated text: a merged cell's text in its
    /// top-left position and the positions it covers empty, records ended with CRLF.
    /// </summary>
    [JsonPropertyName("text")]
    public string Text { get; init; } = "";
}
