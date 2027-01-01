"""
Tests for unpdf Python bindings.
"""

import os
import pathlib
import sys
from pathlib import Path
import pytest

import unpdf


class TestVersion:
    """Tests for version function."""

    def test_version_returns_string(self):
        """Version should return a non-empty string."""
        ver = unpdf.version()
        assert isinstance(ver, str)
        assert len(ver) > 0


class TestIsPdf:
    """Tests for is_pdf function."""

    def test_non_existent_file(self):
        """Non-existent file should return False."""
        assert unpdf.is_pdf("non_existent_file.pdf") is False

    def test_non_pdf_file(self, tmp_path):
        """Non-PDF file should return False."""
        txt_file = tmp_path / "test.txt"
        txt_file.write_text("This is not a PDF")
        assert unpdf.is_pdf(str(txt_file)) is False


class TestGetPageCount:
    """Tests for get_page_count function."""

    def test_non_existent_file(self):
        """Non-existent file should return -1."""
        assert unpdf.get_page_count("non_existent_file.pdf") == -1


class TestToMarkdown:
    """Tests for to_markdown function."""

    def test_non_existent_file_raises(self):
        """Non-existent file should raise RuntimeError."""
        with pytest.raises(RuntimeError):
            unpdf.to_markdown("non_existent_file.pdf")


class TestToText:
    """Tests for to_text function."""

    def test_non_existent_file_raises(self):
        """Non-existent file should raise RuntimeError."""
        with pytest.raises(RuntimeError):
            unpdf.to_text("non_existent_file.pdf")


def _stream_object(dict_str: bytes, data: bytes) -> bytes:
    return dict_str + b"\nstream\n" + data + b"\nendstream"


def _assemble(objects: list[bytes]) -> bytes:
    """Assemble numbered objects into a minimal well-formed PDF."""
    pdf = bytearray(b"%PDF-1.4\n")
    offsets = []
    for idx, body in enumerate(objects):
        offsets.append(len(pdf))
        pdf += f"{idx + 1} 0 obj\n".encode()
        pdf += body
        pdf += b"\nendobj\n"
    xref_start = len(pdf)
    size = len(objects) + 1
    pdf += f"xref\n0 {size}\n0000000000 65535 f \n".encode()
    for offset in offsets:
        pdf += f"{offset:010} 00000 n \n".encode()
    pdf += (
        f"trailer\n<</Size {size}/Root 1 0 R>>\nstartxref\n{xref_start}\n%%EOF\n"
    ).encode()
    return bytes(pdf)


def _text_pdf() -> bytes:
    """One page with a single line of visible Helvetica text."""
    content = b"BT /F1 12 Tf 72 720 Td (Hello World) Tj ET\n"
    return _assemble([
        b"<</Type/Catalog/Pages 2 0 R>>",
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>",
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]"
        b"/Resources<</Font<</F1 5 0 R>>>>/Contents 4 0 R>>",
        _stream_object(b"<</Length %d>>" % len(content), content),
        b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>",
    ])


def _layered_pdf() -> bytes:
    """One page: visible text, text in a layer that is off, and white text."""
    content = (b"BT /F1 12 Tf 72 720 Td (Shown) Tj ET "
               b"/OC /L BDC BT /F1 12 Tf 72 680 Td (Layer) Tj ET EMC "
               b"1 g BT /F1 12 Tf 72 640 Td (White) Tj ET\n")
    return _assemble([
        b"<</Type/Catalog/Pages 2 0 R/OCProperties<</OCGs[6 0 R]/D<</OFF[6 0 R]>>>>>>",
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>",
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]"
        b"/Resources<</Font<</F1 5 0 R>>/Properties<</L 6 0 R>>>>/Contents 4 0 R>>",
        _stream_object(b"<</Length %d>>" % len(content), content),
        b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>",
        b"<</Type/OCG/Name(Draft)>>",
    ])


def _image_only_pdf() -> bytes:
    """One page drawn as a single full-page image, no text operators."""
    content = b"q 595 0 0 842 0 0 cm /Im0 Do Q\n"
    return _assemble([
        b"<</Type/Catalog/Pages 2 0 R>>",
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>",
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]"
        b"/Resources<</XObject<</Im0 5 0 R>>>>/Contents 4 0 R>>",
        _stream_object(b"<</Length %d>>" % len(content), content),
        _stream_object(
            b"<</Type/XObject/Subtype/Image/Width 1/Height 1/ColorSpace/DeviceGray"
            b"/BitsPerComponent 8/Length 1>>",
            b"\x80",
        ),
    ])


def _blank_page_pdf(page_entries: bytes) -> bytes:
    """One blank page whose dictionary holds ``page_entries``."""
    return _assemble([
        b"<</Type/Catalog/Pages 2 0 R>>",
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>",
        b"<</Type/Page/Parent 2 0 R" + page_entries + b">>",
    ])


def _cropped_page_pdf() -> bytes:
    """One blank A4 page with a 200 x 300 pt crop box, turned a quarter."""
    return _blank_page_pdf(b"/MediaBox[0 0 595 842]/CropBox[100 100 300 400]/Rotate 90")


def _unconverted_color_image_pdf() -> bytes:
    """One page drawn as a 1x1 image in a color space unpdf does not convert (a DeviceN
    whose transform it does not read)."""
    content = b"q 595 0 0 842 0 0 cm /Im0 Do Q\n"
    return _assemble([
        b"<</Type/Catalog/Pages 2 0 R>>",
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>",
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]"
        b"/Resources<</XObject<</Im0 5 0 R>>>>/Contents 4 0 R>>",
        _stream_object(b"<</Length %d>>" % len(content), content),
        _stream_object(
            b"<</Type/XObject/Subtype/Image/Width 1/Height 1"
            b"/ColorSpace[/DeviceN[/A/B/C]/DeviceRGB<</FunctionType 9>>]"
            b"/BitsPerComponent 8/Length 3>>",
            b"\x80\x80\x80",
        ),
    ])


