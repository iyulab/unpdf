using System;
using System.Reflection;
using System.Runtime.InteropServices;

namespace Unpdf;

/// <summary>
/// P/Invoke declarations for the unpdf native library.
/// </summary>
internal static class NativeMethods
{
    // On Windows, we use unpdf_native.dll to avoid conflict with managed Unpdf.dll
    // On Unix, libunpdf.so/dylib doesn't conflict with Unpdf.dll
    private const string LibraryName = "unpdf";

    static NativeMethods()
    {
        NativeLibrary.SetDllImportResolver(typeof(NativeMethods).Assembly, ResolveDllImport);
    }

    private static IntPtr ResolveDllImport(string libraryName, Assembly assembly, DllImportSearchPath? searchPath)
    {
        if (libraryName != LibraryName)
            return IntPtr.Zero;

        // Try platform-specific names
        string[] namesToTry;
        if (RuntimeInformation.IsOSPlatform(OSPlatform.Windows))
        {
            // On Windows, try unpdf_native.dll first (for test scenarios),
            // then fall back to unpdf.dll (for NuGet package scenarios)
            namesToTry = new[] { "unpdf_native", "unpdf" };
        }
        else
        {
            namesToTry = new[] { "unpdf" };
        }

        foreach (var name in namesToTry)
        {
            if (NativeLibrary.TryLoad(name, assembly, searchPath, out var handle))
                return handle;
        }

        return IntPtr.Zero;
    }

    // JSON format options
    public const int UNPDF_JSON_PRETTY = 0;
    public const int UNPDF_JSON_COMPACT = 1;

    /// <summary>
    /// Get the library version.
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr unpdf_version();

    /// <summary>
    /// Get the last error message.
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr unpdf_last_error();

    /// <summary>
    /// Classify the last error. Written in lockstep with <see cref="unpdf_last_error"/>.
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern int unpdf_last_error_kind();

    /// <summary>
    /// Parse a document from a file path, with options. <paramref name="optionsJson"/> may be
    /// <see langword="null"/> (defaults).
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl, CharSet = CharSet.Ansi)]
    public static extern IntPtr unpdf_parse_file_with_options(
        [MarshalAs(UnmanagedType.LPUTF8Str)] string path,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string? optionsJson);

    /// <summary>
    /// Parse a document from a byte buffer, with options. <paramref name="optionsJson"/> may be
    /// <see langword="null"/> (defaults).
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr unpdf_parse_bytes_with_options(
        IntPtr data,
        UIntPtr len,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string? optionsJson);

    /// <summary>
    /// Open a document from a file path without extracting it. <paramref name="optionsJson"/>
    /// may be <see langword="null"/> (defaults).
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl, CharSet = CharSet.Ansi)]
    public static extern IntPtr unpdf_open_file_with_options(
        [MarshalAs(UnmanagedType.LPUTF8Str)] string path,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string? optionsJson);

    /// <summary>
    /// Open a document from a byte buffer without extracting it.
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr unpdf_open_bytes_with_options(
        IntPtr data,
        UIntPtr len,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string? optionsJson);

    /// <summary>
    /// Number of pages in the page tree (-1 on error); needs no extraction.
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern int unpdf_page_count(IntPtr doc);

    /// <summary>
    /// Free a document handle.
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern void unpdf_free_document(IntPtr doc);

    /// <summary>
    /// Convert a document to Markdown with a JSON object of rendering options.
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr unpdf_to_markdown_with_options(
        IntPtr doc,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string? optionsJson);

    /// <summary>
    /// Convert a document to plain text.
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr unpdf_to_text(IntPtr doc);

    /// <summary>
    /// Convert a document to JSON.
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr unpdf_to_json(IntPtr doc, int format);

    /// <summary>
    /// Get the plain text content of a document.
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr unpdf_plain_text(IntPtr doc);

    /// <summary>
    /// Get the number of sections (pages) in a document.
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern int unpdf_section_count(IntPtr doc);

    /// <summary>
    /// Get the number of resources in a document.
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern int unpdf_resource_count(IntPtr doc);

    /// <summary>
    /// Get the document title.
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr unpdf_get_title(IntPtr doc);

    /// <summary>
    /// Get the document author.
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr unpdf_get_author(IntPtr doc);

    /// <summary>
    /// Get plain text of a single page.
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr unpdf_page_to_text(IntPtr doc, int pageNum);

    /// <summary>
    /// Free a string allocated by the library.
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern void unpdf_free_string(IntPtr str);

    /// <summary>
    /// Get extraction quality diagnostics as JSON.
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr unpdf_get_extraction_quality(IntPtr doc);

    /// <summary>
    /// Get per-page content-stream operator statistics as JSON.
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr unpdf_page_stats(IntPtr doc, int pageNum);

    /// <summary>
    /// Get every table as delimited text, with its place, as a JSON array.
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr unpdf_tables(IntPtr doc, int tsv);

    /// <summary>
    /// Get what the output leaves out, as a JSON array.
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr unpdf_omissions(IntPtr doc);

    /// <summary>
    /// Get all resource IDs as a JSON array.
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr unpdf_get_resource_ids(IntPtr doc);

    /// <summary>
    /// Get resource metadata as JSON.
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl, CharSet = CharSet.Ansi)]
    public static extern IntPtr unpdf_get_resource_info(
        IntPtr doc,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string resourceId);

    /// <summary>
    /// Get resource binary data.
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl, CharSet = CharSet.Ansi)]
    public static extern IntPtr unpdf_get_resource_data(
        IntPtr doc,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string resourceId,
        out UIntPtr outLen);

    /// <summary>
    /// A page's size as displayed, in points, as JSON <c>{"width":F,"height":F}</c> (free with
    /// <see cref="unpdf_free_string"/>); <paramref name="region"/> is <c>"crop"</c>,
    /// <c>"media"</c> or null for the crop box.
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl, CharSet = CharSet.Ansi)]
    public static extern IntPtr unpdf_page_size(
        IntPtr doc,
        int pageNum,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string? region);

    /// <summary>
    /// The pixels <see cref="unpdf_render_page"/> paints a page of <paramref name="width"/> x
    /// <paramref name="height"/> points in at <paramref name="dpi"/>; 0, or -1 on error.
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern int unpdf_page_pixels(
        float width,
        float height,
        float dpi,
        out uint outWidth,
        out uint outHeight);

    /// <summary>
    /// Render a page to a PNG. <paramref name="outInfo"/> receives a JSON report (free with
    /// <see cref="unpdf_free_string"/>); the PNG is freed with <see cref="unpdf_free_bytes"/>.
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl, CharSet = CharSet.Ansi)]
    public static extern IntPtr unpdf_render_page(
        IntPtr doc,
        int pageNum,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string? optionsJson,
        out UIntPtr outLen,
        out IntPtr outInfo);

    /// <summary>
    /// Free binary data allocated by the library.
    /// </summary>
    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern void unpdf_free_bytes(IntPtr data, UIntPtr len);
}
