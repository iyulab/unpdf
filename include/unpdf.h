/**
 * unpdf - PDF content extraction library
 * C API Header
 *
 * Mirrors the C-ABI surface exported from src/ffi.rs (build with
 * `cargo build --release --features ffi`). The API is handle-based:
 * parse once into an UnpdfDocument*, query it, then free it.
 *
 * Memory rules:
 *  - Every char* returned by a function documented as "must be freed" is
 *    owned by the caller and released with unpdf_free_string().
 *  - Byte buffers from unpdf_get_resource_data() and unpdf_render_page() are
 *    released with unpdf_free_bytes().
 *  - Document handles are released with unpdf_free_document().
 *  - unpdf_version() / unpdf_last_error() return borrowed pointers —
 *    do not free them.
 */

#ifndef UNPDF_H
#define UNPDF_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/** Opaque handle to a parsed document. */
typedef struct UnpdfDocument UnpdfDocument;

/* Flags for unpdf_to_markdown / unpdf_page_to_markdown. A bit not defined here fails
   with UNPDF_ERROR_INVALID_ARGUMENT. */
#define UNPDF_FLAG_FRONTMATTER       1u
#define UNPDF_FLAG_ESCAPE_SPECIAL    2u  /* Accepted, no effect: escaping is the default (see NO_ESCAPE) */
/* Bit 4 is retired: it named a paragraph-spacing option that never reached the
   renderer. Retired bits are not reused; passing it yields the default rendering. */
#define UNPDF_FLAG_PAGE_MARKERS      8u
#define UNPDF_FLAG_REFINE           16u  /* Apply the shape-refinement pass; fails with
                                             UNPDF_ERROR_INVALID_ARGUMENT in a build
                                             without the `refine` feature */
#define UNPDF_FLAG_NO_ESCAPE        32u  /* Do not escape special Markdown characters */

/* Format selector for unpdf_to_json. */
#define UNPDF_JSON_PRETTY  0
#define UNPDF_JSON_COMPACT 1

/**
 * Classification returned by unpdf_last_error_kind(), so callers can branch on
 * why a call failed without parsing the error message.
 *
 * Values 1..18 mirror the library's own failure reasons one-to-one; values 100+
 * are raised at the FFI boundary and have no library-side counterpart. These
 * numbers are part of the ABI: a new reason takes the next free number and
 * existing ones are never renumbered, so treat an unrecognised value as a
 * generic failure rather than an error.
 */
typedef enum UnpdfErrorKind {
    UNPDF_ERROR_NONE                = 0,   /* last call succeeded */
    UNPDF_ERROR_OTHER               = 1,   /* no more specific classification */
    UNPDF_ERROR_IO                  = 2,
    UNPDF_ERROR_UNKNOWN_FORMAT      = 3,   /* not a valid PDF */
    UNPDF_ERROR_UNSUPPORTED_VERSION = 4,
    UNPDF_ERROR_PDF_PARSE           = 5,
    UNPDF_ERROR_ENCRYPTED           = 6,   /* password required */
    UNPDF_ERROR_INVALID_PASSWORD    = 7,
    UNPDF_ERROR_CORRUPTED           = 8,   /* malformed structure */
    UNPDF_ERROR_MISSING_OBJECT      = 9,
    UNPDF_ERROR_FONT_DECODE         = 10,
    UNPDF_ERROR_IMAGE_EXTRACT       = 11,
    UNPDF_ERROR_RENDER              = 12,
    UNPDF_ERROR_TEXT_EXTRACT        = 13,
    UNPDF_ERROR_PAGE_OUT_OF_RANGE   = 14,
    UNPDF_ERROR_INVALID_PAGE_RANGE  = 15,
    UNPDF_ERROR_RESOURCE_NOT_FOUND  = 16,
    UNPDF_ERROR_ENCODING            = 17,
    UNPDF_ERROR_RASTER_STOPPED      = 18,  /* painting stopped by its budget */

    UNPDF_ERROR_INVALID_ARGUMENT    = 100, /* null argument, or not valid UTF-8 */
    UNPDF_ERROR_PANIC               = 101, /* panic caught at the FFI boundary */
    UNPDF_ERROR_INVALID_OUTPUT      = 102  /* output holds an interior NUL byte */
} UnpdfErrorKind;

