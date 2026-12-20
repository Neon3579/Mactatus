using System.Collections.Specialized;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using Mactatus.App.Interop;
using Mactatus.App.Tray;
using Mactatus.App.UI;
using Mactatus.Core;
using Mactatus.Core.Island;

namespace Mactatus.App.Island.Modules;

/// <summary>
/// 클립보드 기록(맥 버전 ClipboardModule). 복사한 글·그림·파일을 이 PC에만 기록하고, 탭에서 누르면 다시 복사한다.
/// - 클립보드가 바뀔 때만 Windows가 알려 준다(AddClipboardFormatListener). 계속 확인하지 않는다
/// - 비밀번호 관리자가 "기록하지 말라"고 표시한 내용(ExcludeClipboardContentFromMonitorProcessing 등)은 저장하지 않는다
/// - 저장 파일은 Windows 데이터 보호 API로 암호화해서 이 사용자만 풀 수 있다(%LOCALAPPDATA%\Mactatus\Clipboard)
/// </summary>
internal sealed class ClipboardModule : IslandModule
{
    private const int MaxTextLength = 1_000_000;
    private const int VisibleRows = 40;

    public static string Folder => Path.Combine(UserPaths.MactatusLocal, "Clipboard");

    private readonly MessageWindow window;
    private readonly HwndSourceHook hook;
    private readonly ClipboardDisk disk = new(Folder, Dpapi.Protect, Dpapi.Unprotect);
    private readonly DispatcherTimer settle = new(DispatcherPriority.Background) { Interval = TimeSpan.FromMilliseconds(150) };
    private readonly Dictionary<string, ImageSource?> thumbnails = [];
    private readonly bool listening;
    private IReadOnlyList<ClipboardItem> items = [];
    private uint ownSequence;
    private bool tabVisible;
    private bool dirty = true;
    private int retries;

    /// <summary>
    /// 클립보드는 이 STA 스레드에서 읽는다. 내용을 달라고 할 때에야 만들어 주는 앱(지연 렌더링·원격 데스크톱 등)이
    /// 늦거나 멈춰도 아일랜드가 같이 멈추지 않게.
    /// </summary>
    private ComThread reader = NewReader();
    private Task<Captured?>? reading;
    private long readingSince;
    private bool readAgain;
    /// <summary>기록 읽기·저장(암호화·파일 쓰기)은 백그라운드에서 차례대로 한다.</summary>
    private Task storage;
    private bool loaded;
    private bool discardLoaded;
    private bool disposed;

    private readonly StackPanel expanded = new();
    private readonly TextBox search;
    private readonly TextBlock searchHint;
    private readonly StackPanel rows = new();
    private readonly TextBlock noMatch;
    private readonly Button clearButton;
    private readonly FrameworkElement empty;

    public ClipboardModule(MessageWindow window, int limit)
    {
        this.window = window;
        Limit = limit;
        var load = Task.Run(() => disk.Load());
        storage = load;
        _ = FinishLoading(load);

        // 머리: 제목 · 검색 · 지우기
        searchHint = IslandStyle.Line("검색", Theme.Caption, Theme.TextTertiary);
        searchHint.IsHitTestVisible = false;
        searchHint.Margin = new Thickness(10, 0, 0, 0);
        search = new TextBox { Width = 180, Height = 30, MinHeight = 0, VerticalContentAlignment = VerticalAlignment.Center, Padding = new Thickness(8, 0, 8, 0) };
        AutomationProperties.SetName(search, "클립보드 기록 검색");
        search.PreviewMouseLeftButtonDown += (_, _) => ActivateForTyping();
        search.GotKeyboardFocus += (_, _) => searchHint.Visibility = Visibility.Collapsed;
        search.LostKeyboardFocus += (_, _) => searchHint.Visibility = search.Text.Length == 0 ? Visibility.Visible : Visibility.Collapsed;
        search.TextChanged += (_, _) => Render();
        search.KeyDown += (_, e) =>
        {
            if (e.Key != Key.Escape || search.Text.Length == 0) return;
            search.Text = "";
            e.Handled = true;
        };
        var searchBox = new Grid { Margin = new Thickness(0, 0, 4, 0) };
        searchBox.Children.Add(search);
        searchBox.Children.Add(searchHint);
        clearButton = IslandStyle.GlyphButton(IslandStyle.GlyphClear, "고정하지 않은 기록 지우기", (_, _) => ClearUnpinned(), size: 14, width: 32, height: 30);
        expanded.Children.Add(IslandStyle.Header("클립보드", null, searchBox, clearButton));

        expanded.Children.Add(rows);
        noMatch = Theme.Text("찾는 내용이 없어요", Theme.Caption, Theme.TextSecondary);
        noMatch.Margin = new Thickness(8, 8, 0, 8);
        expanded.Children.Add(noMatch);
        empty = IslandStyle.EmptyState(IslandStyle.GlyphClipboard, "복사한 내용이 여기에 쌓여요", "글·그림·파일을 복사하면 이 PC에만 기록돼요. 누르면 다시 복사해요.");
        expanded.Children.Add(empty);

        settle.Tick += (_, _) => Read();
        hook = WndProc;
        window.AddHook(hook);
        listening = Native.AddClipboardFormatListener(window.Handle);
        if (!listening) Log.Error("clipboard", $"클립보드 변경 알림을 받지 못해요: {Marshal.GetLastPInvokeError()}");
        Render();
    }

