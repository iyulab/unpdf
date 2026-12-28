using System.Text.Json.Serialization;

namespace Unpdf;

/// <summary>
/// Something the document holds and its output does not: see <see cref="UnpdfDocument.GetOmissions"/>.
/// </summary>
public sealed class Omission
{
    /// <summary>
    /// Why it is left out, as a stable <c>snake_case</c> name. Treat one you do not know as a
    /// generic "left out".
    /// </summary>
    [JsonPropertyName("reason")]
    public string Reason { get; init; } = "";

    /// <summary>
    /// What <see cref="Count"/> counts, as a stable <c>snake_case</c> name. Counts in different
    /// units do not add up.
    /// </summary>
    [JsonPropertyName("unit")]
    public string Unit { get; init; } = "";

    /// <summary>How much of it; never 0.</summary>
    [JsonPropertyName("count")]
    public long Count { get; init; }

    /// <summary>
    /// Whether the document shows it and it could not be read, so that the output is incomplete.
    /// <c>false</c> for what is left out on purpose.
    /// </summary>
    [JsonPropertyName("lost")]
    public bool Lost { get; init; }

    /// <summary>
    /// The option that decides whether it is left out, as the native library names it;
    /// <c>null</c> when there is none.
    /// </summary>
    [JsonPropertyName("option")]
    public string? Option { get; init; }
}