def _lost_page_pdf() -> bytes:
    """Declares two pages, but its second kid points at an object that is not there.

    The shape a damaged page tree takes: one page survives, one is lost, and the
    parse still succeeds — which is exactly why it has to be reported.
    """
    content = b"BT /F1 12 Tf 72 720 Td (Page one) Tj ET\n"
    return _assemble([
        b"<</Type/Catalog/Pages 2 0 R>>",
        b"<</Type/Pages/Kids[3 0 R 99 0 R]/Count 2>>",
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]"
        b"/Resources<</Font<</F1 5 0 R>>>>/Contents 4 0 R>>",
        _stream_object(b"<</Length %d>>" % len(content), content),
        b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>",
    ])


def _suppressed_text_run_pdf() -> bytes:
    """One page whose text uses an Identity-H composite font with no
    ``ToUnicode`` map and no embedded cmap — the decoder has no way to turn its
    CIDs into characters, so the run is discarded and counted as suppressed.

    Mirrors the Rust fixture in ``tests/suppression_reporting_test.rs``.
    """
    content = b"BT /F1 12 Tf 72 720 Td (\\001\\102\\001\\103) Tj ET\n"
    return _assemble([
        b"<</Type/Catalog/Pages 2 0 R>>",
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>",
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]"
        b"/Resources<</Font<</F1 5 0 R>>>>/Contents 4 0 R>>",
        _stream_object(b"<</Length %d>>" % len(content), content),
        b"<</Type/Font/Subtype/Type0/BaseFont/NoMap/Encoding/Identity-H"
        b"/DescendantFonts[6 0 R]>>",
        b"<</Type/Font/Subtype/CIDFontType2/BaseFont/NoMap"
        b"/CIDSystemInfo<</Registry(Adobe)/Ordering(Identity)/Supplement 0>>>>",
    ])


def _undecodable_content_pdf() -> bytes:
    """One page whose only content stream claims ``FlateDecode`` but holds bytes no
    decoder accepts (no zlib header begins 0xFF 0xFF).

    Mirrors ``undecodable_content_pdf`` in ``tests/common/mod.rs``.
    """
    not_flate = b"\xff" * 16
    return _assemble([
        b"<</Type/Catalog/Pages 2 0 R>>",
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>",
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]"
        b"/Resources<</Font<</F1 5 0 R>>>>/Contents 4 0 R>>",
        _stream_object(
            b"<</Length %d/Filter/FlateDecode>>" % len(not_flate), not_flate
        ),
        b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>",
    ])


def _form_xobject_text_pdf() -> bytes:
    """One page whose content only paints a Form XObject; the text lives in the form."""
    page = b"q /Fm1 Do Q\n"
    form = b"BT /F1 24 Tf 72 700 Td (Hello from form xobject) Tj ET\n"
    return _assemble([
        b"<</Type/Catalog/Pages 2 0 R>>",
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>",
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]"
        b"/Resources<</XObject<</Fm1 6 0 R>>>>/Contents 4 0 R>>",
        _stream_object(b"<</Length %d>>" % len(page), page),
        b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>",
        _stream_object(
            b"<</Type/XObject/Subtype/Form/BBox[0 0 612 792]"
            b"/Resources<</Font<</F1 5 0 R>>>>/Length %d>>" % len(form),
            form,
        ),
    ])


def _jpeg_pdf(width: int, height: int) -> bytes:
    """One page with a single ``DCTDecode``-tagged image XObject of the given size.

    The bytes are not a real decodable JPEG — nothing decodes them — but the
    ``Filter`` entry is what the parser uses to classify a resource as an encoded
    image it hands on as is.
    """
    content = b"q 595 0 0 842 0 0 cm /Im0 Do Q\n"
    return _assemble([
        b"<</Type/Catalog/Pages 2 0 R>>",
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>",
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]"
        b"/Resources<</XObject<</Im0 5 0 R>>>>/Contents 4 0 R>>",
        _stream_object(b"<</Length %d>>" % len(content), content),
        _stream_object(
            b"<</Type/XObject/Subtype/Image/Width %d/Height %d/ColorSpace/DeviceRGB"
            b"/BitsPerComponent 8/Filter/DCTDecode/Length 4>>" % (width, height),
            b"\xff\xd8\xff\xd9",
        ),
    ])