    public override string Title => "클립보드";
    public override string Glyph => IslandStyle.GlyphClipboard;
    public override FrameworkElement Expanded => expanded;

    /// <summary>고정하지 않은 항목을 몇 개까지 남길지(설정).</summary>
    public int Limit
    {
        get;
        set
        {
            field = value;
            if (!loaded) return;
            var (kept, removed) = ClipboardRules.Trimmed(items, value);
            if (removed.Count == 0) return;
            items = kept;
            Store(() =>
            {
                disk.Discard(removed);
                disk.Save(kept);
            });
            ItemsChanged();
        }
    }

    public override void TabShown()
    {
        tabVisible = true;
        if (dirty) Render();
    }

    public override void TabHidden()
    {
        tabVisible = false;
        if (search.Text.Length > 0) search.Text = "";
    }

    // MARK: - 클립보드 읽기

    private nint WndProc(nint hwnd, int message, nint wParam, nint lParam, ref bool handled)
    {
        if (message == Native.WM_CLIPBOARDUPDATE)
        {
            // 앱이 형식을 여러 번에 나눠 넣기도 해서 잠깐 기다렸다가 한 번 읽는다
            retries = 0;
            settle.Stop();
            settle.Start();
        }
        return 0;
    }

    /// <summary>이 시간보다 오래 읽고 있으면 멈춘 것으로 보고 새 스레드로 읽는다.</summary>
    private const long StuckAfterMilliseconds = 10_000;

    private static ComThread NewReader() => new("Mactatus 클립보드", ApartmentState.STA);

    private async Task FinishLoading(Task<IReadOnlyList<ClipboardItem>> load)
    {
        IReadOnlyList<ClipboardItem> stored;
        try
        {
            stored = await load;
        }
        catch (Exception error)
        {
            Log.Error("clipboard", $"클립보드 기록을 읽지 못했어요: {error.GetType().Name}");
            stored = [];
        }
        if (disposed) return;
        // 읽는 동안 "모두 지우기"를 눌렀으면 읽은 것은 버린다
        if (!discardLoaded) items = stored;
        loaded = true;
        ItemsChanged();
        if (readAgain)
        {
            readAgain = false;
            settle.Start();
        }
    }

    private async void Read()
    {
        settle.Stop();
        if (disposed) return;
        if (!loaded)
        {
            readAgain = true;
            return;
        }
        var sequence = Native.GetClipboardSequenceNumber();
        if (sequence != 0 && sequence == ownSequence) return;
        if (reading is not null)
        {
            // 앞의 읽기가 아직 안 끝남: 끝나면 한 번 더 읽는다.
            // 너무 오래 걸리면(내용을 넘겨줄 앱이 멈춤) 그 스레드는 놓아두고 새 스레드로 읽는다
            if (Environment.TickCount64 - readingSince < StuckAfterMilliseconds)
            {
                readAgain = true;
                return;
            }
            Log.Error("clipboard", "클립보드를 읽다가 멈춰서 새 스레드로 읽어요.");
            reader.Abandon();
            reader = NewReader();
        }
        var task = reader.Run(ReadClipboard);
        reading = task;
        readingSince = Environment.TickCount64;
        Captured? captured = null;
        var busy = false;
        try
        {
            captured = await task;
        }
        catch (ExternalException)
        {
            busy = true;
        }
        catch (Exception error)
        {
            Log.Error("clipboard", $"클립보드를 읽지 못했어요: {error.GetType().Name}");
        }
        // 멈춘 것으로 보고 버린 읽기면 결과도 버린다
        if (reading != task || disposed) return;
        reading = null;
        if (busy)
        {
            // 다른 앱이 클립보드를 붙잡고 있음: 조금 뒤에 다시
            if (++retries <= 3) settle.Start();
            return;
        }
        retries = 0;
        if (captured is not null) await Add(captured);
        if (readAgain && !disposed)
        {
            readAgain = false;
            settle.Start();
        }
    }

