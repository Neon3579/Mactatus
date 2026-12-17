using System.Net;
using System.Net.Http.Headers;
using System.Net.NetworkInformation;
using System.Net.Security;
using System.Text;
using System.Text.Json.Nodes;

namespace Mactatus.Core.Usage;

public sealed record HttpResult(int Status, byte[] Body);

/// <summary>
/// 사용량 API 요청. 토큰은 헤더로만 보내고 로그·오류 메시지에 넣지 않는다.
/// 쿠키·캐시를 남기지 않는다.
/// </summary>
public static class Http
{
    private const string UserAgent = "Mactatus/0.1";

    private static readonly HttpClient Shared = new(new SocketsHttpHandler
    {
        UseCookies = false,
        AutomaticDecompression = DecompressionMethods.All,
        PooledConnectionLifetime = TimeSpan.FromMinutes(5),
        ConnectTimeout = TimeSpan.FromSeconds(15),
    })
    {
        Timeout = TimeSpan.FromSeconds(30),
    };

    /// <summary>
    /// 루프백(127.0.0.1, ::1)의 자체 서명 인증서(Antigravity 로컬 서버)를 받아 주는 클라이언트.
    /// <see cref="SendLocalAsync"/>가 루프백 주소가 아니면 보내지 않으므로 인증서 검사를 끈 채로도 바깥으로 나가지 않는다.
    /// </summary>
    private static readonly HttpClient Local = new(new SocketsHttpHandler
    {
        UseProxy = false,
        UseCookies = false,
        ConnectTimeout = TimeSpan.FromSeconds(3),
        SslOptions = new SslClientAuthenticationOptions
        {
            RemoteCertificateValidationCallback = static (_, _, _, _) => true,
        },
    })
    {
        Timeout = TimeSpan.FromSeconds(4),
    };

    public static Task<HttpResult> SendAsync(
        Uri url,
        HttpMethod? method = null,
        IReadOnlyDictionary<string, string>? headers = null,
        JsonNode? json = null,
        IReadOnlyDictionary<string, string>? form = null,
        CancellationToken cancellation = default) =>
        SendCoreAsync(Shared, retry: true, url, method ?? HttpMethod.Get, headers, json, form, cancellation);

    /// <summary>루프백 주소로만 보낸다(다시 시도하지 않음).</summary>
    public static Task<HttpResult> SendLocalAsync(
        Uri url,
        IReadOnlyDictionary<string, string>? headers = null,
        JsonNode? json = null,
        CancellationToken cancellation = default)
    {
        if (!url.IsLoopback) throw new ArgumentException("루프백 주소가 아니에요.", nameof(url));
        return SendCoreAsync(Local, retry: false, url, HttpMethod.Post, headers, json, null, cancellation);
    }

    private static async Task<HttpResult> SendCoreAsync(
        HttpClient client,
        bool retry,
        Uri url,
        HttpMethod method,
        IReadOnlyDictionary<string, string>? headers,
        JsonNode? json,
        IReadOnlyDictionary<string, string>? form,
        CancellationToken cancellation)
    {
        for (var attempt = 0; ; attempt++)
        {
            using var request = new HttpRequestMessage(method, url);
            var hasAgent = false;
            foreach (var (name, value) in headers ?? new Dictionary<string, string>())
            {
                hasAgent |= name.Equals("User-Agent", StringComparison.OrdinalIgnoreCase);
                request.Headers.TryAddWithoutValidation(name, value);
            }
            if (!hasAgent) request.Headers.TryAddWithoutValidation("User-Agent", UserAgent);
            if (json is not null)
            {
                var content = new ByteArrayContent(Encoding.UTF8.GetBytes(json.ToJsonString()));
                content.Headers.ContentType = new MediaTypeHeaderValue("application/json");
                request.Content = content;
            }
            else if (form is not null)
            {
                request.Content = new FormUrlEncodedContent(form);
            }

            try
            {
                using var response = await client.SendAsync(request, cancellation).ConfigureAwait(false);
                var body = await response.Content.ReadAsByteArrayAsync(cancellation).ConfigureAwait(false);
                return new HttpResult((int)response.StatusCode, body);
            }
            catch (Exception error) when (!cancellation.IsCancellationRequested && retry && attempt == 0 && IsTransient(error))
            {
                await Task.Delay(TimeSpan.FromSeconds(2), cancellation).ConfigureAwait(false);
            }
            catch (Exception error) when (!cancellation.IsCancellationRequested && error is HttpRequestException or TaskCanceledException or IOException)
            {
                throw UsageIssue.Network(FriendlyMessage(error, url.Host));
            }
        }
    }

    /// <summary>잠깐 기다렸다 다시 하면 될 만한 오류.</summary>
    internal static bool IsTransient(Exception error) => error switch
    {
        TaskCanceledException { InnerException: TimeoutException } => true,
        HttpRequestException http => http.HttpRequestError is HttpRequestError.NameResolutionError
            or HttpRequestError.ConnectionError or HttpRequestError.ResponseEnded,
        IOException => true,
        _ => false,
    };

    internal static string FriendlyMessage(Exception error, string host, bool? online = null)
    {
        var isOnline = online ?? NetworkInterface.GetIsNetworkAvailable();
        switch (error)
        {
            case TaskCanceledException:
                return $"{host} 응답이 늦어요(시간 초과).";
            case HttpRequestException http:
                if (!isOnline && http.HttpRequestError is HttpRequestError.NameResolutionError or HttpRequestError.ConnectionError)
                    return "인터넷에 연결돼 있지 않아요.";
                return http.HttpRequestError switch
                {
                    HttpRequestError.NameResolutionError => $"{host} 주소를 찾지 못했어요.",
                    HttpRequestError.ResponseEnded => "연결이 중간에 끊겼어요.",
                    HttpRequestError.SecureConnectionError => $"{host}와 보안 연결을 맺지 못했어요.",
                    _ => $"{host}에 연결하지 못했어요.",
                };
            case IOException:
                return "연결이 중간에 끊겼어요.";
            default:
                return $"{host}에 연결하지 못했어요.";
        }
    }
}