class TestParseOptions:
    """``options`` — the C ABI surface for ``ParseOptions``, previously unreachable
    from this binding (no ``ParseOptions`` field at all reached C# or
    Python, both routed through the same option-less C ABI entry points)."""

    def test_no_options_matches_previous_behavior(self):
        info = unpdf.get_info(_jpeg_pdf(100, 100))
        assert info["resource_count"] == 0

    def test_extract_resources_populates_resource_inventory(self):
        info = unpdf.get_info(
            _jpeg_pdf(100, 100), options={"extract_resources": True}
        )
        assert info["resource_count"] == 1

    def test_raw_undecoded_images_never_surfaced(self):
        # Samples unpdf cannot convert (a DeviceN image whose transform it does not
        # read) are a buffer most GetResourceData callers cannot use, and must never
        # appear regardless of `min_image_dimension`.
        info = unpdf.get_info(
            _unconverted_color_image_pdf(),
            options={"extract_resources": True, "min_image_dimension": 0},
        )
        assert info["resource_count"] == 0

    def test_unfiltered_samples_surface_as_png(self):
        # An image with no filter is samples like a FlateDecode one, and is re-encoded
        # the same way.
        options = {"extract_resources": True, "min_image_dimension": 0}
        ids = unpdf.get_resource_ids(_image_only_pdf(), options=options)
        assert len(ids) == 1
        info = unpdf.get_resource_info(_image_only_pdf(), ids[0], options=options)
        assert info["mime_type"] == "image/png"

    def test_min_image_dimension_drops_small_images_by_default(self):
        info = unpdf.get_info(_jpeg_pdf(10, 10), options={"extract_resources": True})
        assert info["resource_count"] == 0

    def test_min_image_dimension_zero_keeps_small_images(self):
        info = unpdf.get_info(
            _jpeg_pdf(10, 10),
            options={"extract_resources": True, "min_image_dimension": 0},
        )
        assert info["resource_count"] == 1

    def test_malformed_options_json_raises_invalid_argument(self):
        # `options` must be JSON-serializable; a non-serializable value raises in
        # Python before any native call, which is the correct place for it to fail.
        with pytest.raises(TypeError):
            unpdf.get_info(_jpeg_pdf(10, 10), options={"extract_resources": object()})

    def test_misspelled_option_raises_invalid_argument(self):
        # A misspelled key would otherwise parse with the default and leave the
        # resource inventory empty with no sign of why.
        with pytest.raises(unpdf.UnpdfError) as raised:
            unpdf.get_info(_jpeg_pdf(10, 10), options={"extract_resource": True})
        assert raised.value.kind == unpdf.ErrorKind.INVALID_ARGUMENT
        assert "extract_resource" in str(raised.value)

    def test_omit_running_heads_is_a_known_option(self):
        # Accepted (a misspelling of it raises, as above), and off by default.
        pdf = _jpeg_pdf(10, 10)
        assert unpdf.to_markdown(pdf, options={"omit_running_heads": True}) == unpdf.to_markdown(pdf)
        with pytest.raises(unpdf.UnpdfError) as raised:
            unpdf.to_markdown(pdf, options={"omit_running_head": True})
        assert raised.value.kind == unpdf.ErrorKind.INVALID_ARGUMENT

    def test_keep_unconfirmed_page_numbers_is_a_known_option(self):
        pdf = _jpeg_pdf(10, 10)
        kept = unpdf.to_markdown(pdf, options={"keep_unconfirmed_page_numbers": True})
        assert kept == unpdf.to_markdown(pdf)
        with pytest.raises(unpdf.UnpdfError) as raised:
            unpdf.to_markdown(pdf, options={"keep_page_numbers": True})
        assert raised.value.kind == unpdf.ErrorKind.INVALID_ARGUMENT

    def test_a_page_the_document_does_not_have_raises_page_out_of_range(self):
        # Parsed quietly, the selection would read as a document with no text.
        with pytest.raises(unpdf.UnpdfError) as raised:
            unpdf.get_info(_jpeg_pdf(10, 10), options={"pages": {"pages": [5]}})
        assert raised.value.kind == unpdf.ErrorKind.PAGE_OUT_OF_RANGE

    def test_options_reaches_file_path_entry_point_too(self, tmp_path):
        path = tmp_path / "jpeg.pdf"
        path.write_bytes(_jpeg_pdf(100, 100))
        info = unpdf.get_info(str(path), options={"extract_resources": True})
        assert info["resource_count"] == 1


class TestTextAViewerDoesNotShow:
    def test_hidden_layers_are_left_out_unless_asked_for(self):
        pdf = _layered_pdf()
        assert unpdf.to_text(pdf).split() == ["Shown", "White"]
        assert unpdf.get_page_stats(pdf, 1)["hidden_layer_text_chars"] == 5
        assert unpdf.get_omissions(pdf) == [
            {
                "reason": "hidden",
                "unit": "characters",
                "count": 5,
                "lost": False,
                "option": "include_hidden_layers",
            }
        ]
        options = {"include_hidden_layers": True}
        assert unpdf.to_text(pdf, options=options).split() == ["Shown", "Layer", "White"]
        assert unpdf.get_omissions(pdf, options=options) == []

    def test_unseen_text_is_listed_with_why(self):
        stats = unpdf.get_page_stats(_layered_pdf(), 1)
        white = {"reason": "background_color", "text": "White", "image_layer": False}
        assert stats["unseen_text"] == [white]

    def test_unseen_text_is_left_out_on_request(self):
        pdf = _layered_pdf()
        assert unpdf.to_text(pdf).split() == ["Shown", "White"]
        assert unpdf.to_text(pdf, options={"omit_unseen_text": True}).split() == ["Shown"]


class TestResourceAccessors:
    """``get_resource_ids`` / ``get_resource_info`` / ``get_resource_data`` — the
    Python binding declared these native functions in ``_native.py`` but never
    exposed them; ``resource_count`` was reachable but nothing to retrieve the
    resources themselves was."""

    def test_no_extract_resources_returns_empty_list(self):
        assert unpdf.get_resource_ids(_jpeg_pdf(100, 100)) == []

    def test_get_resource_ids_lists_extracted_resources(self):
        ids = unpdf.get_resource_ids(
            _jpeg_pdf(100, 100), options={"extract_resources": True}
        )
        assert len(ids) == 1
        # The id the rendered Markdown references, extension included.
        assert ids == ["page1_Im0.jpg"]

    def test_get_resource_info_reports_metadata(self):
        options = {"extract_resources": True}
        data = _jpeg_pdf(100, 100)
        [resource_id] = unpdf.get_resource_ids(data, options=options)

        info = unpdf.get_resource_info(data, resource_id, options=options)
        assert info["width"] == 100
        assert info["height"] == 100
        assert info["type"] == "image"
        assert info["page"] == 1

    def test_get_resource_data_returns_bytes(self):
        options = {"extract_resources": True}
        data = _jpeg_pdf(100, 100)
        [resource_id] = unpdf.get_resource_ids(data, options=options)

        resource_bytes = unpdf.get_resource_data(data, resource_id, options=options)
        assert resource_bytes == b"\xff\xd8\xff\xd9"

    def test_get_resource_info_unknown_id_raises(self):
        with pytest.raises(RuntimeError) as exc_info:
            unpdf.get_resource_info(
                _jpeg_pdf(100, 100), "nonexistent", options={"extract_resources": True}
            )
        assert exc_info.value.kind == unpdf.ErrorKind.RESOURCE_NOT_FOUND

    def test_get_resource_data_unknown_id_raises(self):
        with pytest.raises(RuntimeError) as exc_info:
            unpdf.get_resource_data(
                _jpeg_pdf(100, 100), "nonexistent", options={"extract_resources": True}
            )
        assert exc_info.value.kind == unpdf.ErrorKind.RESOURCE_NOT_FOUND


