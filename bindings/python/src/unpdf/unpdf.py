"""
High-level Python API for unpdf.
"""

import ctypes
import json
import os
from dataclasses import dataclass
from enum import IntEnum
from typing import Any, Sequence, Union

from ._native import (
    get_library,
    UNPDF_JSON_COMPACT,
    UNPDF_JSON_PRETTY,
)

#: What every function in this module accepts as its PDF: a filesystem path
#: (``str``, or anything implementing ``os.PathLike`` such as ``pathlib.Path``)
#: or the PDF's own bytes. The two are told apart by type, so there is no
#: ambiguity — ``str`` is always a path, ``bytes`` is always content.
PdfSource = Union[str, "os.PathLike[str]", bytes, bytearray]


class ErrorKind(IntEnum):
    """
    Why an unpdf call failed, so callers can branch on the reason instead of
    matching on message text.

    Values 1–18 mirror the library's own failure reasons one-to-one; values 100+
    are raised at the FFI boundary and have no library-side counterpart. The
    numbers are part of the native ABI: a new reason takes the next free number
    and existing ones are never renumbered, so an unrecognised value should be
    treated as a generic failure rather than as an error.
    """

    NONE = 0
    OTHER = 1
    IO = 2
    UNKNOWN_FORMAT = 3
    UNSUPPORTED_VERSION = 4
    PDF_PARSE = 5
    ENCRYPTED = 6
    INVALID_PASSWORD = 7
    CORRUPTED = 8
    MISSING_OBJECT = 9
    FONT_DECODE = 10
    IMAGE_EXTRACT = 11
    RENDER = 12
    TEXT_EXTRACT = 13
    PAGE_OUT_OF_RANGE = 14
    INVALID_PAGE_RANGE = 15
    RESOURCE_NOT_FOUND = 16
    ENCODING = 17
    RASTER_STOPPED = 18

    INVALID_ARGUMENT = 100
    PANIC = 101
    INVALID_OUTPUT = 102


class UnpdfError(RuntimeError):
    """
    An unpdf call failed.

    Subclasses :class:`RuntimeError`, which is what this package raised before
    error classification existed, so ``except RuntimeError`` keeps working.

    Attributes:
        kind: An :class:`ErrorKind`, or the raw integer if the native library
            reports a reason this build does not know about.
    """

    def __init__(self, message: str, kind: int = ErrorKind.OTHER) -> None:
        super().__init__(message)
        try:
            self.kind: int = ErrorKind(kind)
        except ValueError:
            self.kind = kind


def _encode_path(path: "str | os.PathLike[str]") -> bytes:
    """Encode a filesystem path for the FFI boundary.

    Goes through :func:`os.fspath`, so ``pathlib.Path`` and any other path-like
    object works, not only ``str``.
    """
    return os.fspath(path).encode("utf-8")


def _page_number(page_number: int) -> int:
    """A page number for a native ``int`` parameter, which ctypes would wrap silently
    onto another page when the ``int`` cannot hold it."""
    if not -(2**31) <= page_number < 2**31:
        raise UnpdfError(
            "unpdf error: page number out of range",
            ErrorKind.PAGE_OUT_OF_RANGE,
        )
    return page_number


def _check_last_error(lib: ctypes.CDLL) -> str:
    """Get the last error message from the native library."""
    err = lib.unpdf_last_error()
    if err:
        return err.decode("utf-8")
    return "Unknown error"


def _take_string(lib: ctypes.CDLL, ptr: int) -> str:
    """Copy a non-null native UTF-8 string, then give the allocation back.

    An empty string is a result, not an error: only a null pointer is.
    """
    try:
        return ctypes.string_at(ptr).decode("utf-8")
    finally:
        lib.unpdf_free_string(ptr)


def _native_error(lib: ctypes.CDLL) -> "UnpdfError":
    """
    Build an :class:`UnpdfError` from the native error state.

    Reads the message and its classification together, before any further native
    call can overwrite the thread-local error slot.
    """
    message = _check_last_error(lib)
    kind = lib.unpdf_last_error_kind()
    return UnpdfError(f"unpdf error: {message}", kind)


#: Parsing options accepted by every function below, passed straight through to the
#: native library as JSON. Every key is optional; an absent key keeps unpdf's own
#: default for that setting. Known keys: ``error_mode`` (``"strict"`` |
#: ``"lenient"``), ``extract_text`` (bool — on by default; ``False`` is structure only:
#: every page is still produced with none of its content blocks),
#: ``extract_resources`` (bool — off by default; enable to
#: populate the resource inventory :func:`get_resource_ids`/:func:`get_resource_info`/
#: :func:`get_resource_data` read from), ``min_image_dimension`` (int, default 64 —
#: images below this on either axis are dropped as decorative; 0 keeps every image),
#: ``parallel`` (bool), ``password`` (str), ``suppress_low_confidence_ocr`` (bool),
#: ``omit_running_heads`` (bool), ``keep_unconfirmed_page_numbers`` (bool, off by default —
#: keep a number beside text at the top or foot of the page that no other page of the
#: document confirms as a page number, such as the total of a one-page invoice),
#: ``omit_unseen_text`` (bool, off by default — leave out the text a viewer does not show,
#: except the text layer of a scan or an image), ``include_hidden_layers`` (bool).
#: A key outside this list raises :class:`UnpdfError` with
#: ``kind == ErrorKind.INVALID_ARGUMENT`` — a misspelled option fails rather than
#: quietly keeping the default.
ParseOptions = "dict[str, Any]"

