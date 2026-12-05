using Xunit;

namespace Unpdf.Tests;

/// <summary>
/// A render option the core has had for several releases is only real to a .NET caller
/// once <see cref="MarkdownOptions"/> can name it and it reaches the renderer. Nothing about a call reports an option that was silently ignored — the
/// render succeeds and simply does not do what was asked.
/// </summary>
public class MarkdownOptionsTests
{
    [Fact]
    public void PageMarkers_Off_ByDefault()
    {
        using var doc = UnpdfDocument.ParseBytes(PdfFixtures.TextPdf());
        Assert.DoesNotContain("<!-- page ", doc.ToMarkdown());
    }

    [Fact]
    public void PageMarkers_MarksEachPageBoundary()
    {
        using var doc = UnpdfDocument.ParseBytes(PdfFixtures.TextPdf());

        var markdown = doc.ToMarkdown(new MarkdownOptions { PageMarkers = true });

        Assert.Contains("<!-- page 1 -->", markdown);
    }

    /// <summary>
    /// Options are independent: asking for one must not switch on another.
    /// </summary>
    [Fact]
    public void PageMarkers_DoesNotImplyFrontmatter()
    {
        using var doc = UnpdfDocument.ParseBytes(PdfFixtures.TextPdf());

        var markdown = doc.ToMarkdown(new MarkdownOptions { PageMarkers = true });

        Assert.False(markdown.StartsWith("---"), markdown);
    }

    [Fact]
    public void PageMarkers_CombinesWithFrontmatter()
    {
        using var doc = UnpdfDocument.ParseBytes(PdfFixtures.TextPdf());

        var markdown = doc.ToMarkdown(new MarkdownOptions
        {
            IncludeFrontmatter = true,
            PageMarkers = true,
        });

        Assert.StartsWith("---", markdown);
        Assert.Contains("<!-- page 1 -->", markdown);
    }

    [Fact]
    public void Refine_Off_ByDefault()
    {
        var opts = new MarkdownOptions();
        Assert.False(opts.Refine);
    }

    [Fact]
    public void Refine_DoesNotErrorWhenEnabled()
    {
        using var doc = UnpdfDocument.ParseBytes(PdfFixtures.TextPdf());

        var markdown = doc.ToMarkdown(new MarkdownOptions { Refine = true });

        Assert.NotEmpty(markdown);
    }
    /// <summary>
    /// A heading level outside 1-6 is refused — which only happens if the property reaches
    /// the native options at all.
    /// </summary>
    [Fact]
    public void MaxHeadingLevel_ReachesTheNativeOptions()
    {
        using var doc = UnpdfDocument.ParseBytes(PdfFixtures.TextPdf());

        var error = Assert.Throws<UnpdfException>(
            () => doc.ToMarkdown(new MarkdownOptions { MaxHeadingLevel = 9 }));

        Assert.Equal(UnpdfErrorKind.InvalidArgument, error.Kind);
    }

    /// <summary>
    /// Every table fallback is a value the native options know: Repeat is not refused as a
    /// misspelling.
    /// </summary>
    [Theory]
    [InlineData(TableFallback.Markdown)]
    [InlineData(TableFallback.Html)]
    [InlineData(TableFallback.Repeat)]
    public void TableFallback_EveryValueIsAccepted(TableFallback fallback)
    {
        using var doc = UnpdfDocument.ParseBytes(PdfFixtures.TextPdf());

        Assert.Contains("Hello World", doc.ToMarkdown(new MarkdownOptions { TableFallback = fallback }));
    }

    [Fact]
    public void Cleanup_CanBeTurnedOff()
    {
        using var doc = UnpdfDocument.ParseBytes(PdfFixtures.TextPdf());

        Assert.Contains("Hello World", doc.ToMarkdown(new MarkdownOptions { Cleanup = null }));
    }

    [Fact]
    public void PageToMarkdown_RendersThePageWithTheOptions()
    {
        using var doc = UnpdfDocument.ParseBytes(PdfFixtures.TextPdf());

        var markdown = doc.PageToMarkdown(1, new MarkdownOptions { PageMarkers = true });

        Assert.Contains("<!-- page 1 -->", markdown);
        Assert.Contains("Hello World", markdown);
    }

    [Fact]
    public void PageToMarkdown_APageTheDocumentDoesNotHave_IsPageOutOfRange()
    {
        using var doc = UnpdfDocument.ParseBytes(PdfFixtures.TextPdf());

        var error = Assert.Throws<UnpdfException>(() => doc.PageToMarkdown(7));

        Assert.Equal(UnpdfErrorKind.PageOutOfRange, error.Kind);
    }

    [Fact]
    public void Pages_SelectsWhatIsRendered()
    {
        using var doc = UnpdfDocument.ParseBytes(PdfFixtures.TextPdf());

        var error = Assert.Throws<UnpdfException>(
            () => doc.ToMarkdown(new MarkdownOptions { Pages = new[] { 2 } }));

        Assert.Equal(UnpdfErrorKind.PageOutOfRange, error.Kind);
        Assert.Contains("Hello World", doc.ToMarkdown(new MarkdownOptions { Pages = new[] { 1 } }));
    }
}