class TestInputForms:
    """A PDF may be given as a path, a path-like object, or its own bytes.

    All three must reach the same result: the native library has both a file and a
    bytes entry point, so requiring callers to write PDFs to disk first — or to pass
    ``str(Path(...))`` — would be an artificial limit of this binding alone.
    """

    def test_str_path_pathlike_and_bytes_agree(self, tmp_path):
        pdf_file = tmp_path / "text.pdf"
        data = _text_pdf()
        pdf_file.write_bytes(data)

        expected = unpdf.to_markdown(str(pdf_file))
        assert unpdf.to_markdown(pdf_file) == expected  # pathlib.Path
        assert unpdf.to_markdown(data) == expected  # bytes
        assert unpdf.to_markdown(bytearray(data)) == expected  # bytearray

    def test_bytes_reach_every_entry_point(self):
        data = _text_pdf()
        assert unpdf.get_page_count(data) == 1
        assert unpdf.is_pdf(data) is True
        assert unpdf.get_info(data)["section_count"] == 1
        assert unpdf.get_extraction_quality(data)["char_count"] > 0
        assert unpdf.get_page_stats(data, 1)["page"] == 1
        assert unpdf.to_text(data)
        assert unpdf.to_json(data)

    def test_empty_bytes_is_classified_not_a_crash(self):
        with pytest.raises(unpdf.UnpdfError) as excinfo:
            unpdf.to_markdown(b"")
        assert excinfo.value.kind == unpdf.ErrorKind.INVALID_ARGUMENT

    def test_garbage_bytes_are_classified(self):
        with pytest.raises(unpdf.UnpdfError) as excinfo:
            unpdf.to_markdown(b"not a pdf")
        assert excinfo.value.kind == unpdf.ErrorKind.UNKNOWN_FORMAT

    def test_soft_failure_paths_still_soft_for_bytes(self):
        # These two report failure by return value rather than by raising; bytes input
        # must not turn that into an exception.
        assert unpdf.is_pdf(b"not a pdf") is False
        assert unpdf.get_page_count(b"not a pdf") == -1
        assert unpdf.is_pdf(b"") is False
        assert unpdf.get_page_count(b"") == -1
        assert unpdf.is_pdf("does-not-exist.pdf") is False
        assert unpdf.get_page_count("does-not-exist.pdf") == -1

    @pytest.mark.parametrize("bad", [None, 123, 4.5, ["x.pdf"]])
    def test_wrong_type_raises_rather_than_reporting_a_bad_pdf(self, bad):
        # A wrong-typed argument is a caller bug, not an unparsable PDF. Folding it into
        # the False/-1 return would hide the mistake at the call site.
        with pytest.raises(TypeError):
            unpdf.is_pdf(bad)
        with pytest.raises(TypeError):
            unpdf.get_page_count(bad)
        with pytest.raises(TypeError):
            unpdf.to_markdown(bad)


class TestGetExtractionQuality:
    """Tests for get_extraction_quality function."""

    def test_image_only_pdf_reports_scan(self, tmp_path):
        """Image-only PDF should be flagged as a scan (no text layer)."""
        pdf_file = tmp_path / "scan.pdf"
        pdf_file.write_bytes(_image_only_pdf())
        quality = unpdf.get_extraction_quality(str(pdf_file))
        assert quality["is_scan_pdf"] is True
        assert quality["char_count"] == 0

    def test_text_pdf_reports_text(self, tmp_path):
        """Text PDF should not be flagged as a scan."""
        pdf_file = tmp_path / "text.pdf"
        pdf_file.write_bytes(_text_pdf())
        quality = unpdf.get_extraction_quality(str(pdf_file))
        assert quality["is_scan_pdf"] is False
        assert quality["char_count"] > 0

    def test_intact_pdf_reports_complete(self, tmp_path):
        """An intact document must not claim damage."""
        pdf_file = tmp_path / "text.pdf"
        pdf_file.write_bytes(_text_pdf())
        quality = unpdf.get_extraction_quality(str(pdf_file))
        assert quality["pages_incomplete"] is False
        assert quality["declared_page_count"] == 1
        assert quality["unresolved_page_nodes"] == 0
        assert quality["skipped_object_count"] == 0
        assert quality["undecodable_content_streams"] == 0
        assert quality["xref_reconstructed"] is False

    def test_truncated_pdf_reports_xref_reconstructed(self, tmp_path):
        """A document cut short before its cross-reference table is read, and says so."""
        pdf = _text_pdf()
        pdf_file = tmp_path / "truncated.pdf"
        pdf_file.write_bytes(pdf[: pdf.rindex(b"xref")])
        quality = unpdf.get_extraction_quality(str(pdf_file))
        assert quality["xref_reconstructed"] is True
        assert quality["char_count"] > 0

    def test_damaged_page_tree_reports_incomplete(self, tmp_path):
        """Silently dropped pages must be observable.

        Parsing succeeds and reports one page, so without these fields the caller
        cannot tell this apart from a genuine one-page document.
        """
        pdf_file = tmp_path / "damaged.pdf"
        pdf_file.write_bytes(_lost_page_pdf())
        quality = unpdf.get_extraction_quality(str(pdf_file))
        assert quality["pages_incomplete"] is True
        assert quality["declared_page_count"] == 2
        assert quality["unresolved_page_nodes"] >= 1

    def test_non_existent_file_raises(self):
        """Non-existent file should raise RuntimeError."""
        with pytest.raises(RuntimeError):
            unpdf.get_extraction_quality("non_existent_file.pdf")