#: Rendering options accepted by :func:`to_markdown`, passed straight through to the
#: native library as JSON. Every key is optional; an absent key keeps unpdf's own
#: default. Known keys: ``image_path_prefix`` (str), ``table_fallback``
#: (``"markdown"`` | ``"html"`` | ``"repeat"``), ``max_heading_level`` (int, 1-6),
#: ``include_frontmatter`` (bool), ``preserve_line_breaks`` (bool), ``list_marker``
#: (one-character str), ``escape_special_chars`` (bool — on by default),
#: ``cleanup_preset`` (``"none"`` | ``"minimal"`` | ``"standard"`` — the default — |
#: ``"aggressive"``), ``refine`` (bool), ``line_width`` (int, 0 = no wrapping),
#: ``page_markers`` (``"none"`` | ``"comment"``), ``pages`` (``"all"``,
#: ``{"range": {"from": n, "to": n}}`` or ``{"pages": [n, ...]}``) and ``ai_refine``
#: (``{"base_url", "api_key", "model", "instructions"}``). A key outside this list,
#: or a value the library cannot honour, raises :class:`UnpdfError` with
#: ``kind == ErrorKind.INVALID_ARGUMENT``; ``pages`` naming a page the document does
#: not have raises it with ``kind == ErrorKind.PAGE_OUT_OF_RANGE``.
RenderOptions = "dict[str, Any]"


def _parse_file(
    lib: ctypes.CDLL,
    source: PdfSource,
    options: "dict[str, Any] | None" = None,
    extract: bool = True,
) -> ctypes.c_void_p:
    """Parse a PDF and return the document handle. Raises on failure.

    Dispatches on the type of ``source``: bytes are parsed in memory, anything
    else is treated as a filesystem path. ``options`` is JSON-encoded and passed
    to the native library; ``None`` (the default) keeps unpdf's own defaults.
    With ``extract=False`` the document is only opened: its content is extracted
    the first time something asks for it.
    """
    options_json = json.dumps(options).encode("utf-8") if options is not None else None
    from_bytes = lib.unpdf_parse_bytes_with_options if extract else lib.unpdf_open_bytes_with_options
    from_file = lib.unpdf_parse_file_with_options if extract else lib.unpdf_open_file_with_options

    if isinstance(source, (bytes, bytearray)):
        if not source:
            raise UnpdfError("unpdf error: empty PDF data", ErrorKind.INVALID_ARGUMENT)
        buf = (ctypes.c_uint8 * len(source)).from_buffer_copy(source)
        handle = from_bytes(buf, len(source), options_json)
    else:
        handle = from_file(_encode_path(source), options_json)

    if not handle:
        raise _native_error(lib)
    return handle


def to_markdown(
    source: PdfSource,
    options: "dict[str, Any] | None" = None,
    render_options: "dict[str, Any] | None" = None,
) -> str:
    """
    Convert a PDF file to Markdown format.

    Args:
        source: Path to the PDF file (``str`` or ``os.PathLike``), or the
            PDF's own bytes.
        options: Parsing options — see :data:`ParseOptions`. ``None`` (the
            default) uses unpdf's own defaults.
        render_options: Rendering options — see :data:`RenderOptions`, for
            example ``{"include_frontmatter": True, "page_markers": "comment"}``.
            ``None`` (the default) uses unpdf's own defaults.

    Returns:
        The extracted content as Markdown.

    Raises:
        UnpdfError: If conversion fails. Its ``kind`` says why.
    """
    lib = get_library()
    handle = _parse_file(lib, source, options)
    try:
        render_json = (
            json.dumps(render_options).encode("utf-8") if render_options is not None else None
        )
        result = lib.unpdf_to_markdown_with_options(handle, render_json)
        if not result:
            raise _native_error(lib)
        return _take_string(lib, result)
    finally:
        lib.unpdf_free_document(handle)


def to_text(source: PdfSource, options: "dict[str, Any] | None" = None) -> str:
    """
    Convert a PDF file to plain text.

    Args:
        source: Path to the PDF file (``str`` or ``os.PathLike``), or the
            PDF's own bytes.
        options: Parsing options — see :data:`ParseOptions`. ``None`` (the
            default) uses unpdf's own defaults.

    Returns:
        The extracted content as plain text.

    Raises:
        UnpdfError: If conversion fails. Its ``kind`` says why.
    """
    lib = get_library()
    handle = _parse_file(lib, source, options)
    try:
        result = lib.unpdf_to_text(handle)
        if not result:
            raise _native_error(lib)
        return _take_string(lib, result)
    finally:
        lib.unpdf_free_document(handle)