/**
 * Get the library version.
 * @return Statically allocated version string — do not free.
 */
const char* unpdf_version(void);

/**
 * Get the last error message for the calling thread.
 * @return Borrowed pointer valid until the next unpdf call on this thread,
 *         or NULL if no error is recorded. Do not free.
 */
const char* unpdf_last_error(void);

/**
 * Classify the last error for the calling thread.
 *
 * Written in lockstep with unpdf_last_error(): every call that records a message
 * records a kind, and a successful call clears both. Use this instead of matching
 * on message text — for example to tell UNPDF_ERROR_ENCRYPTED (ask for a password)
 * apart from UNPDF_ERROR_CORRUPTED (the file is damaged) when both surface to the
 * user as "extraction failed".
 *
 * @return An UnpdfErrorKind value, or UNPDF_ERROR_NONE if the last call succeeded.
 */
int unpdf_last_error_kind(void);

/**
 * Parse a document from a file path.
 * @param path UTF-8, null-terminated path.
 * @return Document handle, or NULL on error (see unpdf_last_error).
 *         Must be freed with unpdf_free_document.
 */
UnpdfDocument* unpdf_parse_file(const char* path);

/**
 * Parse a document from a byte buffer.
 * @param data Pointer to at least `len` bytes.
 * @param len  Buffer length in bytes.
 * @return Document handle, or NULL on error. Must be freed with
 *         unpdf_free_document.
 */
UnpdfDocument* unpdf_parse_bytes(const uint8_t* data, size_t len);

/**
 * Parse a document from a file path, with options.
 *
 * `options_json` is NULL (the defaults) or a JSON object whose fields are all optional;
 * an absent field keeps its default:
 *
 *   { "error_mode": "strict" | "lenient", "extract_text": bool,
 *     "extract_resources": bool, "min_image_dimension": number, "parallel": bool,
 *     "pages": "all" | { "range": { "from": n, "to": n } } | { "pages": [n, ...] },
 *     "password": string, "suppress_low_confidence_ocr": bool,
 *     "omit_running_heads": bool, "keep_unconfirmed_page_numbers": bool,
 *     "omit_unseen_text": bool, "include_hidden_layers": bool,
 *     "ai_base_url": string, "ai_api_key": string, "ai_model": string,
 *     "ai_image_scope": "all" | "low_confidence_pages_only" }
 *
 * The three ai_* credential fields go together. A field outside this schema fails with
 * UNPDF_ERROR_INVALID_ARGUMENT, as does an ai_* field in a build without the `ai`
 * feature -- the message names the field.
 *
 * @param path UTF-8, null-terminated path.
 * @param options_json UTF-8, null-terminated JSON, or NULL.
 * @return Document handle, or NULL on error -- malformed options_json included
 *         (UNPDF_ERROR_INVALID_ARGUMENT). Must be freed with unpdf_free_document.
 */
UnpdfDocument* unpdf_parse_file_with_options(const char* path, const char* options_json);

/**
 * Parse a document from a byte buffer, with options.
 * Same `options_json` contract as unpdf_parse_file_with_options().
 * @param data Pointer to at least `len` bytes.
 * @param len  Buffer length in bytes.
 * @param options_json UTF-8, null-terminated JSON, or NULL.
 * @return Document handle, or NULL on error. Must be freed with
 *         unpdf_free_document.
 */
UnpdfDocument* unpdf_parse_bytes_with_options(const uint8_t* data, size_t len,
                                              const char* options_json);

/**
 * Open a document from a file path, with options, without extracting it.
 * Opening reads the file's structure (and decrypts it with a `password`); the
 * content is extracted the first time something asks for it, with these options.
 * unpdf_page_count(), unpdf_page_size() and unpdf_render_page() never need it.
 * Same `options_json` contract as unpdf_parse_file_with_options().
 * @return Document handle, or NULL on error. Must be freed with
 *         unpdf_free_document.
 */
UnpdfDocument* unpdf_open_file_with_options(const char* path, const char* options_json);

/**
 * Open a document from a byte buffer, with options, without extracting it.
 * See unpdf_open_file_with_options().
 * @return Document handle, or NULL on error. Must be freed with
 *         unpdf_free_document.
 */
UnpdfDocument* unpdf_open_bytes_with_options(const uint8_t* data, size_t len,
                                             const char* options_json);

