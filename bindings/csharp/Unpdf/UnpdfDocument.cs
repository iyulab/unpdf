using System;
using System.Collections.Generic;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;

namespace Unpdf;

/// <summary>
/// How a table Markdown cannot express (merged cells, a header of several rows) is written.
/// </summary>
public enum TableFallback
{
    /// <summary>
    /// A Markdown table (the default), every row as wide as the table: a merged cell's text is
    /// in the first position it covers and the positions it covers are empty. A reader of the
    /// Markdown cannot tell a value spanning columns (a dimension spanning Min, Typ and Max)
    /// from a value in the first of them; <see cref="Html"/> keeps the spans, as the JSON does.
    /// </summary>
    Markdown,

    /// <summary>
    /// An HTML table for a table with merged cells, which keep their rowspan and colspan, or with
    /// a header of several rows; any other stays a Markdown table.
    /// </summary>
    Html,

    /// <summary>
    /// A Markdown table in which a merged cell's text is in every position it covers, across
    /// rows and columns, so each row reads on its own. A table without merged cells is written
    /// as with <see cref="Markdown"/>.
    /// </summary>
    Repeat,
}

/// <summary>
/// The configurations of the cleanup pipeline run over the rendered Markdown.
/// </summary>
public enum CleanupPreset
{
    /// <summary>Unicode normalization only.</summary>
    Minimal,

    /// <summary>Every stage (the default).</summary>
    Standard,

    /// <summary>Every stage, removing headers and footers more eagerly.</summary>
    Aggressive,
}

/// <summary>
/// Options for markdown rendering. Every property reaches the native library, and the
/// defaults are the library's own.
/// </summary>
/// <remarks>
/// A value the library cannot honour — a <see cref="MaxHeadingLevel"/> outside 1-6, a
/// <see cref="ListMarker"/> that is not one character — throws
/// <see cref="UnpdfException"/> with <see cref="UnpdfErrorKind.InvalidArgument"/>; a page in
/// <see cref="Pages"/> the document does not have throws it with
/// <see cref="UnpdfErrorKind.PageOutOfRange"/>.
/// </remarks>
public class MarkdownOptions
{
    /// <summary>
    /// Include YAML frontmatter with document metadata.
    /// </summary>
    public bool IncludeFrontmatter { get; set; } = false;

    /// <summary>
    /// Escape special markdown characters, so text that reads as Markdown syntax stays text.
    /// Default: <see langword="true"/>, as in the Rust API.
    /// </summary>
    public bool EscapeSpecialChars { get; set; } = true;

    /// <summary>
    /// Mark each page boundary with an HTML comment (<c>&lt;!-- page N --&gt;</c>).
    /// </summary>
    public bool PageMarkers { get; set; } = false;

    /// <summary>
    /// Apply the lossless, idempotent markdown shape-refinement pass (table
    /// shape, ordered-list numbering, link/image paths, frontmatter, section
    /// anchors) after rendering. Default: <see langword="false"/>.
    /// </summary>
    public bool Refine { get; set; } = false;

    /// <summary>
    /// Prefix of the image paths written in the Markdown. Default: empty.
    /// </summary>
    public string ImagePathPrefix { get; set; } = "";

    /// <summary>
    /// How a table Markdown cannot express is written. Default: <see cref="Unpdf.TableFallback.Markdown"/>.
    /// </summary>
    public TableFallback TableFallback { get; set; } = TableFallback.Markdown;

    /// <summary>
    /// The deepest heading level written (1-6); deeper headings take this level. Default: 6.
    /// </summary>
    public int MaxHeadingLevel { get; set; } = 6;

    /// <summary>
    /// Keep line breaks inside paragraphs. Default: <see langword="false"/> (lines are joined).
    /// </summary>
    public bool PreserveLineBreaks { get; set; } = false;

    /// <summary>
    /// The character that marks an unordered list item. Default: <c>'-'</c>.
    /// </summary>
    public char ListMarker { get; set; } = '-';

    /// <summary>
    /// The cleanup run over the output, or <see langword="null"/> for none.
    /// Default: <see cref="CleanupPreset.Standard"/>.
    /// </summary>
    public CleanupPreset? Cleanup { get; set; } = CleanupPreset.Standard;

    /// <summary>
    /// Wrap lines longer than this many characters; 0 (the default) does not wrap.
    /// </summary>
    public uint LineWidth { get; set; } = 0;

    /// <summary>
    /// The pages rendered (1-indexed), or <see langword="null"/> (the default) for every page.
    /// </summary>
    public IReadOnlyList<int>? Pages { get; set; }