def to_json(
    source: PdfSource, pretty: bool = False, options: "dict[str, Any] | None" = None
) -> str:
    """
    Convert a PDF file to JSON format.

    Args:
        source: Path to the PDF file (``str`` or ``os.PathLike``), or the
            PDF's own bytes.
        pretty: If True, format JSON with indentation.
        options: Parsing options — see :data:`ParseOptions`. ``None`` (the
            default) uses unpdf's own defaults.

    Returns:
        The extracted content as JSON string.

    Raises:
        UnpdfError: If conversion fails. Its ``kind`` says why.
    """
    lib = get_library()
    handle = _parse_file(lib, source, options)
    try:
        fmt = UNPDF_JSON_PRETTY if pretty else UNPDF_JSON_COMPACT
        result = lib.unpdf_to_json(handle, fmt)
        if not result:
            raise _native_error(lib)
        return _take_string(lib, result)
    finally:
        lib.unpdf_free_document(handle)


def get_info(
    source: PdfSource, options: "dict[str, Any] | None" = None
) -> dict[str, Any]:
    """
    Get document metadata from a PDF file.

    Note:
        ``resource_count`` counts the extracted-resource inventory, which is
        populated only when parsing runs with resource extraction enabled — pass
        ``options={"extract_resources": True}`` (see :data:`ParseOptions`), then
        read the resources themselves with :func:`get_resource_ids` /
        :func:`get_resource_info` / :func:`get_resource_data`. It is not a count
        of images referenced by page content streams; to detect image-only
        (scanned) pages use :func:`get_page_stats` or
        :func:`get_extraction_quality` instead.

    Args:
        source: Path to the PDF file (``str`` or ``os.PathLike``), or the
            PDF's own bytes.
        options: Parsing options — see :data:`ParseOptions`. ``None`` (the
            default) uses unpdf's own defaults.

    Returns:
        Dictionary containing document metadata (title, author, section_count, etc.)

    Raises:
        UnpdfError: If extraction fails. Its ``kind`` says why.
    """
    lib = get_library()
    handle = _parse_file(lib, source, options)
    try:
        info: dict[str, Any] = {}

        title = lib.unpdf_get_title(handle)
        if title:
            info["title"] = _take_string(lib, title)

        author = lib.unpdf_get_author(handle)
        if author:
            info["author"] = _take_string(lib, author)

        info["section_count"] = lib.unpdf_section_count(handle)
        info["resource_count"] = lib.unpdf_resource_count(handle)

        return info
    finally:
        lib.unpdf_free_document(handle)


def get_extraction_quality(
    source: PdfSource, options: "dict[str, Any] | None" = None
) -> dict[str, Any]:
    """
    Get extraction quality diagnostics for a PDF file.

    Use this to tell why extraction produced little or no text:
    ``is_scan_pdf`` identifies an image-only (scanned) document that needs OCR.
    For page-level discrimination in mixed documents use :func:`get_page_stats`.

    ``pages_incomplete`` is the one to check before indexing or archiving: it is
    ``True`` when the document was damaged and some pages never reached the output,
    even though extraction "succeeded". A page that silently never arrived is
    otherwise indistinguishable from a page that never existed.

    Args:
        source: Path to the PDF file (``str`` or ``os.PathLike``), or the
            PDF's own bytes.
        options: Parsing options — see :data:`ParseOptions`. ``None`` (the
            default) uses unpdf's own defaults.

    Returns:
        Dictionary with ``char_count``, ``word_count``, ``replacement_char_count``,
        ``encrypted``, ``is_scan_pdf``, ``suppressed_ocr_pages``,
        ``suppressed_text_runs``, ``undecodable_content_streams``,
        ``damaged_font_pages``, ``pages_incomplete``, ``declared_page_count``,
        ``unresolved_page_nodes``, ``skipped_object_count``, ``xref_reconstructed``,
        ``unsupported_image_count``, ``ai_fallback_count``.

        ``xref_reconstructed`` is ``True`` when the file's cross-reference table
        could not be used (cut short, wrong offsets, a damaged cross-reference
        stream) and was rebuilt from the objects in the file.

        ``suppressed_text_runs`` counts text runs the font decoder could not read
        and discarded — content the document had and this output does not. Any
        non-zero value means the extraction is incomplete; the count is in runs,
        not characters, because the discarded text was never decoded.

        ``undecodable_content_streams`` counts page content streams that could
        not be decoded whole. Lenient parsing (the default) keeps what can be
        read — nothing of a stream that does not decode (an empty page when it
        was the page's only one), and the decoded part of one whose compressed
        data stops before its end or fails its checksum — so any non-zero value
        means content is missing or wrong. Strict parsing fails instead.

        ``damaged_font_pages`` counts pages with text in a font whose data (a
        ``/ToUnicode``, an ``/Encoding`` CMap or a font program) is damaged: the
        text is read with what is left, and may be wrong or missing. A page's
        ``damaged_fonts`` (:func:`get_page_stats`) names the fonts.

        ``unresolved_page_nodes`` counts unreadable page-tree *nodes*, not lost
        pages — one unreadable node can cost a whole subtree. Treat any non-zero
        value as "incomplete" and do not report it as a page count.

        ``unsupported_image_count`` counts embedded images recognized as image
        XObjects but dropped because their color space or bit depth isn't
        extractable — distinguishes "no image" from "image present but
        couldn't be extracted".

        ``ai_fallback_count`` counts images whose VLM understanding fell back to
        the non-AI result. It is only ever non-zero when AI parse options are
        configured, and extraction succeeds either way, so read it as "this many
        images are described without AI" rather than as a failure. The
        render-side refine pass reports its own fallbacks separately.

    Raises:
        UnpdfError: If parsing or retrieval fails. Its ``kind`` says why.
    """
    lib = get_library()
    handle = _parse_file(lib, source, options)
    try:
        result = lib.unpdf_get_extraction_quality(handle)
        if not result:
            raise _native_error(lib)
        return json.loads(_take_string(lib, result))
    finally:
        lib.unpdf_free_document(handle)