class TestGetPageStats:
    """Tests for get_page_stats function."""

    def test_image_only_page(self, tmp_path):
        """Image-only page: no text ops, at least one image op."""
        pdf_file = tmp_path / "scan.pdf"
        pdf_file.write_bytes(_image_only_pdf())
        stats = unpdf.get_page_stats(str(pdf_file), 1)
        assert stats["text_op_count"] == 0
        assert stats["image_op_count"] >= 1
        assert stats["ocr_text_suppressed"] is False
        # How well the page was read: a full-page scan, no text to order.
        assert stats["image_coverage"] == pytest.approx(1.0, abs=1e-3)
        assert stats["rotation"] == 0
        assert stats["column_count"] == 0
        assert stats["ambiguous_layout_regions"] == 0

    def test_form_drawn_page(self):
        """Text drawn through a Form XObject is text, and the form is not an image."""
        stats = unpdf.get_page_stats(_form_xobject_text_pdf(), 1)
        assert stats["text_op_count"] == 1
        assert stats["image_op_count"] == 0
        assert stats["form_op_count"] == 1
        assert "Hello from form xobject" in unpdf.to_text(_form_xobject_text_pdf())

    def test_text_page(self, tmp_path):
        """Text page: text ops present, no image ops."""
        pdf_file = tmp_path / "text.pdf"
        pdf_file.write_bytes(_text_pdf())
        stats = unpdf.get_page_stats(str(pdf_file), 1)
        assert stats["text_op_count"] >= 1
        assert stats["image_op_count"] == 0

    def test_out_of_range_page_raises(self, tmp_path):
        """Out-of-range page should raise RuntimeError."""
        pdf_file = tmp_path / "text.pdf"
        pdf_file.write_bytes(_text_pdf())
        with pytest.raises(RuntimeError):
            unpdf.get_page_stats(str(pdf_file), 99)

    def test_unresolvable_font_reports_suppressed_text_runs(self, tmp_path):
        """The per-page count is what the document-level total is built from, so
        a consumer discriminating causes across pages in a mixed-quality document
        needs it here too, not just from ``get_extraction_quality``.
        """
        pdf_file = tmp_path / "suppressed.pdf"
        pdf_file.write_bytes(_suppressed_text_run_pdf())
        stats = unpdf.get_page_stats(str(pdf_file), 1)
        quality = unpdf.get_extraction_quality(str(pdf_file))
        assert stats["suppressed_text_runs"] > 0
        assert stats["suppressed_text_runs"] == quality["suppressed_text_runs"]

    def test_unresolvable_font_is_named_in_unreadable_fonts(self, tmp_path):
        """Which font lost the runs and why is on the page that lost them; the
        runs add up to the page's ``suppressed_text_runs`` and the codes to its
        ``suppressed_text_codes``."""
        pdf_file = tmp_path / "suppressed.pdf"
        pdf_file.write_bytes(_suppressed_text_run_pdf())
        stats = unpdf.get_page_stats(str(pdf_file), 1)
        assert stats["unreadable_fonts"] == [
            {"name": "NoMap", "reason": "composite_unresolved", "runs": 1, "codes": 2}
        ]
        assert (
            sum(f["runs"] for f in stats["unreadable_fonts"])
            == stats["suppressed_text_runs"]
        )
        assert (
            sum(f["codes"] for f in stats["unreadable_fonts"])
            == stats["suppressed_text_codes"]
            == 2
        )

    def test_readable_page_has_no_unreadable_fonts(self, tmp_path):
        pdf_file = tmp_path / "plain.pdf"
        pdf_file.write_bytes(_text_pdf())
        assert unpdf.get_page_stats(str(pdf_file), 1)["unreadable_fonts"] == []

    def test_undecodable_content_stream_is_reported(self, tmp_path):
        """Lenient parsing keeps a page whose content stream cannot be decoded, as an
        empty page — without this count the loss reads exactly like a blank page.
        """
        pdf_file = tmp_path / "undecodable.pdf"
        pdf_file.write_bytes(_undecodable_content_pdf())
        stats = unpdf.get_page_stats(str(pdf_file), 1)
        quality = unpdf.get_extraction_quality(str(pdf_file))
        assert stats["undecodable_content_streams"] == 1
        assert quality["undecodable_content_streams"] == 1


class TestDtoFieldCoverage:
    """Canary for the field-drift bug class the C# binding hit:
    a hand-maintained strongly-typed DTO silently stops mapping a field the
    native FFI JSON still sends, because JSON deserialization ignores unknown
    keys by default.

    This binding is structurally immune today — ``get_extraction_quality``/
    ``get_page_stats`` return the parsed JSON dict as-is, with no intermediate
    typed model to fall out of sync — so there is nothing to reflect over here
    the way ``Unpdf.Tests/DtoFieldCoverageTests.cs`` does for the C# DTOs.
    These tests exist to keep that invariant visible: if a future change
    introduces a dataclass/typed model for either function, one of these
    assertions breaks, which is the signal to add the equivalent reflection
    coverage test rather than let the same drift risk back in unguarded.
    """

    def test_get_extraction_quality_returns_plain_dict(self, tmp_path):
        pdf_file = tmp_path / "text.pdf"
        pdf_file.write_bytes(_text_pdf())
        quality = unpdf.get_extraction_quality(str(pdf_file))
        assert type(quality) is dict

    def test_get_page_stats_returns_plain_dict(self, tmp_path):
        pdf_file = tmp_path / "text.pdf"
        pdf_file.write_bytes(_text_pdf())
        stats = unpdf.get_page_stats(str(pdf_file), 1)
        assert type(stats) is dict