    /// <summary>
    /// The options as <c>unpdf_to_markdown_with_options</c> reads them — every property.
    /// <paramref name="pages"/>, when given, replaces <see cref="Pages"/>.
    /// </summary>
    internal string ToJson(IReadOnlyList<int>? pages = null)
    {
        var selected = pages ?? Pages;
        var payload = new MarkdownOptionsPayload
        {
            ImagePathPrefix = ImagePathPrefix,
            TableFallback = TableFallback switch
            {
                TableFallback.Markdown => "markdown",
                TableFallback.Html => "html",
                TableFallback.Repeat => "repeat",
                _ => throw new ArgumentOutOfRangeException(nameof(TableFallback)),
            },
            MaxHeadingLevel = MaxHeadingLevel,
            IncludeFrontmatter = IncludeFrontmatter,
            PreserveLineBreaks = PreserveLineBreaks,
            ListMarker = ListMarker.ToString(),
            EscapeSpecialChars = EscapeSpecialChars,
            CleanupPreset = Cleanup switch
            {
                null => "none",
                CleanupPreset.Minimal => "minimal",
                CleanupPreset.Standard => "standard",
                CleanupPreset.Aggressive => "aggressive",
                _ => throw new ArgumentOutOfRangeException(nameof(Cleanup)),
            },
            Refine = Refine,
            LineWidth = LineWidth,
            PageMarkers = PageMarkers ? "comment" : "none",
            Pages = selected is null ? null : new PageListPayload { Pages = selected.ToArray() },
        };
        return JsonSerializer.Serialize(payload, UnpdfJsonContext.Default.MarkdownOptionsPayload);
    }
}

/// <summary>
/// Which images the AI pass describes (<see cref="ParseOptions.AiImageScope"/>).
/// </summary>
public enum AiImageScope
{
    /// <summary>Every extracted image.</summary>
    All,
    /// <summary>Only the images on pages whose text layer reads as low confidence.</summary>
    LowConfidencePagesOnly,
}

/// <summary>
/// Options for parsing a document.
/// </summary>
/// <remarks>
/// Every property is nullable; a property left <see langword="null"/> keeps unpdf's own
/// default for that setting rather than overriding it. Passed to the native library as a
/// JSON payload — see the Rust <c>ffi::FfiParseOptions</c> docs for the schema this mirrors.
/// </remarks>
public class ParseOptions
{
    /// <summary>Fail on any parse error instead of skipping invalid content and continuing. Default: lenient (<see langword="false"/>).</summary>
    public bool? Strict { get; set; }

    /// <summary>
    /// Extract the text content of each page. Default: <see langword="true"/>. Set it to
    /// <see langword="false"/> for structure only — every page is still produced, carrying
    /// its number and dimensions, with none of its content blocks. It is independent of
    /// <see cref="ExtractResources"/>.
    /// </summary>
    public bool? ExtractText { get; set; }

    /// <summary>
    /// Extract embedded resources (images) so <see cref="UnpdfDocument.ResourceCount"/>,
    /// <see cref="UnpdfDocument.GetResourceIds"/>, etc. are populated. Off by default — a
    /// large PDF loading every embedded image into memory is the largest peak-memory vector
    /// in this library. See <see cref="MinImageDimension"/> to also tune which images count.
    /// </summary>
    public bool? ExtractResources { get; set; }

    /// <summary>
    /// Minimum pixel width/height for an extracted image to be kept — images below this on
    /// either axis are dropped as decorative (logos, rule lines, tracking pixels). Default:
    /// 64. Set to 0 to keep every image regardless of size.
    /// </summary>
    public uint? MinImageDimension { get; set; }

    /// <summary>Use parallel (multi-threaded) page processing. Default: <see langword="true"/>.</summary>
    public bool? Parallel { get; set; }

    /// <summary>Password for encrypted documents.</summary>
    public string? Password { get; set; }

    /// <summary>
    /// Drop an invisible OCR text layer whose recognized text is not readable, rather than
    /// keeping the raw (often garbled) layer. Default: <see langword="true"/>.
    /// </summary>
    public bool? SuppressLowConfidenceOcr { get; set; }

    /// <summary>
    /// Omit a page's running heads and feet (the title, volume or date set in its top and
    /// bottom margin), judged from that page's own layout; a footnote is kept. For a pipeline
    /// that handles one page at a time. Default: <see langword="false"/>.
    /// </summary>
    public bool? OmitRunningHeads { get; set; }

    /// <summary>
    /// Whether to keep a number at the top or foot of a page, with text on its line, that no other
    /// page of the document confirms as a page number. In a document of one page nothing tells
    /// <c>Total 1250</c> from <c>Annual Report 17</c>; for an invoice a page number too many costs
    /// less than a missing total. A number alone on its line is a page number either way.
    /// Default: <c>false</c>.
    /// </summary>
    public bool? KeepUnconfirmedPageNumbers { get; set; }

    /// <summary>
    /// Leave out the text a viewer does not show, which <see cref="PageStats.UnseenText"/> lists
    /// with why. It is taken out before paragraphs and tables are made; the list stays. The text
    /// layer of a scan, and of an image on the page (<see cref="UnseenText.ImageLayer"/>), is kept:
    /// what it says is seen, in the image. Default: <see langword="false"/>.
    /// </summary>
    public bool? OmitUnseenText { get; set; }

    /// <summary>
    /// Read the layers (optional content) the document leaves off as if they were on. By default
    /// they are left out, as a viewer does not show them when it opens the file, and
    /// <see cref="PageStats.HiddenLayerTextChars"/> counts their text.
    /// Default: <see langword="false"/>.
    /// </summary>
    public bool? IncludeHiddenLayers { get; set; }