def get_omissions(
    source: PdfSource, options: "dict[str, Any] | None" = None
) -> "list[dict[str, Any]]":
    """
    What the output leaves out.

    One ``{"reason", "unit", "count", "lost", "option"}`` to each reason and unit: text
    in layers the document leaves off or outside the page, page numbers, and what could
    not be read: fonts, damaged content, images in an unsupported form. ``lost`` is
    ``True`` where the document shows it and it could not be read, so that the output is
    incomplete; ``option`` names the option that decides it, or is ``None``. An empty
    list means that nothing is known to be missing. Treat a ``reason`` or ``unit`` you
    do not know as a generic "left out".

    Args:
        source: Path to the PDF file (``str`` or ``os.PathLike``), or the
            PDF's own bytes.
        options: Parsing options — see :data:`ParseOptions`. ``None`` (the
            default) uses unpdf's own defaults.

    Returns:
        A list, empty when nothing is known to be missing

    Raises:
        UnpdfError: If extraction fails. Its ``kind`` says why.
    """
    lib = get_library()
    handle = _parse_file(lib, source, options)
    try:
        result = lib.unpdf_omissions(handle)
        if not result:
            raise _native_error(lib)
        return json.loads(_take_string(lib, result))
    finally:
        lib.unpdf_free_document(handle)


