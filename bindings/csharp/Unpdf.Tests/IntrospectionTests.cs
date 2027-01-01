using System.Text;
using Xunit;

namespace Unpdf.Tests;

/// <summary>
/// Extraction-quality / per-page stats introspection surface.
/// 호출자가 "빈 텍스트"의 원인 — 스캔본(no text layer)인지
/// 진짜 빈 페이지인지 — 를 구분할 수 있어야 한다.
/// </summary>
public class IntrospectionTests
{
    [Fact]
    public void GetExtractionQuality_ImageOnlyPdf_ReportsScanPdf()
    {
        using var doc = UnpdfDocument.ParseBytes(PdfFixtures.ImageOnlyPdf());
        var quality = doc.GetExtractionQuality();
        Assert.True(quality.IsScanPdf);
        Assert.Equal(0, quality.CharCount);
    }

    [Fact]
    public void GetExtractionQuality_TextPdf_ReportsText()
    {
        using var doc = UnpdfDocument.ParseBytes(PdfFixtures.TextPdf());
        var quality = doc.GetExtractionQuality();
        Assert.False(quality.IsScanPdf);
        Assert.True(quality.CharCount > 0);
    }

    [Fact]
    public void GetPageStats_ImageOnlyPdf_CountsImageOpsOnly()
    {
        using var doc = UnpdfDocument.ParseBytes(PdfFixtures.ImageOnlyPdf());
        var stats = doc.GetPageStats(1);
        Assert.Equal(0u, stats.TextOpCount);
        Assert.True(stats.ImageOpCount >= 1);
        Assert.False(stats.OcrTextSuppressed);
    }

    [Fact]
    public void GetPageStats_TextPdf_CountsTextOps()
    {
        using var doc = UnpdfDocument.ParseBytes(PdfFixtures.TextPdf());
        var stats = doc.GetPageStats(1);
        Assert.True(stats.TextOpCount >= 1);
        Assert.Equal(0u, stats.ImageOpCount);
        Assert.Equal(0u, stats.OmittedPageNumberChars);
        Assert.False(stats.LinkAnnotationsIncomplete);
    }

    [Fact]
    public void GetPageStats_UnseenText_IsListedWithWhy()
    {
        using var doc = UnpdfDocument.ParseBytes(PdfFixtures.LayeredPdf());
        var unseen = Assert.Single(doc.GetPageStats(1).UnseenText);
        Assert.Equal("background_color", unseen.Reason);
        Assert.Equal("White", unseen.Text);
        Assert.False(unseen.ImageLayer);
    }

    [Fact]
    public void GetPageStats_OmittedPageNumber_CountsItsCharacters()
    {
        using var doc = UnpdfDocument.ParseBytes(
            PdfFixtures.TextPdf("BT /F1 10 Tf 290 20 Td (Page 12) Tj ET\n"));
        Assert.Equal(6u, doc.GetPageStats(1).OmittedPageNumberChars);
        Assert.Equal(6, doc.GetPageStats(1).OmittedPageNumbers.Sum(n => n.Text.Count(c => c != ' ')));
        Assert.Contains("Hello World", doc.PlainText());
        Assert.DoesNotContain("Page 12", doc.PlainText());
    }

    [Fact]
    public void GetPageStats_AnnotationScanBound_ReportsIncompleteLinks()
    {
        var entries = "/Annots[" + string.Concat(Enumerable.Repeat("null ", 4097)) + "]";
        using var doc = UnpdfDocument.ParseBytes(PdfFixtures.TextPdf(pageEntries: entries));
        Assert.True(doc.GetPageStats(1).LinkAnnotationsIncomplete);
        Assert.Contains("Hello World", doc.PlainText());
    }

    [Fact]
    public void GetPageStats_FormDrawnPdf_CountsTheFormsTextAndNotAnImage()
    {
        using var doc = UnpdfDocument.ParseBytes(PdfFixtures.FormXObjectTextPdf());
        var stats = doc.GetPageStats(1);
        Assert.Equal(1u, stats.TextOpCount);
        Assert.Equal(0u, stats.ImageOpCount);
        Assert.Equal(1u, stats.FormOpCount);
        Assert.Contains("Hello from form xobject", doc.PlainText());
        Assert.False(doc.GetExtractionQuality().IsScanPdf);
    }