    /// <summary>
    /// The pages parsed (1-indexed), or <see langword="null"/> (the default) for every page.
    /// A page the document does not have throws <see cref="UnpdfException"/> with
    /// <see cref="UnpdfErrorKind.PageOutOfRange"/>.
    /// </summary>
    public IReadOnlyList<int>? Pages { get; set; }

    /// <summary>
    /// The OpenAI-compatible endpoint of the AI pass, which describes images and re-reads
    /// pages whose text layer is unreadable. Set it with <see cref="AiApiKey"/> and
    /// <see cref="AiModel"/> — all three or none. Needs a native library built with the
    /// <c>ai</c> feature; without it, parsing throws <see cref="UnpdfException"/> naming the field.
    /// </summary>
    public string? AiBaseUrl { get; set; }

    /// <summary>The AI pass's API key. See <see cref="AiBaseUrl"/>.</summary>
    public string? AiApiKey { get; set; }

    /// <summary>The AI pass's model name. See <see cref="AiBaseUrl"/>.</summary>
    public string? AiModel { get; set; }

    /// <summary>
    /// Which images the AI pass describes. Default: <see cref="Unpdf.AiImageScope.All"/>.
    /// Needs <see cref="AiBaseUrl"/>, <see cref="AiApiKey"/> and <see cref="AiModel"/>.
    /// </summary>
    public AiImageScope? AiImageScope { get; set; }

    internal string? ToJson()
    {
        var set = Strict.HasValue || ExtractText.HasValue || ExtractResources.HasValue
            || MinImageDimension.HasValue || Parallel.HasValue || Password is not null
            || SuppressLowConfidenceOcr.HasValue || OmitRunningHeads.HasValue
            || KeepUnconfirmedPageNumbers.HasValue
            || OmitUnseenText.HasValue || IncludeHiddenLayers.HasValue || Pages is not null || AiBaseUrl is not null
            || AiApiKey is not null || AiModel is not null || AiImageScope.HasValue;
        if (!set) return null;

        var payload = new ParseOptionsPayload
        {
            ErrorMode = Strict.HasValue ? (Strict.Value ? "strict" : "lenient") : null,
            ExtractText = ExtractText,
            ExtractResources = ExtractResources,
            MinImageDimension = MinImageDimension,
            Parallel = Parallel,
            Password = Password,
            SuppressLowConfidenceOcr = SuppressLowConfidenceOcr,
            OmitRunningHeads = OmitRunningHeads,
            KeepUnconfirmedPageNumbers = KeepUnconfirmedPageNumbers,
            OmitUnseenText = OmitUnseenText,
            IncludeHiddenLayers = IncludeHiddenLayers,
            Pages = Pages is null ? null : new PageListPayload { Pages = Pages.ToArray() },
            AiBaseUrl = AiBaseUrl,
            AiApiKey = AiApiKey,
            AiModel = AiModel,
            AiImageScope = AiImageScope switch
            {
                null => null,
                Unpdf.AiImageScope.All => "all",
                Unpdf.AiImageScope.LowConfidencePagesOnly => "low_confidence_pages_only",
                _ => throw new ArgumentOutOfRangeException(nameof(AiImageScope)),
            },
        };
        return JsonSerializer.Serialize(payload, UnpdfJsonContext.Default.ParseOptionsPayload);
    }
}

/// <summary>
/// Represents a parsed PDF document.
/// </summary>
/// <remarks>
/// This class provides methods to extract content from PDF documents
/// in various formats (Markdown, plain text, JSON).
/// </remarks>
public class UnpdfDocument : IDisposable
{
    private IntPtr _handle;
    private bool _disposed;

    private UnpdfDocument(IntPtr handle)
    {
        _handle = handle;
    }

    /// <summary>
    /// Get the unpdf library version.
    /// </summary>
    public static string Version
    {
        get
        {
            var ptr = NativeMethods.unpdf_version();
            return Marshal.PtrToStringAnsi(ptr) ?? "unknown";
        }
    }

    /// <summary>
    /// Parse a document from a file path.
    /// </summary>
    /// <param name="path">Path to the PDF file</param>
    /// <param name="options">
    /// Parsing options. <see langword="null"/> (the default) uses unpdf's own defaults —
    /// identical to omitting this parameter entirely.
    /// </param>
    /// <returns>Parsed document</returns>
    /// <exception cref="UnpdfException">If parsing fails</exception>
    /// <exception cref="FileNotFoundException">If file doesn't exist</exception>
    public static UnpdfDocument ParseFile(string path, ParseOptions? options = null)
    {
        if (!System.IO.File.Exists(path))
            throw new System.IO.FileNotFoundException($"File not found: {path}", path);

        var handle = NativeMethods.unpdf_parse_file_with_options(path, options?.ToJson());
        if (handle == IntPtr.Zero)
            throw Failure($"Failed to parse {path}");

        return new UnpdfDocument(handle);
    }