def get_page_stats(
    source: PdfSource, page_number: int, options: "dict[str, Any] | None" = None
) -> dict[str, Any]:
    """
    Get statistics for a single page: what it holds and how well it was read.

    ``text_op_count == 0`` with ``image_op_count > 0`` identifies an image-only
    (scanned) page — OCR required. Both 0 means a blank page only when
    ``fill_op_count`` and ``stroke_op_count`` are 0 too: text drawn as outlines
    shows and carries none.

    Note:
        A *searchable* scan (page image plus an invisible OCR text layer) reports
        ``text_op_count > 0`` — combine the check with ``ocr_text_suppressed``,
        which flags pages whose unreadable OCR layer was dropped.

    Args:
        source: Path to the PDF file (``str`` or ``os.PathLike``), or the
            PDF's own bytes.
        page_number: Page number (1-indexed).
        options: Parsing options — see :data:`ParseOptions`. ``None`` (the
            default) uses unpdf's own defaults.

    Returns:
        Dictionary with ``page``, ``text_op_count``, ``image_op_count``,
        ``form_op_count``, ``fill_op_count`` (path fills: many with no text
        operator can be glyphs drawn as outlines), ``stroke_op_count`` (path
        strokes: a chart or a diagram drawn in lines has many), ``ocr_text_suppressed``,
        ``suppressed_text_runs``,
        ``unreadable_fonts``, ``damaged_fonts``, ``undecodable_content_streams``. Text and images inside the Form XObjects
        the page paints are counted in ``text_op_count`` / ``image_op_count``;
        ``form_op_count`` counts the form paints themselves. ``suppressed_text_runs`` and
        ``undecodable_content_streams`` are this page's share of the
        document-level totals of the same name reported by
        :func:`get_extraction_quality` — text runs the font decoder could not read
        and discarded, and content streams that could not be decoded.

        ``unreadable_fonts`` is the list of fonts behind ``suppressed_text_runs``:
        ``{"name", "reason", "runs", "codes"}`` per font and reason, in order of first
        loss (``[]`` when nothing was discarded). ``name`` is the font's
        ``/BaseFont`` (its resource name when it has none); ``reason`` is
        ``"composite_unresolved"`` (a Type0/CID font whose codes map to no text),
        ``"binary_density"`` (a simple font whose decode was binary noise) or
        ``"unmapped_codes"`` (a font that draws glyphs for codes it gives no
        character, its text lost) — treat any other value as a generic
        "unreadable". The ``runs`` sum to ``suppressed_text_runs``, the ``codes`` to
        ``suppressed_text_codes``, so ``"unmapped_codes"`` entries, whose glyphs the
        page may show, can be left out. ``suppressed_text_codes`` counts the codes in
        the discarded runs, whatever their rendering mode, to weigh the text lost
        against ``painted_text_chars`` and ``invisible_text_chars``. A simple font's
        code is a byte; a composite font's is as long as its ``/Encoding`` makes it
        and counts only when its glyph advances; a string the ``/Encoding`` cannot
        split counts none.
        ``undecoded_text_codes`` counts codes a composite font's ``ToUnicode`` and
        own data give no character although their glyph advances, in runs that
        give other text.

        How the page was read: ``rotation`` (the page's ``/Rotate``, degrees
        clockwise), ``image_coverage`` (share of the page painted by images, 0 to
        1), ``bilevel_image_coverage`` (the part of it that image masks, one-bit
        images and CCITT or JBIG2 coded images make up, 0 to 1; a black-and-white
        page scan is bilevel, a photograph is not),
        ``rotated_text_runs`` (text not set horizontally left to right),
        ``invisible_text_chars`` / ``painted_text_chars`` (characters other than
        whitespace drawn in a rendering mode that paints nothing, extracted
        although nothing shows it and still counted when the OCR layer was
        dropped, and in one that paints them), ``margin_text_chars`` (painted
        characters in the top or bottom tenth of the page as shown, its /Rotate
        applied, where running heads and page numbers sit),
        ``omitted_page_number_chars`` (non-whitespace Unicode scalar values removed
        by the page-number filters, including decorations; saturates at 2**32 - 1),
        ``omitted_page_numbers`` (those page numbers, a list of ``{"text", "line"}``: the
        number as the page writes it and the other text on its line, which stays in the
        page; a ``line`` that is the label of a value shows a value taken for a page number),
        ``link_annotations_incomplete`` (a link bound or unresolved URI/text association;
        text and proven links remain unless annotation reading or indexing was incomplete),
        ``clipped_text_runs`` (text the clipping
        path or the page box hides entirely, left out),
        ``hidden_layer_text_chars`` (characters of text in layers the document
        leaves off, left out unless ``include_hidden_layers`` is set),
        ``unseen_text`` (text a viewer does not show although it is in the page's
        text, unless ``omit_unseen_text`` leaves it out: ``{"reason", "text",
        "image_layer"}`` each, ``image_layer`` telling the text layer of an image,
        which stays, ``reason`` being ``"invisible_mode"`` --
        a scan's OCR layer is not listed --, ``"transparent"``, ``"tiny"`` (at most 1
        point), ``"background_color"`` or ``"covered"`` (by a box); text over an image, a shading or a pattern
        is not judged), ``blank_text_runs``
        (runs that are only whitespace),
        ``ruled_grids`` / ``ruled_tables`` (ruling-line grids drawn, tables built
        from them), ``reading_regions`` (text regions read one after another),
        ``column_count`` (the most of them side by side at any height) and
        ``ambiguous_layout_regions`` (regions read across although their text
        looked like two columns). Thresholds are the caller's.

    Raises:
        UnpdfError: If parsing fails or the page is out of range
            (``kind == ErrorKind.PAGE_OUT_OF_RANGE``).
    """
    lib = get_library()
    handle = _parse_file(lib, source, options)
    try:
        result = lib.unpdf_page_stats(handle, _page_number(page_number))
        if not result:
            raise _native_error(lib)
        return json.loads(_take_string(lib, result))
    finally:
        lib.unpdf_free_document(handle)


def get_tables(
    source: PdfSource, tsv: bool = False, options: "dict[str, Any] | None" = None
) -> "list[dict[str, Any]]":
    """
    Every table of the document as delimited text, in reading order.

    Returns:
        A list of ``{"page", "index", "text"}``: the page's number, the table's
        place among that page's tables (from 1), and the table as CSV
        (RFC 4180) — tab-separated when ``tsv`` is true. A merged cell's text is
        in its top-left position and the positions it covers are empty, so
        every record has the same number of fields; records end with CRLF.
        ``pandas.read_csv(io.StringIO(t["text"]))`` reads one. An empty list
        when the document has no tables.

    Args:
        source: Path to the PDF file (``str`` or ``os.PathLike``), or the
            PDF's own bytes.
        tsv: Tab-separated instead of comma-separated.
        options: Parsing options — see :data:`ParseOptions`. ``None`` (the
            default) uses unpdf's own defaults.

    Raises:
        UnpdfError: If parsing fails.
    """
    lib = get_library()
    handle = _parse_file(lib, source, options)
    try:
        return _tables(lib, handle, tsv)
    finally:
        lib.unpdf_free_document(handle)


