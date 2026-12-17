using System.Diagnostics;
using System.Reflection;
using System.Runtime.ExceptionServices;

namespace Mactatus.Core.Tests;

/// <summary>[Test]가 붙은 정적 메서드(동기 또는 Task)를 모두 실행한다.</summary>
[AttributeUsage(AttributeTargets.Method)]
internal sealed class TestAttribute : Attribute;

internal sealed class CheckFailed(string message) : Exception(message);

internal static class Program
{
    private static async Task<int> Main(string[] args)
    {
        var filter = args.FirstOrDefault();
        var tests = typeof(Program).Assembly.GetTypes()
            .SelectMany(type => type.GetMethods(BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic))
            .Where(method => method.GetCustomAttribute<TestAttribute>() is not null)
            .Select(method => (Name: $"{method.DeclaringType!.Name}.{method.Name}", Method: method))
            .Where(test => filter is null || test.Name.Contains(filter, StringComparison.OrdinalIgnoreCase))
            .OrderBy(test => test.Name, StringComparer.Ordinal)
            .ToList();

        var failures = new List<(string Name, Exception Error)>();
        var clock = Stopwatch.StartNew();
        foreach (var (name, method) in tests)
        {
            try
            {
                var result = method.Invoke(null, null);
                if (result is Task task) await task;
                Console.WriteLine($"  통과  {name}");
            }
            catch (Exception error)
            {
                var actual = error is TargetInvocationException { InnerException: { } inner } ? inner : error;
                failures.Add((name, actual));
                Console.WriteLine($"  실패  {name}: {actual.Message}");
            }
        }
        Console.WriteLine();
        Console.WriteLine($"{tests.Count}개 중 {tests.Count - failures.Count}개 통과, {failures.Count}개 실패 ({clock.Elapsed.TotalSeconds:0.0}초)");
        foreach (var (name, error) in failures)
        {
            Console.WriteLine();
            Console.WriteLine($"[{name}]");
            Console.WriteLine(error is CheckFailed ? error.Message : error.ToString());
        }
        return failures.Count == 0 && tests.Count > 0 ? 0 : 1;
    }
}

internal static class Check
{
    public static void True(bool condition, string what = "조건")
    {
        if (!condition) throw new CheckFailed($"{what}이(가) 참이 아니에요.");
    }

    public static void Equal<T>(T expected, T actual, string what = "값")
    {
        if (!EqualityComparer<T>.Default.Equals(expected, actual))
            throw new CheckFailed($"{what}: 기대 <{expected}>, 실제 <{actual}>");
    }

    public static void Sequence<T>(IEnumerable<T> expected, IEnumerable<T> actual, string what = "목록")
    {
        var left = expected.ToList();
        var right = actual.ToList();
        if (!left.SequenceEqual(right))
            throw new CheckFailed($"{what}: 기대 [{string.Join(", ", left)}], 실제 [{string.Join(", ", right)}]");
    }

    public static void Near(double expected, double actual, double tolerance = 1e-9, string what = "값")
    {
        if (Math.Abs(expected - actual) > tolerance) throw new CheckFailed($"{what}: 기대 {expected}, 실제 {actual}");
    }

    public static T NotNull<T>(T? value, string what = "값") where T : class =>
        value ?? throw new CheckFailed($"{what}이(가) null이에요.");

    public static T NotNull<T>(T? value, string what = "값") where T : struct =>
        value ?? throw new CheckFailed($"{what}이(가) null이에요.");

    public static void Null(object? value, string what = "값")
    {
        if (value is not null) throw new CheckFailed($"{what}: null이어야 하는데 <{value}>");
    }

    public static TException Throws<TException>(Action action) where TException : Exception
    {
        try
        {
            action();
        }
        catch (TException expected)
        {
            return expected;
        }
        catch (Exception other)
        {
            ExceptionDispatchInfo.Capture(new CheckFailed($"{typeof(TException).Name} 대신 {other.GetType().Name}: {other.Message}")).Throw();
        }
        throw new CheckFailed($"{typeof(TException).Name}이(가) 나지 않았어요.");
    }
}

internal static class Fixtures
{
    public static byte[] Bytes(string name) => File.ReadAllBytes(Path.Combine(AppContext.BaseDirectory, "Fixtures", name));

    public static string Text(string name) => File.ReadAllText(Path.Combine(AppContext.BaseDirectory, "Fixtures", name));

    /// <summary>macOS 테스트와 같은 기준 시각.</summary>
    public static readonly DateTimeOffset Now = DateTimeOffset.Parse("2026-10-15T01:00:00Z", System.Globalization.CultureInfo.InvariantCulture);
}