    /// <summary>
    /// Parse a document from a byte array.
    /// </summary>
    /// <param name="data">Document content as bytes</param>
    /// <param name="options">
    /// Parsing options. <see langword="null"/> (the default) uses unpdf's own defaults —
    /// identical to omitting this parameter entirely.
    /// </param>
    /// <returns>Parsed document</returns>
    /// <exception cref="UnpdfException">If parsing fails</exception>
    public static UnpdfDocument ParseBytes(byte[] data, ParseOptions? options = null)
    {
        var dataPtr = Marshal.AllocHGlobal(data.Length);
        try
        {
            Marshal.Copy(data, 0, dataPtr, data.Length);
            var handle = NativeMethods.unpdf_parse_bytes_with_options(
                dataPtr, (UIntPtr)data.Length, options?.ToJson());
            if (handle == IntPtr.Zero)
                throw Failure("Failed to parse bytes");

            return new UnpdfDocument(handle);
        }
        finally
        {
            Marshal.FreeHGlobal(dataPtr);
        }
    }

    /// <summary>
    /// Open a document from a file path without extracting it.
    /// </summary>
    /// <remarks>
    /// Opening reads the file's structure (and decrypts it with a password); the content is
    /// extracted the first time something asks for it, with <paramref name="options"/>.
    /// <see cref="PageCount"/>, <see cref="GetPageSize"/> and <see cref="RenderPage"/> never need
    /// it, so counting, measuring or rendering the pages of a large file costs no extraction.
    /// </remarks>
    /// <exception cref="UnpdfException">If the file cannot be opened</exception>
    /// <exception cref="FileNotFoundException">If file doesn't exist</exception>
    public static UnpdfDocument OpenFile(string path, ParseOptions? options = null)
    {
        if (!System.IO.File.Exists(path))
            throw new System.IO.FileNotFoundException($"File not found: {path}", path);

        var handle = NativeMethods.unpdf_open_file_with_options(path, options?.ToJson());
        if (handle == IntPtr.Zero)
            throw Failure($"Failed to open {path}");

        return new UnpdfDocument(handle);
    }

    /// <summary>
    /// Open a document from a byte array without extracting it; see <see cref="OpenFile"/>.
    /// </summary>
    /// <exception cref="UnpdfException">If the document cannot be opened</exception>
    public static UnpdfDocument OpenBytes(byte[] data, ParseOptions? options = null)
    {
        var dataPtr = Marshal.AllocHGlobal(data.Length);
        try
        {
            Marshal.Copy(data, 0, dataPtr, data.Length);
            var handle = NativeMethods.unpdf_open_bytes_with_options(
                dataPtr, (UIntPtr)data.Length, options?.ToJson());
            if (handle == IntPtr.Zero)
                throw Failure("Failed to open bytes");

            return new UnpdfDocument(handle);
        }
        finally
        {
            Marshal.FreeHGlobal(dataPtr);
        }
    }

    /// <summary>
    /// Convert the document to Markdown.
    /// </summary>
    /// <param name="options">Optional rendering options</param>
    /// <returns>Markdown string</returns>
    public string ToMarkdown(MarkdownOptions? options = null)
    {
        ThrowIfDisposed();
        var ptr = NativeMethods.unpdf_to_markdown_with_options(
            _handle, (options ?? new MarkdownOptions()).ToJson());
        if (ptr == IntPtr.Zero)
            throw Failure("Failed to convert to markdown");

        try
        {
            return PtrToStringUtf8(ptr);
        }
        finally
        {
            NativeMethods.unpdf_free_string(ptr);
        }
    }

    /// <summary>
    /// Convert the document to plain text.
    /// </summary>
    /// <returns>Plain text string</returns>
    public string ToText()
    {
        ThrowIfDisposed();
        var ptr = NativeMethods.unpdf_to_text(_handle);
        if (ptr == IntPtr.Zero)
            throw Failure("Failed to convert to text");

        try
        {
            return PtrToStringUtf8(ptr);
        }
        finally
        {
            NativeMethods.unpdf_free_string(ptr);
        }
    }

    /// <summary>
    /// Convert the document to JSON.
    /// </summary>
    /// <param name="compact">Use compact JSON format</param>
    /// <returns>JSON string</returns>
    public string ToJson(bool compact = false)
    {
        ThrowIfDisposed();
        int format = compact ? NativeMethods.UNPDF_JSON_COMPACT : NativeMethods.UNPDF_JSON_PRETTY;
        var ptr = NativeMethods.unpdf_to_json(_handle, format);
        if (ptr == IntPtr.Zero)
            throw Failure("Failed to convert to JSON");

        try
        {
            return PtrToStringUtf8(ptr);
        }
        finally
        {
            NativeMethods.unpdf_free_string(ptr);
        }
    }

    /// <summary>
    /// Get plain text content (faster than ToText for simple extraction).
    /// </summary>
    /// <returns>Plain text string</returns>
    public string PlainText()
    {
        ThrowIfDisposed();
        var ptr = NativeMethods.unpdf_plain_text(_handle);
        if (ptr == IntPtr.Zero)
            throw Failure("Failed to get plain text");

        try
        {
            return PtrToStringUtf8(ptr);
        }
        finally
        {
            NativeMethods.unpdf_free_string(ptr);
        }
    }