    [Fact]
    public void GetResourceInfo_ReportsThePageTheResourceCameFrom()
    {
        using var doc = UnpdfDocument.ParseBytes(
            PdfFixtures.JpegPdf(100, 100), new ParseOptions { ExtractResources = true });
        var id = Assert.Single(doc.GetResourceIds());
        // The id the rendered Markdown references, extension included.
        Assert.Equal("page1_Im0.jpg", id);
        using var info = doc.GetResourceInfo(id);
        Assert.NotNull(info);
        Assert.Equal(1, info!.RootElement.GetProperty("page").GetInt32());
    }

    [Fact]
    public void GetPageStats_OutOfRange_Throws()
    {
        using var doc = UnpdfDocument.ParseBytes(PdfFixtures.TextPdf());
        Assert.Throws<UnpdfException>(() => doc.GetPageStats(99));
    }

    /// <summary>
    /// The per-page count is what the document-level total is built from, so a
    /// consumer discriminating causes across pages in a mixed-quality document
    /// needs it on <see cref="PageStats"/> too, not just <see cref="ExtractionQuality"/>.
    /// </summary>
    [Fact]
    public void GetPageStats_UnresolvableFont_ReportsSuppressedTextRuns()
    {
        using var doc = UnpdfDocument.ParseBytes(PdfFixtures.SuppressedTextRunPdf());
        var stats = doc.GetPageStats(1);
        var quality = doc.GetExtractionQuality();

        Assert.True(stats.SuppressedTextRuns > 0);
        Assert.Equal(quality.SuppressedTextRuns, stats.SuppressedTextRuns);
    }

    /// <summary>
    /// Which font lost the runs, and why, is on the page that lost them; the runs add up
    /// to the page's count.
    /// </summary>
    [Fact]
    public void GetPageStats_UnresolvableFont_NamesTheUnreadableFont()
    {
        using var doc = UnpdfDocument.ParseBytes(PdfFixtures.SuppressedTextRunPdf());
        var stats = doc.GetPageStats(1);

        var font = Assert.Single(stats.UnreadableFonts);
        Assert.Equal("NoMap", font.Name);
        Assert.Equal("composite_unresolved", font.Reason);
        Assert.Equal(stats.SuppressedTextRuns, font.Runs);
        Assert.Equal(2u, font.Codes);
        Assert.Equal(font.Codes, stats.SuppressedTextCodes);
    }

    [Fact]
    public void GetPageStats_ReadablePage_HasNoUnreadableFonts()
    {
        using var doc = UnpdfDocument.ParseBytes(PdfFixtures.TextPdf());
        Assert.Empty(doc.GetPageStats(1).UnreadableFonts);
    }

    [Fact]
    public void GetExtractionQuality_IntactPdf_ReportsComplete()
    {
        using var doc = UnpdfDocument.ParseBytes(PdfFixtures.TextPdf());
        var quality = doc.GetExtractionQuality();
        Assert.False(quality.PagesIncomplete);
        Assert.Equal(1, quality.DeclaredPageCount);
        Assert.Equal(0, quality.UnresolvedPageNodes);
        Assert.Equal(0, quality.SkippedObjectCount);
        Assert.Equal(0, quality.UndecodableContentStreams);
        Assert.False(quality.XrefReconstructed);
    }

    /// <summary>
    /// A document cut short before its cross-reference table is read from its objects, and
    /// says it was.
    /// </summary>
    [Fact]
    public void GetExtractionQuality_TruncatedPdf_ReportsXrefReconstructed()
    {
        var pdf = PdfFixtures.TextPdf();
        var xref = System.Text.Encoding.ASCII.GetString(pdf).LastIndexOf("xref", System.StringComparison.Ordinal);
        using var doc = UnpdfDocument.ParseBytes(pdf[..xref]);
        Assert.True(doc.GetExtractionQuality().XrefReconstructed);
        Assert.Contains("Hello", doc.ToText());
    }

    /// <summary>
    /// Lenient parsing keeps a page whose content stream cannot be decoded, as an empty
    /// page — without this count the loss reads exactly like a blank page.
    /// </summary>
    [Fact]
    public void GetPageStats_UndecodableContentStream_ReportsIt()
    {
        using var doc = UnpdfDocument.ParseBytes(PdfFixtures.UndecodableContentPdf());
        var stats = doc.GetPageStats(1);
        var quality = doc.GetExtractionQuality();

        Assert.Equal(1, stats.UndecodableContentStreams);
        Assert.Equal(quality.UndecodableContentStreams, stats.UndecodableContentStreams);
    }