def _bordered_table_pdf() -> bytes:
    """One page with a ruled 2x2 grid holding Name | Age over Alice | 30."""
    content = (
        b"2 w 70 660 m 70 700 l S 170 660 m 170 700 l S 270 660 m 270 700 l S "
        b"70 700 m 270 700 l S 70 680 m 270 680 l S 70 660 m 270 660 l S "
        b"BT /F1 12 Tf 80 690 Td (Name) Tj ET BT /F1 12 Tf 180 690 Td (Age) Tj ET "
        b"BT /F1 12 Tf 80 670 Td (Alice) Tj ET BT /F1 12 Tf 180 670 Td (30) Tj ET\n"
    )
    return _assemble([
        b"<</Type/Catalog/Pages 2 0 R>>",
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>",
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]"
        b"/Resources<</Font<</F1 5 0 R>>>>/Contents 4 0 R>>",
        _stream_object(b"<</Length %d>>" % len(content), content),
        b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>",
    ])


class TestGetTables:
    """Tables as delimited text: ``get_tables`` and ``Document.get_tables``."""

    def test_a_table_comes_as_csv_with_its_place(self, tmp_path):
        pdf_file = tmp_path / "table.pdf"
        pdf_file.write_bytes(_bordered_table_pdf())
        assert unpdf.get_tables(str(pdf_file)) == [
            {"page": 1, "index": 1, "text": "Name,Age\r\nAlice,30\r\n"}
        ]

    def test_tsv_separates_fields_with_tabs(self, tmp_path):
        with unpdf.Document(_bordered_table_pdf()) as doc:
            assert doc.get_tables(tsv=True)[0]["text"] == "Name\tAge\r\nAlice\t30\r\n"

    def test_a_document_without_tables_has_none(self):
        assert unpdf.get_tables(_text_pdf()) == []


class TestToJson:
    """Tests for to_json function."""

    def test_non_existent_file_raises(self):
        """Non-existent file should raise RuntimeError."""
        with pytest.raises(RuntimeError):
            unpdf.to_json("non_existent_file.pdf")


class TestGetInfo:
    """Tests for get_info function."""

    def test_non_existent_file_raises(self):
        """Non-existent file should raise RuntimeError."""
        with pytest.raises(RuntimeError):
            unpdf.get_info("non_existent_file.pdf")


class TestErrorKind:
    """Failure classification: ``UnpdfError.kind``."""

    def test_missing_file_is_classified_as_io(self):
        """A missing file is an I/O failure, distinguishable from a damaged PDF."""
        with pytest.raises(unpdf.UnpdfError) as excinfo:
            unpdf.to_text("definitely-not-a-real-file-9f3a.pdf")
        assert excinfo.value.kind == unpdf.ErrorKind.IO

    def test_non_pdf_input_is_classified(self, tmp_path):
        """Any failure must carry a reason — a message with kind NONE is useless."""
        junk = tmp_path / "not.pdf"
        junk.write_text("this is plainly not a PDF at all")
        with pytest.raises(unpdf.UnpdfError) as excinfo:
            unpdf.to_text(str(junk))
        assert excinfo.value.kind != unpdf.ErrorKind.NONE

    def test_out_of_range_page_is_classified(self, tmp_path):
        """Page range failures are distinguishable from parse failures."""
        pdf_file = tmp_path / "text.pdf"
        pdf_file.write_bytes(_text_pdf())
        with pytest.raises(unpdf.UnpdfError) as excinfo:
            unpdf.get_page_stats(str(pdf_file), 99)
        assert excinfo.value.kind == unpdf.ErrorKind.PAGE_OUT_OF_RANGE

    def test_unpdf_error_is_a_runtime_error(self):
        """Callers written against the pre-classification API keep working."""
        assert issubclass(unpdf.UnpdfError, RuntimeError)

    def test_error_kind_values_match_the_native_abi(self):
        """These numbers are duplicated from unpdf.h; pin them so drift fails loudly."""
        assert {k.name: int(k) for k in unpdf.ErrorKind} == {
            "NONE": 0,
            "OTHER": 1,
            "IO": 2,
            "UNKNOWN_FORMAT": 3,
            "UNSUPPORTED_VERSION": 4,
            "PDF_PARSE": 5,
            "ENCRYPTED": 6,
            "INVALID_PASSWORD": 7,
            "CORRUPTED": 8,
            "MISSING_OBJECT": 9,
            "FONT_DECODE": 10,
            "IMAGE_EXTRACT": 11,
            "RENDER": 12,
            "TEXT_EXTRACT": 13,
            "PAGE_OUT_OF_RANGE": 14,
            "INVALID_PAGE_RANGE": 15,
            "RESOURCE_NOT_FOUND": 16,
            "ENCODING": 17,
            "RASTER_STOPPED": 18,
            "INVALID_ARGUMENT": 100,
            "PANIC": 101,
            "INVALID_OUTPUT": 102,
        }

    def test_unknown_kind_is_preserved_as_int(self):
        """A future native build may report a reason this package predates."""
        err = unpdf.UnpdfError("from the future", 9999)
        assert err.kind == 9999