    /// <summary>
    /// Get the number of sections (pages) in the document.
    /// </summary>
    public int SectionCount
    {
        get
        {
            ThrowIfDisposed();
            var count = NativeMethods.unpdf_section_count(_handle);
            if (count < 0)
                throw Failure("Failed to get section count");
            return count;
        }
    }

    /// <summary>
    /// The number of pages in the document's page tree -- every page, whatever
    /// <see cref="ParseOptions"/> selects for extraction (<see cref="SectionCount"/> counts the
    /// pages extracted). Needs no extraction.
    /// </summary>
    public int PageCount
    {
        get
        {
            ThrowIfDisposed();
            var count = NativeMethods.unpdf_page_count(_handle);
            if (count < 0)
                throw Failure("Failed to get page count");
            return count;
        }
    }

    /// <summary>
    /// Get the number of extracted resources (images) in the document.
    /// </summary>
    /// <remarks>
    /// Counts the document's resource inventory, which is populated only when
    /// parsing runs with resource extraction enabled. The FFI parse entry points
    /// use default options where resource extraction is <b>off</b> (since 0.4.0,
    /// to bound peak memory), so this returns 0 for documents parsed through
    /// <see cref="ParseFile"/> / <see cref="ParseBytes"/>. It is <b>not</b> a count
    /// of images referenced by page content streams — to detect image-only
    /// (scanned) pages use <see cref="GetPageStats"/> or
    /// <see cref="GetExtractionQuality"/> instead.
    /// </remarks>
    public int ResourceCount
    {
        get
        {
            ThrowIfDisposed();
            var count = NativeMethods.unpdf_resource_count(_handle);
            if (count < 0)
                throw Failure("Failed to get resource count");
            return count;
        }
    }

    /// <summary>
    /// Get the document title, if set.
    /// </summary>
    public string? Title
    {
        get
        {
            ThrowIfDisposed();
            var ptr = NativeMethods.unpdf_get_title(_handle);
            if (ptr == IntPtr.Zero)
                return null;

            try
            {
                return PtrToStringUtf8(ptr);
            }
            finally
            {
                NativeMethods.unpdf_free_string(ptr);
            }
        }
    }

    /// <summary>
    /// Get the document author, if set.
    /// </summary>
    public string? Author
    {
        get
        {
            ThrowIfDisposed();
            var ptr = NativeMethods.unpdf_get_author(_handle);
            if (ptr == IntPtr.Zero)
                return null;

            try
            {
                return PtrToStringUtf8(ptr);
            }
            finally
            {
                NativeMethods.unpdf_free_string(ptr);
            }
        }
    }

    /// <summary>
    /// Convert a single page to Markdown.
    /// </summary>
    /// <param name="pageNumber">Page number (1-indexed)</param>
    /// <param name="options">Optional rendering options</param>
    /// <returns>Markdown string for the specified page</returns>
    /// <exception cref="UnpdfException">If the page number is out of range or rendering fails</exception>
    public string PageToMarkdown(int pageNumber, MarkdownOptions? options = null)
    {
        ThrowIfDisposed();
        var ptr = NativeMethods.unpdf_to_markdown_with_options(
            _handle, (options ?? new MarkdownOptions()).ToJson(new[] { pageNumber }));
        if (ptr == IntPtr.Zero)
            throw Failure($"Failed to convert page {pageNumber} to markdown");

        try
        {
            return PtrToStringUtf8(ptr);
        }
        finally
        {
            NativeMethods.unpdf_free_string(ptr);
        }
    }

    /// <summary>
    /// Get the plain text of a single page.
    /// </summary>
    /// <param name="pageNumber">Page number (1-indexed)</param>
    /// <returns>Plain text string for the specified page</returns>
    /// <exception cref="UnpdfException">If the page number is out of range</exception>
    public string PageToText(int pageNumber)
    {
        ThrowIfDisposed();
        var ptr = NativeMethods.unpdf_page_to_text(_handle, pageNumber);
        if (ptr == IntPtr.Zero)
            throw Failure($"Failed to get text for page {pageNumber}");

        try
        {
            return PtrToStringUtf8(ptr);
        }
        finally
        {
            NativeMethods.unpdf_free_string(ptr);
        }
    }

    /// <summary>
    /// Get extraction quality diagnostics for the document.
    /// </summary>
    /// <remarks>
    /// Use this to tell why extraction produced little or no text:
    /// <see cref="ExtractionQuality.IsScanPdf"/> identifies an image-only
    /// (scanned) document that needs OCR. For page-level discrimination in
    /// mixed documents use <see cref="GetPageStats"/>.
    /// </remarks>
    /// <returns>Quality diagnostics</returns>
    /// <exception cref="UnpdfException">If retrieval fails</exception>
    public ExtractionQuality GetExtractionQuality()
    {
        ThrowIfDisposed();
        var ptr = NativeMethods.unpdf_get_extraction_quality(_handle);
        if (ptr == IntPtr.Zero)
            throw Failure("Failed to get extraction quality");

        try
        {
            var json = PtrToStringUtf8(ptr);
            return JsonSerializer.Deserialize(json, UnpdfJsonContext.Default.ExtractionQuality)
                ?? throw new UnpdfException("Failed to deserialize extraction quality");
        }
        finally
        {
            NativeMethods.unpdf_free_string(ptr);
        }
    }