    /// <summary>
    /// 손상 문서가 페이지를 조용히 버리는 것을 소비자가 관측할 수 있어야 한다.
    /// 파싱은 성공하고 SectionCount 는 1을 반환하므로, 이 신호가 없으면
    /// "1페이지 문서를 온전히 추출한 것"과 구별되지 않는다.
    /// </summary>
    [Fact]
    public void GetExtractionQuality_DamagedPageTree_ReportsIncomplete()
    {
        using var doc = UnpdfDocument.ParseBytes(PdfFixtures.LostPagePdf());
        var quality = doc.GetExtractionQuality();

        Assert.Equal(1, doc.SectionCount);
        Assert.True(quality.PagesIncomplete);
        Assert.Equal(2, quality.DeclaredPageCount);
        Assert.True(quality.UnresolvedPageNodes >= 1);
    }
}

/// <summary>
/// Minimal synthetic PDF builders — Rust 통합 테스트(tests/common/mod.rs)와 동일 구조.
/// </summary>
public class TableTextTests
{
    [Fact]
    public void GetTables_RuledGrid_ComesAsCsvWithItsPlace()
    {
        using var doc = UnpdfDocument.ParseBytes(PdfFixtures.BorderedTablePdf());
        var table = Assert.Single(doc.GetTables());
        Assert.Equal(1, table.Page);
        Assert.Equal(1, table.Index);
        Assert.Equal("Name,Age\r\nAlice,30\r\n", table.Text);
    }

    [Fact]
    public void GetTables_Tsv_SeparatesFieldsWithTabs()
    {
        using var doc = UnpdfDocument.ParseBytes(PdfFixtures.BorderedTablePdf());
        Assert.Equal("Name\tAge\r\nAlice\t30\r\n", doc.GetTables(tsv: true)[0].Text);
    }

    [Fact]
    public void GetTables_NoTables_IsEmpty()
    {
        using var doc = UnpdfDocument.ParseBytes(PdfFixtures.TextPdf());
        Assert.Empty(doc.GetTables());
    }
}