def _tables(lib: ctypes.CDLL, handle: Any, tsv: bool) -> "list[dict[str, Any]]":
    result = lib.unpdf_tables(handle, 1 if tsv else 0)
    if not result:
        raise _native_error(lib)
    return json.loads(_take_string(lib, result))


def get_resource_ids(
    source: PdfSource, options: "dict[str, Any] | None" = None
) -> "list[str]":
    """
    List the ids of a document's extracted embedded resources (images).

    The inventory is only populated when parsing with
    ``options={"extract_resources": True}`` (see :data:`ParseOptions`) — without
    it this returns an empty list, not an error, matching :func:`get_info`'s
    ``resource_count``.

    Args:
        source: Path to the PDF file (``str`` or ``os.PathLike``), or the
            PDF's own bytes.
        options: Parsing options — see :data:`ParseOptions`.

    Returns:
        Resource ids in reading order, e.g. ``["page1_Im0.jpg"]`` — the same ids
        the rendered Markdown references. Pass one to
        :func:`get_resource_info` or :func:`get_resource_data`.

    Raises:
        UnpdfError: If parsing fails. Its ``kind`` says why.
    """
    lib = get_library()
    handle = _parse_file(lib, source, options)
    try:
        result = lib.unpdf_get_resource_ids(handle)
        if not result:
            raise _native_error(lib)
        return json.loads(_take_string(lib, result))
    finally:
        lib.unpdf_free_document(handle)


def get_resource_info(
    source: PdfSource, resource_id: str, options: "dict[str, Any] | None" = None
) -> dict[str, Any]:
    """
    Get metadata for one extracted resource, without its binary data.

    Requires ``options={"extract_resources": True}`` — see
    :func:`get_resource_ids`.

    Args:
        source: Path to the PDF file (``str`` or ``os.PathLike``), or the
            PDF's own bytes.
        resource_id: A resource id from :func:`get_resource_ids`.
        options: Parsing options — see :data:`ParseOptions`.

    Returns:
        Dictionary with ``id``, ``type``, ``filename``, ``mime_type``, ``size``,
        ``width``, ``height``, ``page`` — the page the resource was collected from
        (1-based, the numbering of the page markers). Read the page from this
        field, not from the id: the id's format is not part of the contract.

    Raises:
        UnpdfError: If parsing fails or ``resource_id`` is not found
            (``kind == ErrorKind.RESOURCE_NOT_FOUND``).
    """
    lib = get_library()
    handle = _parse_file(lib, source, options)
    try:
        result = lib.unpdf_get_resource_info(handle, resource_id.encode("utf-8"))
        if not result:
            raise _native_error(lib)
        return json.loads(_take_string(lib, result))
    finally:
        lib.unpdf_free_document(handle)


def get_resource_data(
    source: PdfSource, resource_id: str, options: "dict[str, Any] | None" = None
) -> bytes:
    """
    Get the binary data of one extracted resource.

    Requires ``options={"extract_resources": True}`` — see
    :func:`get_resource_ids`.

    Args:
        source: Path to the PDF file (``str`` or ``os.PathLike``), or the
            PDF's own bytes.
        resource_id: A resource id from :func:`get_resource_ids`.
        options: Parsing options — see :data:`ParseOptions`.

    Returns:
        The resource's raw bytes (e.g. JPEG-encoded image data).

    Raises:
        UnpdfError: If parsing fails or ``resource_id`` is not found
            (``kind == ErrorKind.RESOURCE_NOT_FOUND``).
    """
    lib = get_library()
    handle = _parse_file(lib, source, options)
    try:
        out_len = ctypes.c_size_t(0)
        result = lib.unpdf_get_resource_data(
            handle, resource_id.encode("utf-8"), ctypes.byref(out_len)
        )
        if not result:
            raise _native_error(lib)
        try:
            return ctypes.string_at(result, out_len.value)
        finally:
            lib.unpdf_free_bytes(result, out_len.value)
    finally:
        lib.unpdf_free_document(handle)


@dataclass(frozen=True)
class RenderedPage:
    """A rendered page: a PNG, its size in pixels, and what it could not show.

    ``gaps`` counts, by reason, what the renderer left out — ``text_runs``
    (text in fonts that are not embedded and have no stand-in, glyphs it
    cannot draw, text shown before any font is set),
    ``images`` (codecs it does not decode), ``inline_images`` (inline images
    whose dictionary does not read), ``shadings`` (mesh shadings, and tiling
    patterns nested more than three deep), ``soft_masks`` (a soft mask whose
    group does not decode or nests too deep, or whose transfer function is not
    applied), ``undecodable_content_streams`` (forms nested more than 32 deep
    included), ``colors`` (fills, strokes, text runs and stencil masks painted in a
    color the renderer does not convert, each in the shade of its ink) and
    ``annotations`` (annotations whose appearance could not be painted). All zero means
    everything was painted; otherwise the rest of the page still was.

    ``substituted_text_runs`` counts text painted in a standard face standing in
    for a font the PDF does not embed — readable, but not the page's own typeface.
    It is not a gap.
    """

    png: bytes
    width: int
    height: int
    gaps: "dict[str, int]"
    substituted_text_runs: int = 0