    /// <summary>클립보드 스레드에서 읽은 내용(파일 목록·PNG·글 중 하나).</summary>
    private sealed record Captured(string[]? Paths = null, byte[]? Png = null, string? Hash = null, string? Text = null);

    /// <summary>파일 > 그림 > 글 순서로 읽는다(클립보드 스레드). 기록하지 말라는 표시가 있거나 읽을 것이 없으면 null.</summary>
    private static Captured? ReadClipboard()
    {
        if (Clipboard.GetDataObject() is not { } data) return null;
        var formats = data.GetFormats(false);
        if (formats.Length == 0 || ClipboardRules.ShouldSkip(formats, name => ReadNumber(data, name))) return null;
        if (formats.Contains(DataFormats.FileDrop) && data.GetData(DataFormats.FileDrop) is string[] { Length: > 0 } paths)
            return new Captured(Paths: paths);
        if (ReadPng(data, formats) is { } png) return new Captured(Png: png, Hash: Convert.ToHexString(SHA256.HashData(png)));
        if (formats.Contains(DataFormats.UnicodeText) && data.GetData(DataFormats.UnicodeText) is string text
            && text.Length <= MaxTextLength && !string.IsNullOrWhiteSpace(text))
            return new Captured(Text: text);
        return null;
    }

    /// <summary>읽은 내용을 기록 맨 앞에 넣는다. 처음 보는 그림은 저장하고 나서 넣는다.</summary>
    private async Task Add(Captured captured)
    {
        var now = DateTimeOffset.Now;
        ClipboardItem? item = null;
        if (captured.Paths is { } paths) item = ClipboardItem.FromFiles(paths, now);
        else if (captured is { Png: { } png, Hash: { } hash })
        {
            if (items.FirstOrDefault(existing => existing.ImageHash == hash) is { ImageName: { } known } existing)
                item = ClipboardItem.FromImage(known, hash, now) with { IsPinned = existing.IsPinned };
            else if (await Stored(() => disk.SaveImage(png)) is { } name && !disposed)
                item = ClipboardItem.FromImage(name, hash, now);
        }
        else if (captured.Text is { } text) item = ClipboardItem.FromText(text, now);
        if (item is null || disposed) return;
        var (kept, removed) = ClipboardRules.Adding(item, items, Limit);
        items = kept;
        Store(() =>
        {
            disk.Discard(removed);
            disk.Save(kept);
        });
        ItemsChanged();
    }

    /// <summary>저장 작업을 차례대로 백그라운드에서 한다(파일 쓰기·암호화가 느려도 화면은 그대로).</summary>
    private void Store(Action action) => Stored(() =>
    {
        action();
        return true;
    });

    private Task<T?> Stored<T>(Func<T> function)
    {
        var next = storage.ContinueWith(_ =>
        {
            try
            {
                return function();
            }
            catch (Exception error)
            {
                Log.Error("clipboard", $"클립보드 기록을 저장하지 못했어요: {error.GetType().Name}");
                return default;
            }
        }, CancellationToken.None, TaskContinuationOptions.None, TaskScheduler.Default);
        storage = next;
        return next;
    }

    /// <summary>"CanIncludeInClipboardHistory" 같은 숫자(DWORD) 형식을 읽는다.</summary>
    private static int? ReadNumber(IDataObject data, string format)
    {
        try
        {
            return data.GetData(format) is MemoryStream { Length: >= 4 } stream ? BitConverter.ToInt32(stream.ToArray(), 0) : null;
        }
        catch (Exception error) when (error is ExternalException or OutOfMemoryException)
        {
            return null;
        }
    }

    /// <summary>그림을 PNG로. 앱이 PNG를 함께 넣었으면 그대로, 아니면 비트맵을 PNG로 바꾼다.</summary>
    private static byte[]? ReadPng(IDataObject data, string[] formats)
    {
        if (formats.Contains("PNG") && data.GetData("PNG") is MemoryStream stream && stream.Length > 0) return stream.ToArray();
        if (!formats.Contains(DataFormats.Bitmap) && !formats.Contains(DataFormats.Dib)) return null;
        if (Clipboard.GetImage() is not { } image) return null;
        var encoder = new PngBitmapEncoder();
        encoder.Frames.Add(BitmapFrame.Create(image));
        using var output = new MemoryStream();
        encoder.Save(output);
        return output.ToArray();
    }

    // MARK: - 동작