internal static class PdfFixtures
{
    /// <summary>One page with a ruled 2x2 grid holding Name | Age over Alice | 30.</summary>
    public static byte[] BorderedTablePdf()
    {
        var content =
            "2 w 70 660 m 70 700 l S 170 660 m 170 700 l S 270 660 m 270 700 l S " +
            "70 700 m 270 700 l S 70 680 m 270 680 l S 70 660 m 270 660 l S " +
            "BT /F1 12 Tf 80 690 Td (Name) Tj ET BT /F1 12 Tf 180 690 Td (Age) Tj ET " +
            "BT /F1 12 Tf 80 670 Td (Alice) Tj ET BT /F1 12 Tf 180 670 Td (30) Tj ET\n";
        return Assemble(new[]
        {
            "<</Type/Catalog/Pages 2 0 R>>",
            "<</Type/Pages/Kids[3 0 R]/Count 1>>",
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]" +
                "/Resources<</Font<</F1 5 0 R>>>>/Contents 4 0 R>>",
            StreamObject($"<</Length {content.Length}>>", content),
            "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>",
        });
    }

    /// <summary>One page: visible text, text in a layer that is off, and white text.</summary>
    public static byte[] LayeredPdf()
    {
        var content =
            "BT /F1 12 Tf 72 720 Td (Shown) Tj ET " +
            "/OC /L BDC BT /F1 12 Tf 72 680 Td (Layer) Tj ET EMC " +
            "1 g BT /F1 12 Tf 72 640 Td (White) Tj ET\n";
        return Assemble(new[]
        {
            "<</Type/Catalog/Pages 2 0 R/OCProperties<</OCGs[6 0 R]/D<</OFF[6 0 R]>>>>>>",
            "<</Type/Pages/Kids[3 0 R]/Count 1>>",
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]" +
                "/Resources<</Font<</F1 5 0 R>>/Properties<</L 6 0 R>>>>/Contents 4 0 R>>",
            StreamObject($"<</Length {content.Length}>>", content),
            "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>",
            "<</Type/OCG/Name(Draft)>>",
        });
    }

    /// <summary>One page with a single line of visible Helvetica text.</summary>
    public static byte[] TextPdf(string extraContent = "", string pageEntries = "")
    {
        var content = "BT /F1 12 Tf 72 720 Td (Hello World) Tj ET\n" + extraContent;
        return Assemble(new[]
        {
            "<</Type/Catalog/Pages 2 0 R>>",
            "<</Type/Pages/Kids[3 0 R]/Count 1>>",
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]" + pageEntries +
                "/Resources<</Font<</F1 5 0 R>>>>/Contents 4 0 R>>",
            StreamObject($"<</Length {content.Length}>>", content),
            "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>",
        });
    }

    /// <summary>One page drawn as a single full-page image, no text operators.</summary>
    /// <summary>
    /// One page whose content only paints a Form XObject; the text lives in the form,
    /// under the form's own resources.
    /// </summary>
    public static byte[] FormXObjectTextPdf()
    {
        var page = "q /Fm1 Do Q\n";
        var form = "BT /F1 24 Tf 72 700 Td (Hello from form xobject) Tj ET\n";
        return Assemble(new[]
        {
            "<</Type/Catalog/Pages 2 0 R>>",
            "<</Type/Pages/Kids[3 0 R]/Count 1>>",
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]" +
                "/Resources<</XObject<</Fm1 6 0 R>>>>/Contents 4 0 R>>",
            StreamObject($"<</Length {page.Length}>>", page),
            "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>",
            StreamObject(
                "<</Type/XObject/Subtype/Form/BBox[0 0 612 792]" +
                    $"/Resources<</Font<</F1 5 0 R>>>>/Length {form.Length}>>",
                form),
        });
    }

    /// <summary>One blank page whose dictionary holds <paramref name="pageEntries"/>.</summary>
    public static byte[] BlankPagePdf(string pageEntries)
    {
        return Assemble(new[]
        {
            "<</Type/Catalog/Pages 2 0 R>>",
            "<</Type/Pages/Kids[3 0 R]/Count 1>>",
            $"<</Type/Page/Parent 2 0 R{pageEntries}>>",
        });
    }

    /// <summary>One blank A4 page with a 200 x 300 pt crop box, turned a quarter.</summary>
    public static byte[] CroppedPagePdf() =>
        BlankPagePdf("/MediaBox[0 0 595 842]/CropBox[100 100 300 400]/Rotate 90");

    /// <summary>One page whose media box is wider than a float holds.</summary>
    public static byte[] UnboundedPagePdf() =>
        BlankPagePdf($"/MediaBox[0 0 1{new string('0', 39)}.0 792]");

    public static byte[] ImageOnlyPdf()
    {
        var content = "q 595 0 0 842 0 0 cm /Im0 Do Q\n";
        return Assemble(new[]
        {
            "<</Type/Catalog/Pages 2 0 R>>",
            "<</Type/Pages/Kids[3 0 R]/Count 1>>",
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]" +
                "/Resources<</XObject<</Im0 5 0 R>>>>/Contents 4 0 R>>",
            StreamObject($"<</Length {content.Length}>>", content),
            // 1×1 grey image — the CTM it is drawn with does the scaling.
            StreamObject(
                "<</Type/XObject/Subtype/Image/Width 1/Height 1/ColorSpace/DeviceGray" +
                "/BitsPerComponent 8/Length 1>>",
                "\u0080"),
        });
    }

    /// <summary>
    /// One page drawn as a 1×1 image in a color space unpdf does not convert (a <c>DeviceN</c>
    /// whose transform it does not read) — samples that cannot be turned into a usable image
    /// format.
    /// </summary>
    public static byte[] UnconvertedColorImagePdf()
    {
        var content = "q 595 0 0 842 0 0 cm /Im0 Do Q\n";
        return Assemble(new[]
        {
            "<</Type/Catalog/Pages 2 0 R>>",
            "<</Type/Pages/Kids[3 0 R]/Count 1>>",
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]" +
                "/Resources<</XObject<</Im0 5 0 R>>>>/Contents 4 0 R>>",
            StreamObject($"<</Length {content.Length}>>", content),
            StreamObject(
                "<</Type/XObject/Subtype/Image/Width 1/Height 1" +
                "/ColorSpace[/DeviceN[/A/B/C]/DeviceRGB<</FunctionType 9>>]" +
                "/BitsPerComponent 8/Length 3>>",
                "\u0080\u0080\u0080"),
        });
    }

    /// <summary>
    /// Declares two pages but its second kid points at an object that is not there —
    /// the shape a damaged page tree takes: one page survives, one is lost, and the
    /// parse still succeeds.
    /// </summary>
    public static byte[] LostPagePdf()
    {
        var content = "BT /F1 12 Tf 72 720 Td (Page one) Tj ET\n";
        return Assemble(new[]
        {
            "<</Type/Catalog/Pages 2 0 R>>",
            "<</Type/Pages/Kids[3 0 R 99 0 R]/Count 2>>",
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]" +
                "/Resources<</Font<</F1 5 0 R>>>>/Contents 4 0 R>>",
            StreamObject($"<</Length {content.Length}>>", content),
            "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>",
        });
    }

    /// <summary>
    /// One page whose text uses an Identity-H composite font with no
    /// <c>ToUnicode</c> map and no embedded cmap — the decoder has no way to turn
    /// its CIDs into characters, so the run is discarded and counted as suppressed.
    /// Mirrors the Rust fixture in <c>tests/suppression_reporting_test.rs</c>.
    /// </summary>
    public static byte[] SuppressedTextRunPdf()
    {
        // Two CIDs (\x01\x42, \x01\x43) — byte-wise Latin-1 reading would be wrong.
        var content = "BT /F1 12 Tf 72 720 Td (BC) Tj ET\n";
        return Assemble(new[]
        {
            "<</Type/Catalog/Pages 2 0 R>>",
            "<</Type/Pages/Kids[3 0 R]/Count 1>>",
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]" +
                "/Resources<</Font<</F1 5 0 R>>>>/Contents 4 0 R>>",
            StreamObject($"<</Length {content.Length}>>", content),
            "<</Type/Font/Subtype/Type0/BaseFont/NoMap/Encoding/Identity-H" +
                "/DescendantFonts[6 0 R]>>",
            "<</Type/Font/Subtype/CIDFontType2/BaseFont/NoMap" +
                "/CIDSystemInfo<</Registry(Adobe)/Ordering(Identity)/Supplement 0>>>>",
        });
    }

    /// <summary>
    /// One page with a single <c>DCTDecode</c>-tagged image XObject of the given pixel size.
    /// The bytes are not a real decodable JPEG — nothing decodes them — but the <c>Filter</c>
    /// entry is what the parser uses to classify a resource as an encoded image format it
    /// hands on as is.
    /// </summary>
    public static byte[] JpegPdf(int width, int height)
    {
        var content = "q 595 0 0 842 0 0 cm /Im0 Do Q\n";
        return Assemble(new[]
        {
            "<</Type/Catalog/Pages 2 0 R>>",
            "<</Type/Pages/Kids[3 0 R]/Count 1>>",
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]" +
                "/Resources<</XObject<</Im0 5 0 R>>>>/Contents 4 0 R>>",
            StreamObject($"<</Length {content.Length}>>", content),
            StreamObject(
                $"<</Type/XObject/Subtype/Image/Width {width}/Height {height}" +
                "/ColorSpace/DeviceRGB/BitsPerComponent 8/Filter/DCTDecode/Length 4>>",
                "ÿØÿÙ"),
        });
    }

    /// <summary>
    /// One page whose only content stream claims <c>FlateDecode</c> but holds bytes no
    /// decoder accepts (no zlib header begins 0xFF 0xFF). Mirrors
    /// <c>undecodable_content_pdf</c> in <c>tests/common/mod.rs</c>.
    /// </summary>
    public static byte[] UndecodableContentPdf()
    {
        var notFlate = new string('ÿ', 16);
        return Assemble(new[]
        {
            "<</Type/Catalog/Pages 2 0 R>>",
            "<</Type/Pages/Kids[3 0 R]/Count 1>>",
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]" +
                "/Resources<</Font<</F1 5 0 R>>>>/Contents 4 0 R>>",
            StreamObject($"<</Length {notFlate.Length}/Filter/FlateDecode>>", notFlate),
            "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>",
        });
    }

    private static string StreamObject(string dict, string data)
        => dict + "\nstream\n" + data + "\nendstream";

    private static byte[] Assemble(string[] objects)
    {
        var latin1 = Encoding.Latin1;
        var pdf = new List<byte>(latin1.GetBytes("%PDF-1.4\n"));
        var offsets = new List<int>();
        for (var i = 0; i < objects.Length; i++)
        {
            offsets.Add(pdf.Count);
            pdf.AddRange(latin1.GetBytes($"{i + 1} 0 obj\n"));
            pdf.AddRange(latin1.GetBytes(objects[i]));
            pdf.AddRange(latin1.GetBytes("\nendobj\n"));
        }

        var xrefStart = pdf.Count;
        var size = objects.Length + 1;
        pdf.AddRange(latin1.GetBytes($"xref\n0 {size}\n0000000000 65535 f \n"));
        foreach (var offset in offsets)
            pdf.AddRange(latin1.GetBytes($"{offset:D10} 00000 n \n"));
        pdf.AddRange(latin1.GetBytes(
            $"trailer\n<</Size {size}/Root 1 0 R>>\nstartxref\n{xrefStart}\n%%EOF\n"));
        return pdf.ToArray();
    }
}
