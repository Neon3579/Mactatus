using System.Globalization;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace Mactatus.Core.Usage;

/// <summary>JSON 응답을 느슨하게 읽는 작은 도우미(모르는 필드는 무시하고, 형식이 다르면 null).</summary>
public static class Json
{
    private static readonly JsonDocumentOptions Options = new()
    {
        AllowTrailingCommas = true,
        CommentHandling = JsonCommentHandling.Skip,
    };

    public static JsonObject? Object(ReadOnlySpan<byte> utf8)
    {
        if (utf8.IsEmpty) return null;
        try
        {
            return JsonNode.Parse(utf8, documentOptions: Options) as JsonObject;
        }
        catch (JsonException)
        {
            return null;
        }
    }

    public static JsonObject? Object(string text)
    {
        if (string.IsNullOrWhiteSpace(text)) return null;
        try
        {
            return JsonNode.Parse(text, documentOptions: Options) as JsonObject;
        }
        catch (JsonException)
        {
            return null;
        }
    }

    public static JsonObject? Object(JsonNode? node) => node as JsonObject;

    /// <summary>객체를 따라 내려간 값(중간에 객체가 아니면 null). 예: Get(root, "paidTier", "name")</summary>
    public static JsonNode? Get(JsonNode? node, params ReadOnlySpan<string> path)
    {
        foreach (var key in path)
        {
            if (node is not JsonObject obj) return null;
            node = obj[key];
        }
        return node;
    }

    public static IEnumerable<JsonObject> Objects(JsonNode? node) =>
        node is JsonArray array ? array.OfType<JsonObject>() : [];

    /// <summary>숫자, 또는 숫자로 읽히는 문자열.</summary>
    public static double? Double(JsonNode? node)
    {
        if (node is not JsonValue value) return null;
        switch (value.GetValueKind())
        {
            case JsonValueKind.Number:
                return value.TryGetValue(out double number) ? number : null;
            case JsonValueKind.String:
                var text = value.GetValue<string>();
                return double.TryParse(text, NumberStyles.Float, CultureInfo.InvariantCulture, out var parsed) ? parsed : null;
            default:
                return null;
        }
    }

    /// <summary>정수로 딱 떨어지는 숫자.</summary>
    public static long? Integer(JsonNode? node)
    {
        if (node is not JsonValue value || value.GetValueKind() != JsonValueKind.Number) return null;
        if (value.TryGetValue(out long integer)) return integer;
        return value.TryGetValue(out double number) && number == Math.Floor(number) && Math.Abs(number) < 9e15 ? (long)number : null;
    }

    public static string? String(JsonNode? node) =>
        node is JsonValue value && value.GetValueKind() == JsonValueKind.String ? value.GetValue<string>() : null;

    public static bool? Bool(JsonNode? node) =>
        node is JsonValue value ? value.GetValueKind() switch
        {
            JsonValueKind.True => true,
            JsonValueKind.False => false,
            _ => null,
        } : null;
}