    /// <summary>
    /// Get content-stream operator statistics for a single page.
    /// </summary>
    /// <remarks>
    /// <see cref="PageStats.TextOpCount"/> == 0 with
    /// <see cref="PageStats.ImageOpCount"/> &gt; 0 identifies an image-only
    /// (scanned) page; both 0 means a blank page only when
    /// <see cref="PageStats.FillOpCount"/> and <see cref="PageStats.StrokeOpCount"/>
    /// are 0 too: text drawn as outlines shows and carries none.
    /// <para>
    /// A <em>searchable</em> scan (page image plus an invisible OCR text layer)
    /// reports <see cref="PageStats.TextOpCount"/> &gt; 0 — combine the check with
    /// <see cref="PageStats.OcrTextSuppressed"/>, which flags pages whose
    /// unreadable OCR layer was dropped.
    /// </para>
    /// </remarks>
    /// <param name="pageNumber">Page number (1-indexed)</param>
    /// <returns>Per-page operator statistics</returns>
    /// <exception cref="UnpdfException">If the page number is out of range</exception>
    public PageStats GetPageStats(int pageNumber)
    {
        ThrowIfDisposed();
        var ptr = NativeMethods.unpdf_page_stats(_handle, pageNumber);
        if (ptr == IntPtr.Zero)
            throw Failure($"Failed to get stats for page {pageNumber}");

        try
        {
            var json = PtrToStringUtf8(ptr);
            return JsonSerializer.Deserialize(json, UnpdfJsonContext.Default.PageStats)
                ?? throw new UnpdfException("Failed to deserialize page stats");
        }
        finally
        {
            NativeMethods.unpdf_free_string(ptr);
        }
    }

    /// <summary>
    /// Get every table of the document as delimited text, in reading order.
    /// </summary>
    /// <remarks>
    /// Each table is CSV (RFC 4180), or tab-separated when <paramref name="tsv"/> is true: a
    /// merged cell's text is in its top-left position and the positions it covers are empty,
    /// so every record has the same number of fields; records end with CRLF.
    /// </remarks>
    /// <param name="tsv">Tab-separated instead of comma-separated.</param>
    /// <returns>The tables with their page and place on it; empty when there are none.</returns>
    public IReadOnlyList<TableText> GetTables(bool tsv = false)
    {
        var json = GetTablesRawJson(tsv);
        return JsonSerializer.Deserialize(json, UnpdfJsonContext.Default.TableTextArray)
            ?? throw new UnpdfException("Failed to deserialize tables");
    }

    /// <summary>
    /// Raw JSON payload behind <see cref="GetTables"/>. Test-only — see
    /// <see cref="GetExtractionQualityRawJson"/> for why this exists.
    /// </summary>
    internal string GetTablesRawJson(bool tsv = false)
    {
        ThrowIfDisposed();
        var ptr = NativeMethods.unpdf_tables(_handle, tsv ? 1 : 0);
        if (ptr == IntPtr.Zero)
            throw Failure("Failed to get tables");

        try
        {
            return PtrToStringUtf8(ptr);
        }
        finally
        {
            NativeMethods.unpdf_free_string(ptr);
        }
    }

    /// <summary>
    /// Raw JSON payload behind <see cref="GetExtractionQuality"/>, before it is
    /// deserialized into <see cref="ExtractionQuality"/>.
    /// </summary>
    /// <remarks>
    /// Test-only: lets the field-coverage regression suite compare the native
    /// payload's actual keys against <see cref="ExtractionQuality"/>'s declared
    /// properties by reflection, instead of a hand-maintained field list that can
    /// silently drift from either side.
    /// </remarks>
    internal string GetExtractionQualityRawJson()
    {
        ThrowIfDisposed();
        var ptr = NativeMethods.unpdf_get_extraction_quality(_handle);
        if (ptr == IntPtr.Zero)
            throw Failure("Failed to get extraction quality");

        try
        {
            return PtrToStringUtf8(ptr);
        }
        finally
        {
            NativeMethods.unpdf_free_string(ptr);
        }
    }

    /// <summary>
    /// Raw JSON payload behind <see cref="GetPageStats"/>, before it is
    /// deserialized into <see cref="PageStats"/>. Test-only — see
    /// <see cref="GetExtractionQualityRawJson"/> for why this exists.
    /// </summary>
    internal string GetPageStatsRawJson(int pageNumber)
    {
        ThrowIfDisposed();
        var ptr = NativeMethods.unpdf_page_stats(_handle, pageNumber);
        if (ptr == IntPtr.Zero)
            throw Failure($"Failed to get stats for page {pageNumber}");

        try
        {
            return PtrToStringUtf8(ptr);
        }
        finally
        {
            NativeMethods.unpdf_free_string(ptr);
        }
    }

