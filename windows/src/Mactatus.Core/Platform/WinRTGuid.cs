using System.Security.Cryptography;
using System.Text;

namespace Mactatus.Core.Platform;

/// <summary>
/// WinRT 제네릭 인터페이스·대리자(예: <c>TypedEventHandler&lt;A, B&gt;</c>)의 인터페이스 번호(IID) 계산.
/// WinRT 형식 시스템 규칙: 고정 이름공간 GUID 뒤에 형식 서명(UTF-8)을 붙여 SHA-1을 구하고,
/// 앞 16바이트에 버전 5·RFC 4122 변형 표시를 넣어 빅 엔디언 GUID로 읽는다.
/// NuGet의 WinRT 투영 없이 Windows 미디어 세션 이벤트를 받으려고 직접 계산한다.
/// </summary>
public static class WinRTGuid
{
    private static readonly byte[] Namespace = [0x11, 0xF4, 0x7A, 0xD5, 0x7B, 0x73, 0x42, 0xC0, 0xAB, 0xAE, 0x87, 0x8B, 0x1E, 0x16, 0xAD, 0xEE];

    /// <summary>형식 서명에서 IID를 구한다. 예: <c>pinterface({faa585ea-6214-4217-afda-7f46de5869b3};string)</c>.</summary>
    public static Guid FromSignature(string signature)
    {
        var text = Encoding.UTF8.GetBytes(signature);
        var input = new byte[Namespace.Length + text.Length];
        Namespace.CopyTo(input, 0);
        text.CopyTo(input, Namespace.Length);
        var hash = SHA1.HashData(input);
        var bytes = hash.AsSpan(0, 16).ToArray();
        bytes[6] = (byte)((bytes[6] & 0x0F) | 0x50);
        bytes[8] = (byte)((bytes[8] & 0x3F) | 0x80);
        return new Guid(bytes, bigEndian: true);
    }

    /// <summary>인터페이스 서명 "{guid}"(소문자).</summary>
    public static string Interface(Guid iid) => "{" + iid.ToString("D") + "}";

    /// <summary>런타임 클래스 서명: rc(이름;기본 인터페이스).</summary>
    public static string RuntimeClass(string name, Guid defaultInterface) => $"rc({name};{Interface(defaultInterface)})";

    /// <summary>제네릭 서명: pinterface({제네릭 IID};인자1;인자2…).</summary>
    public static string Parameterized(Guid generic, params string[] arguments) =>
        $"pinterface({Interface(generic)};{string.Join(";", arguments)})";

    /// <summary><c>Windows.Foundation.TypedEventHandler`2</c>의 제네릭 IID.</summary>
    public static readonly Guid TypedEventHandler = new("9de1c534-6ae1-11e0-84e1-18a905bcc53f");

    /// <summary><c>TypedEventHandler&lt;sender, args&gt;</c>의 IID.</summary>
    public static Guid TypedEventHandlerOf(string sender, string args) => FromSignature(Parameterized(TypedEventHandler, sender, args));
}