class TestRenderOptions:
    """A render option is only real to a Python caller once it reaches the
    renderer. An ignored option does not fail: the call succeeds and simply does
    not do what was asked."""

    def test_refine_does_not_error_when_enabled(self, tmp_path):
        path = tmp_path / "text.pdf"
        path.write_bytes(_text_pdf())
        markdown = unpdf.to_markdown(str(path), render_options={"refine": True})
        assert "Hello World" in markdown

    def test_max_heading_level_reaches_the_renderer(self):
        # A heading level outside 1-6 is refused, which only happens if the key
        # reaches the native options at all.
        with pytest.raises(unpdf.UnpdfError) as raised:
            unpdf.to_markdown(_text_pdf(), render_options={"max_heading_level": 9})
        assert raised.value.kind == unpdf.ErrorKind.INVALID_ARGUMENT

    def test_every_table_fallback_is_accepted(self):
        # "repeat" is a value the native options know, not a misspelling.
        for fallback in ("markdown", "html", "repeat"):
            markdown = unpdf.to_markdown(
                _text_pdf(), render_options={"table_fallback": fallback}
            )
            assert "Hello World" in markdown, fallback

    def test_misspelled_render_option_raises_invalid_argument(self):
        with pytest.raises(unpdf.UnpdfError) as raised:
            unpdf.to_markdown(_text_pdf(), render_options={"page_marker": "comment"})
        assert raised.value.kind == unpdf.ErrorKind.INVALID_ARGUMENT
        assert "page_marker" in str(raised.value)

    def test_a_page_the_document_does_not_have_raises_page_out_of_range(self):
        with pytest.raises(unpdf.UnpdfError) as raised:
            unpdf.to_markdown(_text_pdf(), render_options={"pages": {"pages": [5]}})
        assert raised.value.kind == unpdf.ErrorKind.PAGE_OUT_OF_RANGE

    def test_page_markers_off_by_default(self, tmp_path):
        path = tmp_path / "text.pdf"
        path.write_bytes(_text_pdf())
        assert "<!-- page " not in unpdf.to_markdown(str(path))

    def test_page_markers_marks_page_boundaries(self, tmp_path):
        path = tmp_path / "text.pdf"
        path.write_bytes(_text_pdf())
        markdown = unpdf.to_markdown(str(path), render_options={"page_markers": "comment"})
        assert "<!-- page 1 -->" in markdown

    def test_page_markers_does_not_imply_frontmatter(self, tmp_path):
        path = tmp_path / "text.pdf"
        path.write_bytes(_text_pdf())
        markdown = unpdf.to_markdown(str(path), render_options={"page_markers": "comment"})
        assert not markdown.startswith("---")

    def test_options_combine(self, tmp_path):
        path = tmp_path / "text.pdf"
        path.write_bytes(_text_pdf())
        markdown = unpdf.to_markdown(
            str(path),
            render_options={"include_frontmatter": True, "page_markers": "comment"},
        )
        assert markdown.startswith("---")
        assert "<!-- page 1 -->" in markdown


class TestNativeStringResults:
    """Strings the native library hands over: empty is a result, and each is freed."""

    def test_document_without_text_converts_to_empty_strings(self):
        """A page with nothing to extract is not a failure.

        An empty native string used to come back as ``b""`` and be read as the null
        that signals an error, so every converter raised ``UnpdfError`` with kind 0
        ("Unknown error") on an image-only page.
        """
        pdf = _image_only_pdf()
        assert unpdf.to_text(pdf).strip() == ""
        assert unpdf.to_markdown(pdf).strip() == ""
        assert isinstance(unpdf.to_json(pdf), str)

    def test_every_returned_string_is_given_back(self, monkeypatch):
        """Each string the library allocates is released through unpdf_free_string."""
        from unpdf._native import get_library

        lib = get_library()
        freed = []
        native_free = lib.unpdf_free_string

        def counting_free(ptr):
            freed.append(ptr)
            native_free(ptr)

        monkeypatch.setattr(lib, "unpdf_free_string", counting_free)
        pdf = _text_pdf()
        unpdf.to_markdown(pdf)
        unpdf.to_text(pdf)
        unpdf.to_json(pdf)
        unpdf.get_extraction_quality(pdf)
        unpdf.get_page_stats(pdf, 1)
        unpdf.get_resource_ids(pdf)
        assert len(freed) == 6
        assert all(freed)