    /// <summary>
    /// What the output leaves out: text in layers the document leaves off or outside the page,
    /// page numbers, and what could not be read: fonts, damaged content, images in an
    /// unsupported form.
    /// </summary>
    /// <returns>
    /// One entry to each reason and unit; none when nothing is known to be missing. The output is
    /// incomplete when an entry's <see cref="Omission.Lost"/> is set.
    /// </returns>
    public Omission[] GetOmissions()
    {
        ThrowIfDisposed();
        var ptr = NativeMethods.unpdf_omissions(_handle);
        if (ptr == IntPtr.Zero)
            throw Failure("Failed to get omissions");

        try
        {
            return JsonSerializer.Deserialize(PtrToStringUtf8(ptr), UnpdfJsonContext.Default.OmissionArray)
                ?? throw new UnpdfException("Failed to deserialize omissions");
        }
        finally
        {
            NativeMethods.unpdf_free_string(ptr);
        }
    }

    /// <summary>
    /// Get list of resource IDs in the document, in reading order.
    /// </summary>
    /// <remarks>
    /// Each id is the one the rendered Markdown references for that image
    /// (<c>page1_Im0.jpg</c>, usable as its file name).
    /// </remarks>
    /// <returns>Array of resource ID strings</returns>
    public string[] GetResourceIds()
    {
        ThrowIfDisposed();
        var ptr = NativeMethods.unpdf_get_resource_ids(_handle);
        if (ptr == IntPtr.Zero)
            return Array.Empty<string>();

        try
        {
            var json = PtrToStringUtf8(ptr);
            return JsonSerializer.Deserialize(json, UnpdfJsonContext.Default.StringArray) ?? Array.Empty<string>();
        }
        finally
        {
            NativeMethods.unpdf_free_string(ptr);
        }
    }

    /// <summary>
    /// Get metadata for a resource.
    /// </summary>
    /// <remarks>
    /// The JSON carries <c>id</c>, <c>type</c>, <c>filename</c>, <c>mime_type</c>,
    /// <c>size</c>, <c>width</c>, <c>height</c> and <c>page</c> — the page the resource
    /// was collected from (1-based, the numbering of the page markers). Read the page from
    /// that field, not from the id: the id's format is not part of the contract.
    /// </remarks>
    /// <param name="resourceId">The resource ID</param>
    /// <returns>Resource metadata as JSON, or null if not found</returns>
    public JsonDocument? GetResourceInfo(string resourceId)
    {
        ThrowIfDisposed();
        var ptr = NativeMethods.unpdf_get_resource_info(_handle, resourceId);
        if (ptr == IntPtr.Zero)
            return null;

        try
        {
            var json = PtrToStringUtf8(ptr);
            return JsonDocument.Parse(json);
        }
        finally
        {
            NativeMethods.unpdf_free_string(ptr);
        }
    }

    /// <summary>
    /// A page's size as <see cref="RenderPage"/> paints <paramref name="region"/> of it, before
    /// painting anything -- what a caller needs to size a bitmap or choose a
    /// <see cref="RenderPageOptions.Dpi"/>; <see cref="PageSize.Pixels"/> gives the pixels a dpi
    /// paints. Needs no extraction.
    /// </summary>
    /// <param name="pageNumber">Page number (1-indexed).</param>
    /// <param name="region">The box measured. Default <see cref="PageRegion.Crop"/>.</param>
    /// <exception cref="UnpdfException">
    /// <see cref="UnpdfErrorKind.PageOutOfRange"/> for a page the document does not have;
    /// <see cref="UnpdfErrorKind.Render"/> for a box too large for a finite size.
    /// </exception>
    public PageSize GetPageSize(int pageNumber, PageRegion region = PageRegion.Crop)
    {
        ThrowIfDisposed();
        var ptr = NativeMethods.unpdf_page_size(
            _handle, pageNumber, region == PageRegion.Media ? "media" : "crop");
        if (ptr == IntPtr.Zero)
            throw Failure($"Failed to get the size of page {pageNumber}");

        try
        {
            return JsonSerializer.Deserialize(PtrToStringUtf8(ptr), UnpdfJsonContext.Default.PageSize)
                ?? throw new UnpdfException("Failed to deserialize the page size");
        }
        finally
        {
            NativeMethods.unpdf_free_string(ptr);
        }
    }