/** Free a document handle. Safe to call with NULL. */
void unpdf_free_document(UnpdfDocument* doc);

/**
 * Convert the document to Markdown.
 * @param flags Bitwise OR of UNPDF_FLAG_* values.
 * @return Markdown string (must be freed with unpdf_free_string), or NULL.
 */
char* unpdf_to_markdown(const UnpdfDocument* doc, uint32_t flags);

/**
 * Convert the document to Markdown, with options.
 *
 * Reaches every rendering setting, where the flag bitmask reaches four, and is the only
 * way to pass the AI refine pass its credentials. `options_json` is NULL (the defaults)
 * or a JSON object whose fields are all optional:
 *
 *   { "image_path_prefix": string, "table_fallback": "markdown" | "html" | "repeat",
 *     "max_heading_level": number, "include_frontmatter": bool,
 *     "preserve_line_breaks": bool, "list_marker": string (one character),
 *     "escape_special_chars": bool,
 *     "cleanup_preset": "none" | "minimal" | "standard" | "aggressive", "refine": bool,
 *     "line_width": number, "page_markers": "none" | "comment",
 *     "pages": "all" | { "range": { "from": n, "to": n } } | { "pages": [n, ...] },
 *     "ai_refine": { "base_url": string, "api_key": string, "model": string,
 *                    "instructions": string } }
 *
 * cleanup_preset defaults to "standard"; "none" turns the cleanup off. A field outside
 * this schema fails with UNPDF_ERROR_INVALID_ARGUMENT. So does asking for a pass this
 * build does not include: "refine": true without the `refine` feature, "ai_refine"
 * without the `ai` feature. `pages` must name pages of the document: a listed page it
 * does not have, or a range none of its pages fall in, fails with
 * UNPDF_ERROR_PAGE_OUT_OF_RANGE; a range ending before it starts, with
 * UNPDF_ERROR_INVALID_PAGE_RANGE.
 *
 * @param options_json UTF-8, null-terminated JSON, or NULL.
 * @return Markdown string (must be freed with unpdf_free_string), or NULL on error --
 *         malformed options_json included.
 */
char* unpdf_to_markdown_with_options(const UnpdfDocument* doc, const char* options_json);

/** Convert the document to plain text. Free with unpdf_free_string. */
char* unpdf_to_text(const UnpdfDocument* doc);

/**
 * Convert the document to JSON.
 * @param format UNPDF_JSON_PRETTY or UNPDF_JSON_COMPACT.
 * @return JSON string (must be freed with unpdf_free_string), or NULL.
 */
char* unpdf_to_json(const UnpdfDocument* doc, int format);

/** Get the plain text content. Free with unpdf_free_string. */
char* unpdf_plain_text(const UnpdfDocument* doc);

/** Number of sections (pages), or -1 on error. */
int unpdf_section_count(const UnpdfDocument* doc);

/**
 * Number of pages in the document's page tree — every page, whatever `pages`
 * selects for extraction (unpdf_section_count counts the pages extracted).
 * Needs no extraction. -1 on error.
 */
int unpdf_page_count(const UnpdfDocument* doc);

/**
 * Number of extracted resources (images), or -1 on error.
 *
 * Counts the resource inventory, which is populated only when parsing runs
 * with resource extraction enabled. The FFI parse entry points use default
 * options where resource extraction is OFF (since 0.4.0), so this returns 0
 * for documents parsed through this API. It is NOT a count of images
 * referenced by page content streams — use unpdf_page_stats for that.
 */
int unpdf_resource_count(const UnpdfDocument* doc);

/** Document title, or NULL if absent. Free with unpdf_free_string. */
char* unpdf_get_title(const UnpdfDocument* doc);

/** Document author, or NULL if absent. Free with unpdf_free_string. */
char* unpdf_get_author(const UnpdfDocument* doc);