    /// <summary>클립보드에 다시 넣고(붙여넣기는 하지 않음) 맨 앞으로 올린다. 아일랜드는 접는다.</summary>
    private async void Copy(ClipboardItem item)
    {
        try
        {
            switch (item.Kind)
            {
                case ClipboardKind.Text:
                    Clipboard.SetText(item.Text ?? "");
                    break;
                case ClipboardKind.Image:
                    if (item.ImageName is not { } name) return;
                    var bytes = await Task.Run(() => disk.LoadImage(name));
                    if (disposed || IslandStyle.Decode(bytes, 0) is not { } image) return;
                    Clipboard.SetImage(image);
                    break;
                case ClipboardKind.Files:
                    // 네트워크 경로는 확인이 오래 걸릴 수 있다
                    var existing = await Task.Run(() => (item.Paths ?? []).Where(path => File.Exists(path) || Directory.Exists(path)).ToArray());
                    if (disposed || existing.Length == 0) return;
                    var list = new StringCollection();
                    list.AddRange(existing);
                    Clipboard.SetFileDropList(list);
                    break;
            }
        }
        catch (ExternalException error)
        {
            Log.Error("clipboard", $"클립보드에 넣지 못했어요: {error.GetType().Name}");
            return;
        }
        ownSequence = Native.GetClipboardSequenceNumber();
        var (kept, removed) = ClipboardRules.Adding(item with { Date = DateTimeOffset.Now }, items, Limit);
        items = kept;
        Store(() =>
        {
            disk.Discard(removed);
            disk.Save(kept);
        });
        ItemsChanged();
        Host?.Collapse();
    }

    private void TogglePin(ClipboardItem item)
    {
        var kept = items.Select(existing => existing.Id == item.Id ? existing with { IsPinned = !existing.IsPinned } : existing).ToList();
        items = kept;
        Store(() => disk.Save(kept));
        ItemsChanged();
    }

    private void Delete(ClipboardItem item)
    {
        var kept = items.Where(existing => existing.Id != item.Id).ToList();
        items = kept;
        Store(() =>
        {
            disk.Discard([item]);
            disk.Save(kept);
        });
        ItemsChanged();
    }

    private void ClearUnpinned()
    {
        var removed = items.Where(item => !item.IsPinned).ToList();
        var kept = items.Where(item => item.IsPinned).ToList();
        items = kept;
        Store(() =>
        {
            disk.Discard(removed);
            disk.Save(kept);
        });
        ItemsChanged();
    }

    /// <summary>설정의 "기록 모두 지우기"(고정한 것까지).</summary>
    public void ClearAll()
    {
        if (!loaded) discardLoaded = true;
        items = [];
        thumbnails.Clear();
        Store(DeleteStored);
        ItemsChanged();
    }

    /// <summary>모듈이 꺼져 있을 때 저장된 기록을 지운다.</summary>
    public static void DeleteStored()
    {
        try
        {
            if (Directory.Exists(Folder)) Directory.Delete(Folder, recursive: true);
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            Log.Error("clipboard", $"기록을 지우지 못했어요: {error.GetType().Name}");
        }
    }

    /// <summary>검색 칸에 글자를 치려면 아일랜드 창이 키보드를 받아야 한다(평소에는 다른 앱의 키보드를 뺏지 않는다).</summary>
    private void ActivateForTyping()
    {
        if (Window.GetWindow(search) is { IsActive: false } owner) owner.Activate();
    }

    /// <summary>탭이 보일 때만 바로 다시 그린다(안 보이면 다음에 열 때).</summary>
    private void ItemsChanged()
    {
        dirty = true;
        if (tabVisible) Render();
    }

    // MARK: - 화면

    private void Render()
    {
        dirty = false;
        rows.Children.Clear();
        var filtered = ClipboardRules.Filtered(items, search.Text);
        var now = DateTimeOffset.Now;
        foreach (var item in filtered.Take(VisibleRows)) rows.Children.Add(Row(item, now));
        empty.Visibility = items.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        noMatch.Visibility = items.Count > 0 && filtered.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        clearButton.IsEnabled = items.Any(item => !item.IsPinned);
        // 지워진 항목의 미리보기는 놓는다
        foreach (var name in thumbnails.Keys.Where(name => items.All(item => item.ImageName != name)).ToList()) thumbnails.Remove(name);
        NotifyChanged();
    }

