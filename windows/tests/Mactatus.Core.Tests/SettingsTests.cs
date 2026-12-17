using Mactatus.Core.Settings;
using Mactatus.Core.Usage;

namespace Mactatus.Core.Tests;

internal static class SettingsTests
{
    [Test]
    public static void DefaultsWithoutFile()
    {
        WithFolder(path =>
        {
            var settings = AppSettings.Load(path);
            Check.Equal(3, settings.RefreshMinutes);
            Check.True(settings.AlertsEnabled, "한도 알림");
            Check.Equal(80, settings.WarnPercent);
            Check.Equal(95, settings.CriticalPercent);
            Check.True(!settings.ResetAlertsEnabled, "리셋 알림은 꺼짐");
            Check.True(settings.ClaudeEnabled && settings.CodexEnabled && settings.GeminiEnabled, "서비스");
            Check.True(settings.ClaudeCliRefresh, "claude 다시 읽기");
            Check.Equal(UsageIconStyle.Gauge, settings.UsageIconStyle);
            Check.True(settings.SystemIconEnabled, "시스템 아이콘");
            Check.Equal(SystemIconStyle.Graph, settings.SystemIconStyle);
            Check.Equal(5, settings.ProcessCount);
            Check.True(!File.Exists(path), "바꾸기 전에는 파일을 만들지 않음");
        });
    }

    [Test]
    public static void ChangesAreSavedAndReloaded()
    {
        WithFolder(path =>
        {
            var settings = AppSettings.Load(path);
            var changed = new List<string>();
            settings.Changed += changed.Add;
            settings.RefreshMinutes = 10;
            settings.CodexEnabled = false;
            settings.UsageIconStyle = UsageIconStyle.Number;
            settings.SystemIconStyle = SystemIconStyle.Icon;
            settings.ProcessCount = 0;
            settings.ProcessCount = 0;
            Check.Sequence(["RefreshMinutes", "CodexEnabled", "UsageIconStyle", "SystemIconStyle", "ProcessCount"], changed, "같은 값은 다시 알리지 않음");
            Check.True(File.Exists(path), "저장됨");
            Check.True(!File.Exists(path + ".tmp"), "임시 파일은 남지 않음");
            Check.True(File.ReadAllText(path).Contains("\"usageIconStyle\": \"number\"", StringComparison.Ordinal), "읽기 쉬운 이름으로 저장");

            var reloaded = AppSettings.Load(path);
            Check.Equal(10, reloaded.RefreshMinutes);
            Check.True(!reloaded.CodexEnabled && !reloaded.IsEnabled(ProviderId.Codex), "Codex 꺼짐");
            Check.True(reloaded.IsEnabled(ProviderId.Claude), "Claude 켜짐");
            Check.Equal(UsageIconStyle.Number, reloaded.UsageIconStyle);
            Check.Equal(SystemIconStyle.Icon, reloaded.SystemIconStyle);
            Check.Equal(0, reloaded.ProcessCount);
            Check.Equal(new AlertSettings(true, 80, 95, false), reloaded.Alerts);
        });
    }

    [Test]
    public static void OutOfRangeValuesAreFixed()
    {
        WithFolder(path =>
        {
            File.WriteAllText(path, """
                {"refreshMinutes": 0, "warnPercent": 200, "criticalPercent": 10, "processCount": -3,
                 "usageIconStyle": 7, "systemIconStyle": "number", "unknownSetting": true}
                """);
            var settings = AppSettings.Load(path);
            Check.Equal(1, settings.RefreshMinutes);
            Check.Equal(95, settings.WarnPercent);
            Check.Equal(60, settings.CriticalPercent);
            Check.Equal(0, settings.ProcessCount);
            Check.Equal(UsageIconStyle.Gauge, settings.UsageIconStyle, "없는 모양 번호는 기본값");
            Check.Equal(SystemIconStyle.Number, settings.SystemIconStyle);
            Check.True(settings.ClaudeEnabled, "빠진 값은 기본값");

            settings.WarnPercent = 5;
            Check.Equal(50, settings.WarnPercent, "설정 화면 밖의 값도 범위 안으로");
        });
    }

    [Test]
    public static void BrokenFileFallsBackToDefaults()
    {
        WithFolder(path =>
        {
            File.WriteAllText(path, "{ not json");
            var settings = AppSettings.Load(path);
            Check.Equal(3, settings.RefreshMinutes);
            Check.Equal("{ not json", File.ReadAllText(path), "바꾸기 전에는 그대로 둠");

            File.WriteAllText(path, """{"usageIconStyle": "sparkle", "refreshMinutes": 15}""");
            Check.Equal(3, AppSettings.Load(path).RefreshMinutes, "모르는 모양 이름이 있으면 파일 전체를 기본값으로");
        });
    }

    private static void WithFolder(Action<string> test)
    {
        var folder = Path.Combine(Path.GetTempPath(), "mactatus-tests", Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(folder);
        try
        {
            test(Path.Combine(folder, "settings.json"));
        }
        finally
        {
            Directory.Delete(folder, recursive: true);
        }
    }
}