/**
 * Extraction quality diagnostics as a JSON object.
 *
 * Fields: char_count, word_count, replacement_char_count, encrypted,
 * is_scan_pdf, suppressed_ocr_pages, suppressed_text_runs,
 * undecodable_content_streams, pages_incomplete, declared_page_count,
 * unresolved_page_nodes, skipped_object_count, unsupported_image_count,
 * ai_fallback_count.
 * `is_scan_pdf` is true when sampled pages draw images with no text-showing
 * operators — the document-level "scanned document, OCR required" signal.
 * For page-level discrimination (mixed documents) use unpdf_page_stats.
 *
 * pages_incomplete is true when the document was damaged and pages are missing
 * from the output — parsing "succeeded" over a short page set, which is
 * otherwise indistinguishable from a genuinely shorter document. Compare
 * declared_page_count (the document's own /Count, null when unreadable) with
 * unpdf_section_count. unresolved_page_nodes counts unreadable page-tree
 * *nodes*, not lost pages: one unusable node drops its whole subtree, so treat
 * any non-zero value as "incomplete" and nothing more. skipped_object_count is
 * a damage indicator only — most skipped objects cost no page.
 * unsupported_image_count counts embedded images recognized as image XObjects
 * but dropped because their color space or bit depth isn't extractable —
 * distinguishes "no image" from "image present but couldn't be extracted".
 * undecodable_content_streams counts page content streams that could not be
 * decoded whole; lenient parsing keeps what can be read (nothing of a stream
 * that does not decode, the decoded part of one whose compressed data stops
 * before its end or fails its checksum), so any non-zero value means content
 * is missing or wrong in an otherwise successful extraction.
 *
 * Fields are only ever added here, never removed or renamed; a consumer that
 * parses this JSON should ignore unknown fields.
 *
 * @return JSON string (must be freed with unpdf_free_string), or NULL.
 */
char* unpdf_get_extraction_quality(const UnpdfDocument* doc);