@dataclass(frozen=True)
class PageSize:
    """A page's size as displayed, in points (1/72 inch): ``width`` and ``height`` of the
    region a render covers, the page's ``/Rotate`` applied. :meth:`pixels` gives the pixels
    a render at a ``dpi`` has.
    """

    width: float
    height: float

    def pixels(self, dpi: float) -> "tuple[int, int]":
        """The pixels :meth:`Document.render_page` paints this size in at ``dpi``, by the
        native arithmetic painting sizes its bitmap with: each side ``points * (dpi / 72)``
        in single precision, rounded half away from zero, at least 1. That can be a pixel
        off exact arithmetic (396 points at 93 dpi paint 511 pixels), so
        ``72 * edge / points`` is only a candidate ``dpi`` for a side of ``edge`` pixels, to
        check here before rendering.
        """
        width, height = ctypes.c_uint32(), ctypes.c_uint32()
        get_library().unpdf_page_pixels(
            self.width, self.height, dpi, ctypes.byref(width), ctypes.byref(height)
        )
        return width.value, height.value


def _render(
    lib: ctypes.CDLL,
    handle: Any,
    page_number: int,
    dpi: float,
    region: str,
    max_work: "int | None",
    fallback_fonts: "Sequence[str | os.PathLike[str]]",
) -> RenderedPage:
    payload: "dict[str, Any]" = {"dpi": ctypes.c_float(dpi).value, "region": region}
    if fallback_fonts:
        payload["fallback_fonts"] = [os.fspath(path) for path in fallback_fonts]
    if max_work is not None:
        payload["max_work"] = max_work
    options = json.dumps(payload).encode("utf-8")
    out_len = ctypes.c_size_t(0)
    info = ctypes.c_void_p(None)
    result = lib.unpdf_render_page(
        handle,
        _page_number(page_number),
        options,
        ctypes.byref(out_len),
        ctypes.byref(info),
    )
    if not result:
        raise _native_error(lib)
    try:
        png = ctypes.string_at(result, out_len.value)
    finally:
        lib.unpdf_free_bytes(result, out_len.value)
    report = json.loads(_take_string(lib, info.value)) if info.value else {}
    return RenderedPage(
        png=png,
        width=int(report.get("width", 0)),
        height=int(report.get("height", 0)),
        gaps=dict(report.get("gaps", {})),
        substituted_text_runs=int(report.get("substituted_text_runs", 0)),
    )


class Document:
    """A PDF kept open, so its pages can be counted, rendered — and their statistics
    read — without reading the file again for every call.

    Opening reads the file's structure, and fails for a file that is not a PDF. The
    content is extracted the first time something needs it (:meth:`get_page_stats`,
    :meth:`get_tables`) — so an extraction error is raised there — and counting,
    measuring or rendering pages never needs it.

    Use it as a context manager, or call :meth:`close`::

        with unpdf.Document("report.pdf") as doc:
            for n in pages_to_reread:
                if doc.get_page_stats(n)["image_coverage"] > 0.9:
                    png = doc.render_page(n).png
    """

    def __init__(self, source: PdfSource, options: "dict[str, Any] | None" = None) -> None:
        self._lib = get_library()
        # Set before opening: a failed open raises here, and `__del__` still runs.
        self._handle: Any = None
        self._handle = _parse_file(self._lib, source, options, extract=False)

    @property
    def page_count(self) -> int:
        """The number of pages in the document's page tree — every page, whatever
        the ``pages`` option selects. Needs no extraction."""
        count = self._lib.unpdf_page_count(self._live())
        if count < 0:
            raise _native_error(self._lib)
        return count

    def page_size(self, page_number: int, region: str = "crop") -> PageSize:
        """A page's size (1-indexed) as :meth:`render_page` paints ``region`` of it,
        before painting anything — see :class:`PageSize`. Needs no extraction.

        Raises:
            UnpdfError: ``kind == ErrorKind.PAGE_OUT_OF_RANGE`` for a page the
                document does not have; ``RENDER`` for a box too large for a finite
                size; ``INVALID_ARGUMENT`` for an unknown ``region``.
        """
        if "\0" in region:
            raise UnpdfError(
                f'unpdf error: region must be "crop" or "media", got {region!r}',
                ErrorKind.INVALID_ARGUMENT,
            )
        result = self._lib.unpdf_page_size(
            self._live(), _page_number(page_number), region.encode("utf-8")
        )
        if not result:
            raise _native_error(self._lib)
        report = json.loads(_take_string(self._lib, result))
        return PageSize(width=float(report["width"]), height=float(report["height"]))

    def render_page(
        self,
        page_number: int,
        dpi: float = 150.0,
        region: str = "crop",
        max_work: "int | None" = None,
        fallback_fonts: "Sequence[str | os.PathLike[str]]" = (),
    ) -> RenderedPage:
        """Render a page (1-indexed) to a PNG — painted from the content this document
        was parsed from, so it is the same page text extraction reads.

        Args:
            page_number: Page number (1-indexed).
            dpi: Resolution; a page point is ``dpi / 72`` pixels.
            region: ``"crop"`` (what a viewer shows) or ``"media"`` (the whole sheet).
            max_work: The most work painting may take, in the pixels each step is
                charged — the page's own pixels, then what each fill, stroke, glyph,
                image, clip and layer covers. ``None`` (the default) is unbounded.
            fallback_fonts: Paths of fonts for text whose own font is not in the PDF
                and which no standard face can show, such as Korean: TrueType or
                OpenType files (of a collection, its first font). The first that has a
                character paints it, and the run is counted in
                ``substituted_text_runs``. Without them such text is left out and
                counted in ``gaps["text_runs"]``: fonts installed on the machine are
                not looked for.

        Raises:
            UnpdfError: ``kind == ErrorKind.PAGE_OUT_OF_RANGE`` for a page the
                document does not have; ``RASTER_STOPPED`` for a page that would take
                more than ``max_work``; ``INVALID_ARGUMENT`` for options it cannot use,
                a fallback font it cannot read among them.
        """
        return _render(
            self._lib, self._live(), page_number, dpi, region, max_work, fallback_fonts
        )

    def get_page_stats(self, page_number: int) -> "dict[str, Any]":
        """Statistics for a page — see :func:`get_page_stats`."""
        result = self._lib.unpdf_page_stats(self._live(), _page_number(page_number))
        if not result:
            raise _native_error(self._lib)
        return json.loads(_take_string(self._lib, result))

    def get_tables(self, tsv: bool = False) -> "list[dict[str, Any]]":
        """Every table as delimited text — see :func:`get_tables`."""
        return _tables(self._lib, self._live(), tsv)

    def close(self) -> None:
        """Release the document. Further calls raise ``ValueError``."""
        if self._handle:
            self._lib.unpdf_free_document(self._handle)
            self._handle = None

    def _live(self) -> Any:
        if not self._handle:
            raise ValueError("the document is closed")
        return self._handle

    def __enter__(self) -> "Document":
        return self

    def __exit__(self, *exc: object) -> None:
        self.close()

    def __del__(self) -> None:
        self.close()