    private Border Row(ClipboardItem item, DateTimeOffset now)
    {
        var row = new DockPanel { LastChildFill = true };
        var leading = Leading(item);
        leading.Margin = new Thickness(0, 0, 10, 0);
        DockPanel.SetDock(leading, Dock.Left);
        row.Children.Add(leading);

        var trailing = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
        if (item.IsPinned)
        {
            var pin = Theme.Glyph(IslandStyle.GlyphPin, 12, Theme.TextSecondary);
            pin.Margin = new Thickness(8, 0, 0, 0);
            trailing.Children.Add(pin);
        }
        var when = IslandStyle.Line(IslandStyle.Ago(item.Date, now), Theme.Caption - 1, Theme.TextTertiary);
        when.Margin = new Thickness(8, 0, 4, 0);
        trailing.Children.Add(when);
        DockPanel.SetDock(trailing, Dock.Right);
        row.Children.Add(trailing);

        var summary = IslandStyle.Line(item.Summary, Theme.Caption + 1);
        row.Children.Add(summary);

        var border = new Border { Child = row, Padding = new Thickness(8, 5, 6, 5), CornerRadius = new CornerRadius(6), Background = Brushes.Transparent, Cursor = Cursors.Hand, Focusable = true };
        border.MouseEnter += (_, _) => border.SetResourceReference(Border.BackgroundProperty, "SubtleFillColorSecondaryBrush");
        border.MouseLeave += (_, _) => border.Background = Brushes.Transparent;
        border.MouseLeftButtonUp += (_, e) =>
        {
            e.Handled = true;
            Copy(item);
        };
        border.KeyDown += (_, e) =>
        {
            if (e.Key is Key.Enter or Key.Space) Copy(item);
            else if (e.Key == Key.Delete) Delete(item);
            else return;
            e.Handled = true;
        };
        var menu = new ContextMenu();
        menu.Items.Add(FileViews.MenuItem("복사", () => Copy(item)));
        menu.Items.Add(FileViews.MenuItem(item.IsPinned ? "고정 해제" : "고정", () => TogglePin(item)));
        menu.Items.Add(new Separator());
        menu.Items.Add(FileViews.MenuItem("기록에서 지우기", () => Delete(item)));
        border.ContextMenu = menu;
        border.ToolTip = item.Kind == ClipboardKind.Text ? Preview(item.Text) : item.Summary;
        var kind = item.Kind switch { ClipboardKind.Image => "그림", ClipboardKind.Files => "파일", _ => "글" };
        AutomationProperties.SetName(border, $"{kind}: {item.Summary}, {when.Text}{(item.IsPinned ? ", 고정됨" : "")}");
        AutomationProperties.SetHelpText(border, "Enter로 다시 복사, Delete로 기록에서 지우기");
        return border;
    }

    /// <summary>왼쪽: 그림이면 작은 미리보기, 파일이면 파일 아이콘, 글이면 문서 아이콘.</summary>
    private FrameworkElement Leading(ClipboardItem item)
    {
        switch (item.Kind)
        {
            case ClipboardKind.Image when item.ImageName is { } name:
                if (!thumbnails.TryGetValue(name, out var thumbnail)) LoadThumbnail(name);
                return IslandStyle.RoundedImage(thumbnail, 36, 24, 4);
            case ClipboardKind.Files when item.Paths is [var first, ..]:
                var icon = new Image { Width = 20, Height = 20, Margin = new Thickness(8, 2, 8, 2) };
                FileViews.LoadIcon(icon, first, 40);
                return icon;
            default:
                var glyph = Theme.Glyph(IslandStyle.GlyphDocument, 16, Theme.TextSecondary);
                glyph.Width = 36;
                glyph.TextAlignment = TextAlignment.Center;
                return glyph;
        }
    }

    /// <summary>작은 미리보기는 백그라운드에서 풀고(그림이 크면 오래 걸린다), 다 되면 목록을 다시 그린다.</summary>
    private async void LoadThumbnail(string name)
    {
        thumbnails[name] = null;
        BitmapSource? image = null;
        try
        {
            image = await Task.Run(() => IslandStyle.Decode(disk.LoadImage(name), 96));
        }
        catch (Exception error)
        {
            Log.Error("clipboard", $"미리보기를 읽지 못했어요: {error.GetType().Name}");
        }
        if (disposed || image is null || !thumbnails.ContainsKey(name)) return;
        thumbnails[name] = image;
        ItemsChanged();
    }

    /// <summary>도구 설명에 보일 글(너무 길면 자름).</summary>
    private static string Preview(string? text)
    {
        var value = (text ?? "").Trim();
        return value.Length > 400 ? value[..400] + "…" : value;
    }

    public override void Dispose()
    {
        disposed = true;
        settle.Stop();
        reader.Abandon();
        if (listening) Native.RemoveClipboardFormatListener(window.Handle);
        window.RemoveHook(hook);
        base.Dispose();
    }
}