class TestRenderPage:
    """Rendering a page to a PNG, through a document kept open."""

    def test_render_page_is_a_png_of_the_page(self):
        with unpdf.Document(_image_only_pdf()) as doc:
            page = doc.render_page(1, dpi=72)
        assert page.png[:8] == b"\x89PNG\r\n\x1a\n"
        # An A4 page: 595 x 842 points, one pixel each at 72 dpi.
        assert (page.width, page.height) == (595, 842)
        assert int.from_bytes(page.png[16:20], "big") == 595
        assert all(v == 0 for v in page.gaps.values())

    def test_one_open_document_serves_stats_and_renders(self):
        with unpdf.Document(_image_only_pdf()) as doc:
            assert doc.get_page_stats(1)["image_coverage"] == pytest.approx(1.0, abs=1e-3)
            first = doc.render_page(1, dpi=36)
            second = doc.render_page(1, dpi=36, region="media")
        assert first.png == second.png  # no crop box: the crop box is the media box

    def test_a_standard_font_that_is_not_embedded_is_drawn_in_a_stand_in_face(self, tmp_path):
        pdf_file = tmp_path / "text.pdf"
        pdf_file.write_bytes(_text_pdf())
        page = unpdf.render_page(str(pdf_file), 1)
        assert page.width == 1240  # 150 dpi by default
        assert page.gaps["text_runs"] == 0
        assert page.substituted_text_runs >= 1

    def test_page_size_is_the_size_render_page_paints_at_72_dpi(self):
        with unpdf.Document(_cropped_page_pdf()) as doc:
            size = doc.page_size(1)
            assert (size.width, size.height) == (300.0, 200.0)
            whole = doc.page_size(1, region="media")
            assert (whole.width, whole.height) == (842.0, 595.0)
            page = doc.render_page(1, dpi=72)
        assert (page.width, page.height) == (300, 200)

    def test_a_dpi_from_the_page_size_paints_the_long_edge_of_a_common_page(self):
        with unpdf.Document(_cropped_page_pdf()) as doc:
            size = doc.page_size(1)
            page = doc.render_page(1, dpi=72 * 1024 / max(size.width, size.height))
        assert (page.width, page.height) == (1024, 683)

    def test_pixels_are_the_pixels_render_page_paints(self):
        with unpdf.Document(_blank_page_pdf(b"/MediaBox[0 0 396 612]")) as doc:
            size = doc.page_size(1)
            page = doc.render_page(1, dpi=93)
        assert size.pixels(93) == (page.width, page.height) == (511, 791)

    def test_a_dpi_from_the_page_size_is_a_candidate_pixels_checks(self):
        with unpdf.Document(_blank_page_pdf(b"/MediaBox[0 0 842 0.00001]")) as doc:
            size = doc.page_size(1)
            dpi = 72 * 5_000_014 / max(size.width, size.height)
            page = doc.render_page(1, dpi=dpi)
        assert size.pixels(dpi) == (page.width, page.height) == (5_000_015, 1)

    def test_pixels_and_render_page_take_a_dpi_to_the_same_float(self):
        dpi = 91.00000381469727
        with unpdf.Document(_blank_page_pdf(b"/MediaBox[0 0 612 792]")) as doc:
            size = doc.page_size(1)
            page = doc.render_page(1, dpi=dpi)
        assert size.pixels(dpi) == (page.width, page.height)

    def test_a_page_number_a_c_int_cannot_hold_is_out_of_range(self):
        pdf = _image_only_pdf()
        with unpdf.Document(pdf) as doc:
            calls = (
                doc.page_size,
                doc.render_page,
                doc.get_page_stats,
                lambda page_number: unpdf.render_page(pdf, page_number),
                lambda page_number: unpdf.get_page_stats(pdf, page_number),
            )
            for call in calls:
                for page_number in (4294967297, -4294967295, 10**5000 + 1, 1 - 10**5000):
                    with pytest.raises(unpdf.UnpdfError) as err:
                        call(page_number)
                    assert err.value.kind == unpdf.ErrorKind.PAGE_OUT_OF_RANGE

    def test_a_region_holding_a_nul_is_refused(self):
        with unpdf.Document(_image_only_pdf()) as doc:
            for measure_or_paint in (doc.page_size, doc.render_page):
                with pytest.raises(unpdf.UnpdfError) as err:
                    measure_or_paint(1, region="media\0junk")
                assert err.value.kind == unpdf.ErrorKind.INVALID_ARGUMENT

    def test_errors_carry_their_kind(self):
        with unpdf.Document(_image_only_pdf()) as doc:
            with pytest.raises(unpdf.UnpdfError) as err:
                doc.page_size(2)
            assert err.value.kind == unpdf.ErrorKind.PAGE_OUT_OF_RANGE
            with pytest.raises(unpdf.UnpdfError) as err:
                doc.page_size(1, region="bleed")
            assert err.value.kind == unpdf.ErrorKind.INVALID_ARGUMENT
            with pytest.raises(unpdf.UnpdfError) as err:
                doc.render_page(2)
            assert err.value.kind == unpdf.ErrorKind.PAGE_OUT_OF_RANGE
            with pytest.raises(unpdf.UnpdfError) as err:
                doc.render_page(1, region="bleed")
            assert err.value.kind == unpdf.ErrorKind.INVALID_ARGUMENT

    def test_a_page_too_large_for_a_finite_size_is_a_render_error(self):
        unbounded = _blank_page_pdf(b"/MediaBox[0 0 1" + b"0" * 39 + b".0 792]")
        with unpdf.Document(unbounded) as doc:
            with pytest.raises(unpdf.UnpdfError) as err:
                doc.page_size(1)
        assert err.value.kind == unpdf.ErrorKind.RENDER

    def test_painting_past_max_work_stops_with_its_kind(self):
        with unpdf.Document(_image_only_pdf()) as doc:
            # The first charge is the page's own pixels: 595 x 842 at 72 dpi.
            with pytest.raises(unpdf.UnpdfError) as err:
                doc.render_page(1, dpi=72, max_work=1000)
            assert err.value.kind == unpdf.ErrorKind.RASTER_STOPPED
            assert doc.render_page(1, dpi=72, max_work=100_000_000).width == 595

    def test_a_fallback_font_that_cannot_be_read_is_an_invalid_argument(self):
        with unpdf.Document(_image_only_pdf()) as doc:
            with pytest.raises(unpdf.UnpdfError) as err:
                doc.render_page(1, fallback_fonts=[pathlib.Path("no-such-font.ttf")])
            assert err.value.kind == unpdf.ErrorKind.INVALID_ARGUMENT
            assert "no-such-font.ttf" in str(err.value)

    def test_a_closed_document_refuses_further_calls(self):
        doc = unpdf.Document(_image_only_pdf())
        doc.close()
        with pytest.raises(ValueError):
            doc.render_page(1)
        with pytest.raises(ValueError):
            doc.page_size(1)


def test_a_library_path_naming_no_file_is_an_error(tmp_path):
    """UNPDF_LIB_PATH pointing at nothing fails the import instead of loading the packaged library."""
    import subprocess

    missing = tmp_path / "missing-library"
    env = dict(os.environ, UNPDF_LIB_PATH=str(missing))
    env["PYTHONPATH"] = str(Path(__file__).resolve().parents[1] / "src")
    result = subprocess.run(
        [sys.executable, "-c", "import unpdf; unpdf.version()"],
        capture_output=True,
        text=True,
        env=env,
        check=False,
    )
    assert result.returncode != 0
    assert "UNPDF_LIB_PATH" in result.stderr and missing.name in result.stderr


def _three_page_pdf() -> bytes:
    """Three empty pages."""
    return _assemble([
        b"<</Type/Catalog/Pages 2 0 R>>",
        b"<</Type/Pages/Kids[3 0 R 4 0 R 5 0 R]/Count 3>>",
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]>>",
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]>>",
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]>>",
    ])


class TestOpenedDocument:
    """A Document only opens the PDF: counting pages needs no extraction."""

    def test_page_count_is_every_page_whatever_the_selection(self):
        data = _three_page_pdf()
        with unpdf.Document(data, {"pages": {"pages": [2]}}) as doc:
            assert doc.page_count == 3
        assert unpdf.get_page_count(data, {"pages": {"pages": [2]}}) == 3

    def test_a_file_that_is_not_a_pdf_fails_to_open(self):
        with pytest.raises(unpdf.UnpdfError):
            unpdf.Document(b"not a pdf")
