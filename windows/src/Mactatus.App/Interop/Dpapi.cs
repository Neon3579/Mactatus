namespace Mactatus.App.Interop;

/// <summary>
/// Windows 데이터 보호 API(DPAPI). 이 PC의 이 사용자만 풀 수 있게 암호화한다(클립보드 기록 저장용).
/// 다른 사용자나 다른 PC로 파일을 옮기면 풀리지 않는다.
/// </summary>
internal static unsafe class Dpapi
{
    public static byte[]? Protect(byte[] plain)
    {
        fixed (byte* data = plain)
        {
            var input = new Native.DATA_BLOB { cbData = plain.Length, pbData = data };
            if (!Native.CryptProtectData(ref input, null, 0, 0, 0, Native.CRYPTPROTECT_UI_FORBIDDEN, out var output))
            {
                Core.Log.Error("dpapi", $"암호화 실패: {System.Runtime.InteropServices.Marshal.GetLastPInvokeError()}");
                return null;
            }
            return Take(output);
        }
    }

    public static byte[]? Unprotect(byte[] stored)
    {
        fixed (byte* data = stored)
        {
            var input = new Native.DATA_BLOB { cbData = stored.Length, pbData = data };
            if (!Native.CryptUnprotectData(ref input, null, 0, 0, 0, Native.CRYPTPROTECT_UI_FORBIDDEN, out var output))
            {
                Core.Log.Error("dpapi", $"복호화 실패: {System.Runtime.InteropServices.Marshal.GetLastPInvokeError()}");
                return null;
            }
            return Take(output);
        }
    }

    /// <summary>결과를 복사하고 Windows가 잡은 메모리를 놓는다.</summary>
    private static byte[] Take(Native.DATA_BLOB blob)
    {
        try
        {
            return new ReadOnlySpan<byte>(blob.pbData, blob.cbData).ToArray();
        }
        finally
        {
            Native.LocalFree((nint)blob.pbData);
        }
    }
}