def render_page(
    source: PdfSource,
    page_number: int,
    dpi: float = 150.0,
    region: str = "crop",
    options: "dict[str, Any] | None" = None,
    max_work: "int | None" = None,
    fallback_fonts: "Sequence[str | os.PathLike[str]]" = (),
) -> RenderedPage:
    """Render one page to a PNG. Opens the document for this call — to render
    several pages of one document, open it once with :class:`Document`. Rendering
    needs no text extraction, so none is done.
    """
    with Document(source, options) as doc:
        return doc.render_page(page_number, dpi, region, max_work, fallback_fonts)


def get_page_count(
    source: PdfSource, options: "dict[str, Any] | None" = None
) -> int:
    """
    Get the number of pages in a PDF file, read from its page tree without
    extracting anything — every page the document has, whatever the ``pages``
    option selects (``options`` is for opening it, such as a ``password``).

    Args:
        source: Path to the PDF file (``str`` or ``os.PathLike``), or the
            PDF's own bytes.
        options: Parsing options — see :data:`ParseOptions`. ``None`` (the
            default) uses unpdf's own defaults.

    Returns:
        The number of pages, or -1 if it could not be parsed.

    Raises:
        TypeError: If ``source`` is neither a path-like object nor bytes. A
            wrong-typed argument is a caller bug, not an unparsable PDF, so it is
            not folded into the ``-1`` return.
    """
    try:
        with Document(source, options) as doc:
            return doc.page_count
    except UnpdfError:
        return -1


def is_pdf(source: PdfSource, options: "dict[str, Any] | None" = None) -> bool:
    """
    Check whether a PDF can be parsed, by attempting to parse it.

    For a path this answers "is the file at this path a parsable PDF"; for bytes it
    answers the same question about the bytes themselves, without touching the
    filesystem.

    Args:
        source: Path to the file (``str`` or ``os.PathLike``), or PDF bytes.
        options: Parsing options — see :data:`ParseOptions`. ``None`` (the
            default) uses unpdf's own defaults.

    Returns:
        True if it can be parsed as a PDF, False otherwise — including when the
        path does not exist or the data is not a PDF.

    Raises:
        TypeError: If ``source`` is neither a path-like object nor bytes. A
            wrong-typed argument is a caller bug, not an unparsable PDF, so it is
            not folded into the ``False`` return.
    """
    lib = get_library()
    try:
        handle = _parse_file(lib, source, options)
    except UnpdfError:
        return False
    lib.unpdf_free_document(handle)
    return True


def version() -> str:
    """
    Get the version of the native unpdf library.

    Returns:
        Version string.
    """
    lib = get_library()
    ver = lib.unpdf_version()
    if ver:
        return ver.decode("utf-8")
    return "unknown"