/**
 * Per-page statistics as a JSON object:
 * {"page":N,"rotation":N,"text_op_count":N,"image_op_count":N,"form_op_count":N,
 *  "fill_op_count":N,"stroke_op_count":N,"ocr_text_suppressed":bool,"suppressed_text_runs":N,
 *  "suppressed_text_codes":N,"undecoded_text_codes":N,
 *  "undecodable_content_streams":N,"image_coverage":F,"bilevel_image_coverage":F,
 *  "rotated_text_runs":N,
 *  "invisible_text_chars":N,"painted_text_chars":N,"margin_text_chars":N,
 *  "omitted_page_number_chars":N,"omitted_page_numbers":[{"text":S,"line":S}],
 *  "link_annotations_incomplete":bool,
 *  "clipped_text_runs":N,"hidden_layer_text_chars":N,"blank_text_runs":N,
 *  "ruled_grids":N,"ruled_tables":N,
 *  "reading_regions":N,"column_count":N,"ambiguous_layout_regions":N}
 *
 * suppressed_text_runs and undecodable_content_streams are this page's share
 * of the document-level counts of the same name in
 * unpdf_get_extraction_quality. suppressed_text_codes counts the codes in the
 * discarded runs, whatever their rendering mode, to weigh the text lost against
 * painted_text_chars and invisible_text_chars. A simple font's code is a byte;
 * a composite font's is as long as its /Encoding makes it and counts only when
 * its glyph advances; a string the /Encoding cannot split counts none.
 * undecoded_text_codes counts codes a composite font's ToUnicode and own data
 * give no character although their glyph advances, in runs that give other
 * text.
 *
 * text_op_count counts text-showing operators (Tj/TJ/'/"); image_op_count
 * counts image paints (Do of anything but a Form XObject, and inline images);
 * form_op_count counts Form XObject paints. All include what the forms a page
 * paints hold. text, image, fill and stroke 0 -> blank page. text 0 with
 * image > 0 -> image-only (scanned) page, OCR required. fill_op_count counts
 * path-filling operators (f/F/f*/B/B*/b/b*): many with no text operator can be
 * glyphs drawn as filled outlines, text that shows but carries none.
 * stroke_op_count counts path-stroking operators (S/s/B/B*/b/b*), so one that
 * fills as well is in both counts: a chart or a diagram drawn in lines has many.
 *
 * Note: a *searchable* scan (page image plus an invisible OCR text layer)
 * reports text_op_count > 0 — combine with ocr_text_suppressed to detect
 * scans whose OCR layer was dropped as unreadable.
 *
 * rotation is the page's /Rotate (0, 90, 180, 270 degrees clockwise).
 * image_coverage is the share of the page painted by images (0 to 1).
 * bilevel_image_coverage is the part of it the bilevel images make up (0 to 1):
 * image masks, images of one bit per component, and CCITT or JBIG2 coded images.
 * rotated_text_runs counts text not set horizontally left to right.
 * invisible_text_chars / painted_text_chars count characters other than
 * whitespace drawn in a rendering mode that paints nothing (3, or 7 with nothing
 * painted inside its clip) and in one that paints them. Invisible text is extracted although nothing shows it,
 * unless ocr_text_suppressed dropped it, which leaves the count as it was.
 * margin_text_chars counts the painted ones whose baseline is in the top or
 * bottom tenth of the page as shown (its /Rotate applied), where running
 * heads and page numbers sit.
 * omitted_page_number_chars counts non-whitespace Unicode scalar values removed
 * by the page-number filters, including decorations; saturates at UINT32_MAX.
 * omitted_page_numbers lists them: the number as the page writes it, and the
 * other text on its line, which stays in the page ("" when there is none). A
 * line that is the label of a value shows a value taken for a page number.
 * link_annotations_incomplete means a link bound was reached or supported URI/text
 * association was unresolved: text and proven links remain, unless incomplete
 * annotation reading or indexing made their overlap priority unknown.
 * clipped_text_runs counts text runs the clipping path or the page box hides
 * entirely, left out; hidden_layer_text_chars, characters of text in layers the
 * document leaves off, left out unless include_hidden_layers is set;
 * blank_text_runs, text runs that are only whitespace.
 * unseen_text lists text a viewer does not show although it is in the page's
 * text, with why: "invisible_mode" (a scan's OCR layer is not listed),
 * "transparent", "tiny" (at most 1 point), "covered" (by a box painted over it)
 * or "background_color" (on a plain background; text over an image, a shading or a pattern is not judged).
 * image_layer is true for the text layer of an image on the page, which may say
 * what the image shows. With omit_unseen_text the rest is left out of the text.
 * ruled_grids / ruled_tables: ruling-line grids drawn, tables built from them.
 * reading_regions: text regions read one after another; column_count: the
 * most of them side by side at any height; ambiguous_layout_regions: regions
 * read across although their text looked like two columns.
 *
 * @param page_number 1-indexed page number.
 * @return JSON string (must be freed with unpdf_free_string), or NULL if the
 *         page is out of range.
 */
char* unpdf_page_stats(const UnpdfDocument* doc, int page_number);

/**
 * Every table of the document as delimited text, in reading order, as a JSON
 * array of {"page","index","text"}: the page's number, the table's place among
 * that page's tables (from 1), and the table as CSV (RFC 4180) — tab-separated
 * when tsv is non-zero. A merged cell's text is in its top-left position and
 * the positions it covers are empty; records end with CRLF.
 * @return JSON string (must be freed with unpdf_free_string), "[]" when the
 *         document has no tables, or NULL on error.
 */
char* unpdf_tables(const UnpdfDocument* doc, int tsv);

/**
 * What the output leaves out, as a JSON array of
 * {"reason","unit","count","lost","option"}: text in layers the document
 * leaves off or outside the page, page numbers, and what could not be read:
 * fonts, damaged content, images in an unsupported form. "lost" is true where
 * the document shows it and it could not be read; "option" names the option
 * that decides it, or is null. An array without entries means that nothing is
 * known to be missing. Treat a "reason" or "unit" you do not know as a generic
 * "left out".
 *
 * @param doc Document handle
 * @return JSON string or NULL on error. Must be freed with unpdf_free_string().
 */
char* unpdf_omissions(const UnpdfDocument* doc);

/**
 * All resource IDs as a JSON array of strings.
 * @return JSON string (must be freed with unpdf_free_string), or NULL.
 */
char* unpdf_get_resource_ids(const UnpdfDocument* doc);

/**
 * Resource metadata as JSON (without binary data).
 * @param resource_id UTF-8, null-terminated resource ID.
 * @return JSON string (must be freed with unpdf_free_string), or NULL if the
 *         resource is not found.
 */
char* unpdf_get_resource_info(const UnpdfDocument* doc, const char* resource_id);

/**
 * Resource binary data.
 * @param resource_id UTF-8, null-terminated resource ID.
 * @param out_len Receives the buffer length in bytes.
 * @return Byte buffer (must be freed with unpdf_free_bytes), or NULL.
 */
uint8_t* unpdf_get_resource_data(const UnpdfDocument* doc,
                                 const char* resource_id,
                                 size_t* out_len);

/**
 * A page's size before it is painted: {"width":F,"height":F} in points (1/72
 * inch), the page as unpdf_render_page() paints `region` of it, its /Rotate
 * applied; unpdf_page_pixels() gives the pixels a dpi paints it in. Needs no
 * extraction.
 *
 * @param page_number 1-indexed page number.
 * @param region NULL or "crop" (what a viewer shows), or "media" (the whole
 *        sheet).
 * @return JSON string (must be freed with unpdf_free_string), or NULL on error
 *         (PageOutOfRange, Render for a box too large for a finite size,
 *         InvalidArgument).
 */
char* unpdf_page_size(const UnpdfDocument* doc, int page_number, const char* region);

/**
 * The pixels unpdf_render_page() paints a page of `width` x `height` points
 * (from unpdf_page_size()) in at `dpi`, by the arithmetic painting sizes its
 * bitmap with: each side points * (dpi / 72) in float, rounded half away from
 * zero, at least 1. That can be a pixel off exact arithmetic (396 points at 93
 * dpi paint 511 pixels), so dpi = 72 * edge / points is only a candidate for a
 * side of `edge` pixels, to check here before painting.
 *
 * @param out_width Receives the width in pixels.
 * @param out_height Receives the height in pixels.
 * @return 0, or -1 when out_width or out_height is NULL (InvalidArgument).
 */
int unpdf_page_pixels(float width, float height, float dpi,
                      uint32_t* out_width, uint32_t* out_height);

/**
 * Render a page to a PNG, painted from the content the document was parsed
 * from (the handle keeps the parser — no second read of the file).
 *
 * Anything the renderer cannot paint yet (text in fonts that are not embedded
 * and have no stand-in, some image codecs, mesh shadings) is left out and
 * counted in out_info; the rest of the page is painted.
 *
 * @param page_number 1-indexed page number.
 * @param options_json NULL, or {"dpi": 150, "region": "crop" | "media",
 *        "max_work": N, "fallback_fonts": ["path", ...]}. max_work bounds the work painting may take, in the
 *        pixels each step is charged (see PdfParser::render_page_with); past it
 *        painting stops and the call fails with RasterStopped. Default unbounded.
 *        fallback_fonts are TrueType or OpenType files (of a collection, its first
 *        font) for text whose own font is not in the file and which no standard face
 *        can show, such as Korean: the first that has the character paints it. A file
 *        that cannot be used fails the call with InvalidArgument. Fonts installed on
 *        the machine are not looked for.
 * @param out_len Receives the PNG length in bytes.
 * @param out_info NULL, or receives {"width":N,"height":N,"gaps":{"text_runs":N,
 *        "images":N,"inline_images":N,"shadings":N,"soft_masks":N,
 *        "undecodable_content_streams":N,"colors":N,"annotations":N},
 *        "substituted_text_runs":N} (must be freed with unpdf_free_string).
 * @return PNG bytes (must be freed with unpdf_free_bytes), or NULL on error
 *         (PageOutOfRange, Render, RasterStopped, InvalidArgument).
 */
uint8_t* unpdf_render_page(const UnpdfDocument* doc,
                           int page_number,
                           const char* options_json,
                           size_t* out_len,
                           char** out_info);

/**
 * Convert a single page to Markdown.
 * @param page_num 1-indexed page number.
 * @param flags Bitwise OR of UNPDF_FLAG_* values.
 * @return Markdown string (must be freed with unpdf_free_string), or NULL.
 */
char* unpdf_page_to_markdown(const UnpdfDocument* doc, int page_num, uint32_t flags);

/**
 * Get plain text of a single page.
 * @param page_num 1-indexed page number.
 * @return Text string (must be freed with unpdf_free_string), or NULL.
 */
char* unpdf_page_to_text(const UnpdfDocument* doc, int page_num);

/** Free a string allocated by the library. Safe to call with NULL. */
void unpdf_free_string(char* s);

/** Free a byte buffer allocated by the library. */
void unpdf_free_bytes(uint8_t* data, size_t len);

#ifdef __cplusplus
}
#endif

#endif /* UNPDF_H */