    /// <summary>
    /// Render a page to a PNG — painted from the content this document was parsed from, so it
    /// is the same page text extraction reads, without reading the file again.
    /// </summary>
    /// <remarks>
    /// Anything the renderer cannot paint yet (text in fonts that are not embedded and have
    /// no stand-in, some image codecs, mesh shadings) is left out and counted in
    /// <see cref="RenderedPage.Gaps"/>; the rest of the page is painted.
    /// </remarks>
    /// <param name="pageNumber">Page number (1-indexed).</param>
    /// <param name="options">Resolution and region; <c>null</c> for 150 dpi of the crop box.</param>
    /// <exception cref="UnpdfException">
    /// <see cref="UnpdfErrorKind.PageOutOfRange"/> for a page the document does not have;
    /// <see cref="UnpdfErrorKind.RasterStopped"/> for a page that would take more than
    /// <see cref="RenderPageOptions.MaxWork"/>;
    /// <see cref="UnpdfErrorKind.InvalidArgument"/> for options it cannot use.
    /// </exception>
    public RenderedPage RenderPage(int pageNumber, RenderPageOptions? options = null)
    {
        ThrowIfDisposed();
        options ??= new RenderPageOptions();
        var json = JsonSerializer.Serialize(
            new RenderOptionsPayload
            {
                Dpi = options.Dpi,
                Region = options.Region == PageRegion.Media ? "media" : "crop",
                MaxWork = options.MaxWork,
                FallbackFonts = options.FallbackFonts,
            },
            UnpdfJsonContext.Default.RenderOptionsPayload);
        var ptr = NativeMethods.unpdf_render_page(_handle, pageNumber, json, out var length, out var info);
        if (ptr == IntPtr.Zero)
            throw Failure($"Failed to render page {pageNumber}");

        try
        {
            var png = new byte[(int)length];
            Marshal.Copy(ptr, png, 0, png.Length);
            var report = info == IntPtr.Zero
                ? null
                : JsonSerializer.Deserialize(PtrToStringUtf8(info), UnpdfJsonContext.Default.RenderInfoPayload);
            if (report is null)
                throw new UnpdfException("Failed to read the render report");
            return new RenderedPage
            {
                Png = png,
                Width = report.Width,
                Height = report.Height,
                Gaps = report.Gaps,
                SubstitutedTextRuns = report.SubstitutedTextRuns,
            };
        }
        finally
        {
            NativeMethods.unpdf_free_bytes(ptr, length);
            if (info != IntPtr.Zero)
                NativeMethods.unpdf_free_string(info);
        }
    }

    /// <summary>
    /// Get binary data for a resource.
    /// </summary>
    /// <param name="resourceId">The resource ID</param>
    /// <returns>Resource data as bytes, or null if not found</returns>
    public byte[]? GetResourceData(string resourceId)
    {
        ThrowIfDisposed();
        var ptr = NativeMethods.unpdf_get_resource_data(_handle, resourceId, out var length);
        if (ptr == IntPtr.Zero)
            return null;

        try
        {
            var data = new byte[(int)length];
            Marshal.Copy(ptr, data, 0, data.Length);
            return data;
        }
        finally
        {
            NativeMethods.unpdf_free_bytes(ptr, length);
        }
    }

    private static string GetLastError()
    {
        var ptr = NativeMethods.unpdf_last_error();
        if (ptr == IntPtr.Zero)
            return "Unknown error";
        // The native side emits UTF-8; messages embed file paths, which are routinely
        // non-ASCII. Decoding them as ANSI mangles those paths.
        var message = PtrToStringUtf8(ptr);
        return message.Length == 0 ? "Unknown error" : message;
    }

    /// <summary>
    /// Build an exception from the native error state.
    /// </summary>
    /// <remarks>
    /// Reads the message and its classification together, before any further native
    /// call can overwrite the thread-local error slot.
    /// </remarks>
    private static UnpdfException Failure(string context)
    {
        var message = GetLastError();
        var kind = (UnpdfErrorKind)NativeMethods.unpdf_last_error_kind();
        return new UnpdfException($"{context}: {message}", kind);
    }

    private static string PtrToStringUtf8(IntPtr ptr)
    {
        if (ptr == IntPtr.Zero)
            return string.Empty;

        // Find null terminator
        int len = 0;
        while (Marshal.ReadByte(ptr, len) != 0)
            len++;

        if (len == 0)
            return string.Empty;

        byte[] buffer = new byte[len];
        Marshal.Copy(ptr, buffer, 0, len);
        return Encoding.UTF8.GetString(buffer);
    }

    private void ThrowIfDisposed()
    {
        if (_disposed)
            throw new ObjectDisposedException(nameof(UnpdfDocument));
    }

    /// <summary>
    /// Releases all resources used by this <see cref="UnpdfDocument"/>.
    /// </summary>
    public void Dispose()
    {
        Dispose(true);
        GC.SuppressFinalize(this);
    }

    /// <summary>
    /// Releases the unmanaged resources used by this <see cref="UnpdfDocument"/>
    /// and optionally releases the managed resources.
    /// </summary>
    /// <param name="disposing">
    /// <see langword="true"/> to release both managed and unmanaged resources;
    /// <see langword="false"/> to release only unmanaged resources.
    /// </param>
    protected virtual void Dispose(bool disposing)
    {
        if (!_disposed)
        {
            if (_handle != IntPtr.Zero)
            {
                NativeMethods.unpdf_free_document(_handle);
                _handle = IntPtr.Zero;
            }
            _disposed = true;
        }
    }

    /// <summary>
    /// Finalizer that ensures the native document handle is freed.
    /// </summary>
    ~UnpdfDocument()
    {
        Dispose(false);
    }
}
