<#
.SYNOPSIS
    Mactatus Sparse Package(외부 위치 MSIX 신원)를 등록하거나 해제합니다.
    등록하면 Mactatus.exe가 Windows 공식 실시간 알림 이벤트(NotificationChanged)를
    주기적인 조회 없이 수신할 수 있어, Windows 방해 금지 또는 앱별 알림 배너를 꺼도
    다이나믹 아일랜드에 알림이 즉시 표시됩니다.
.EXAMPLE
    .\register-identity.ps1
    .\register-identity.ps1 -Uninstall
#>
[CmdletBinding()]
param(
    [switch]$Uninstall,
    [switch]$ForceSigned,
    [switch]$NoRestart,
    [string]$ExternalLocation
)

$ErrorActionPreference = 'Stop'

# 화면에 나오는 글: 한국어, 영어, 일본어, 중국어(간체) 순서로 적는다. Windows 표시 언어를 따르고, 네 언어가 아니면 영어로 나온다.
# PowerShell은 둥근 따옴표(“ ”)도 큰따옴표로 읽으므로 글은 작은따옴표로 감싼다.
$Language = switch -Regex ([cultureinfo]::CurrentUICulture.Name) {
    '^ko' { 0; break }
    '^ja' { 2; break }
    '^zh(?!.*-(Hant|TW|HK|MO))' { 3; break }
    default { 1 }
}
function Text([string]$Ko, [string]$En, [string]$Ja, [string]$Zh, $Value) {
    return @($Ko, $En, $Ja, $Zh)[$Language] -f $Value
}

$PackageName = 'Mactatus.Windows'
$Publisher = 'CN=Mactatus'
$CertificateName = 'Mactatus Local Sparse Package'
$IdentityDir = Join-Path $PSScriptRoot 'app\identity'
$ManifestPath = Join-Path $IdentityDir 'AppxManifest.xml'
if ([string]::IsNullOrWhiteSpace($ExternalLocation)) {
    # 배포 ZIP에서는 스크립트와 실행 파일이 같은 폴더에 있다.
    $ExternalLocation = if (Test-Path -LiteralPath (Join-Path $PSScriptRoot 'Mactatus.exe') -PathType Leaf) {
        $PSScriptRoot
    } else {
        Join-Path $PSScriptRoot 'build\Mactatus'
    }
}
$ExePath = Join-Path $ExternalLocation 'Mactatus.exe'
$WorkDir = Join-Path $env:LOCALAPPDATA 'Mactatus\identity'
$MsixPath = Join-Path $WorkDir 'Mactatus.Identity.msix'

function Test-IsAdmin {
    $principal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
    return $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

function Test-DeveloperMode {
    $reg = Get-ItemProperty -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock' -ErrorAction SilentlyContinue
    return ($null -ne $reg -and $reg.AllowDevelopmentWithoutDevLicense -eq 1)
}

function Find-SdkTool([string]$ToolName) {
    $cmd = Get-Command $ToolName -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    $kits = Get-ChildItem 'C:\Program Files (x86)\Windows Kits\10\bin\*\x64' -ErrorAction SilentlyContinue |
        Sort-Object FullName -Descending
    foreach ($dir in $kits) {
        $candidate = Join-Path $dir.FullName $ToolName
        if (Test-Path $candidate) { return $candidate }
    }
    return $null
}

function Restart-Mactatus {
    if ($NoRestart -or -not (Test-Path -LiteralPath $ExePath)) { return }
    $running = @(Get-Process -Name 'Mactatus' -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -eq $ExePath })
    foreach ($app in $running) {
        # 메시지 창에 정상 종료를 요청한다. 응답이 없으면 강제로 종료하지 않는다.
        & "$env:SystemRoot\System32\taskkill.exe" /PID $app.Id | Out-Null
        if (-not $app.WaitForExit(5000)) {
            Write-Warning (Text '실행 중인 Mactatus를 직접 종료한 뒤 다시 실행해 주세요.' `
                'Quit Mactatus yourself, then start it again.' `
                '実行中のMactatusを終了してから、もう一度起動してください。' `
                '请手动退出正在运行的 Mactatus，然后重新启动。')
            return
        }
    }
    # explorer.exe를 통해 실행하면 관리자 권한 창에서 실행했더라도 일반 사용자(Medium IL)로 안전하게 재시작됩니다.
    Start-Process -FilePath "$env:SystemRoot\explorer.exe" -ArgumentList ('"' + $ExePath + '"')
    Write-Host (Text '[완료] Mactatus를 다시 실행했습니다: {0}' `
        '[Done] Restarted Mactatus: {0}' `
        '[完了] Mactatusを再起動しました: {0}' `
        '[完成] 已重新启动 Mactatus：{0}' $ExePath) -ForegroundColor Green
}

if ($Uninstall) {
    $existing = Get-AppxPackage -Name $PackageName -ErrorAction SilentlyContinue |
        Where-Object { $_.Publisher -eq $Publisher }
    if ($existing) {
        $existing | Remove-AppxPackage
        Write-Host (Text '[완료] Sparse Package({0})를 제거했습니다.' `
            '[Done] Removed the sparse package ({0}).' `
            '[完了] スパース パッケージ({0})を削除しました。' `
            '[完成] 已移除稀疏包（{0}）。' $PackageName) -ForegroundColor Green
    } else {
        Write-Host (Text '[안내] 등록된 {0} 패키지가 없습니다.' `
            '[Info] The {0} package is not registered.' `
            '[情報] {0} パッケージは登録されていません。' `
            '[提示] 未注册 {0} 包。' $PackageName) -ForegroundColor Yellow
    }
    Remove-Item -LiteralPath $MsixPath -Force -ErrorAction SilentlyContinue
    # 같은 주체 이름으로 만든 다른 인증서는 보존한다.
    $owned = @(Get-ChildItem 'Cert:\CurrentUser\My' -ErrorAction SilentlyContinue |
        Where-Object { $_.Subject -eq $Publisher -and $_.FriendlyName -eq $CertificateName })
    foreach ($cert in $owned) {
        $trustPath = "Cert:\LocalMachine\TrustedPeople\$($cert.Thumbprint)"
        if (Test-Path -LiteralPath $trustPath) {
            if (-not (Test-IsAdmin)) {
                Write-Warning (Text '인증서까지 제거하려면 관리자 권한으로 -Uninstall을 다시 실행해 주세요.' `
                    'To remove the certificate as well, run this again with -Uninstall as administrator.' `
                    '証明書も削除するには、管理者として-Uninstallをもう一度実行してください。' `
                    '若要同时移除证书，请以管理员身份再次运行 -Uninstall。')
                continue
            }
            Remove-Item -LiteralPath $trustPath
        }
        Remove-Item -LiteralPath $cert.PSPath
    }
    Restart-Mactatus
    exit 0
}

if (-not (Test-Path -LiteralPath $ManifestPath)) {
    throw (Text 'AppxManifest.xml을 찾을 수 없습니다: {0}' `
        'AppxManifest.xml was not found: {0}' `
        'AppxManifest.xmlが見つかりません: {0}' `
        '找不到 AppxManifest.xml：{0}' $ManifestPath)
}
if (-not (Test-Path -LiteralPath $ExePath)) {
    throw (Text 'Mactatus.exe를 찾을 수 없습니다: {0} (배포 ZIP 전체를 풀거나 windows\build.cmd를 실행해 주세요.)' `
        'Mactatus.exe was not found: {0} (Extract the entire ZIP, or run windows\build.cmd.)' `
        'Mactatus.exeが見つかりません: {0} (ZIPをすべて展開するか、windows\build.cmdを実行してください。)' `
        '找不到 Mactatus.exe：{0}（请解压整个 ZIP，或运行 windows\build.cmd。）' $ExePath)
}

$devMode = Test-DeveloperMode
$isAdmin = Test-IsAdmin

# 준비와 서명이 끝나기 전에 기존 등록을 삭제하지 않는다.
function Remove-PreviousRegistration {
    $existing = Get-AppxPackage -Name $PackageName -ErrorAction SilentlyContinue |
        Where-Object { $_.Publisher -eq $Publisher }
    if ($existing) { $existing | Remove-AppxPackage }
}

if ($devMode -and -not $ForceSigned) {
    Write-Host (Text '[모드] Windows 개발자 모드 감지 — 인증서 없이 AppxManifest.xml로 직접 등록합니다.' `
        '[Mode] Developer Mode is on. Registering AppxManifest.xml directly, without a certificate.' `
        '[モード] 開発者モードがオンです。証明書なしでAppxManifest.xmlを直接登録します。' `
        '[模式] 已开启开发人员模式。将直接注册 AppxManifest.xml，无需证书。') -ForegroundColor Cyan
    Remove-PreviousRegistration
    Add-AppxPackage -Register $ManifestPath -ExternalLocation $ExternalLocation
} else {
    $makeappx = Find-SdkTool 'makeappx.exe'
    $signtool = Find-SdkTool 'signtool.exe'
    if (-not $makeappx -or -not $signtool) {
        Write-Host ""
        Write-Host (Text '[안내] Windows 개발자 모드가 꺼져 있고, Windows SDK(makeappx/signtool)도 찾지 못했습니다.' `
            '[Info] Developer Mode is off, and the Windows SDK tools (makeappx, signtool) were not found.' `
            '[情報] 開発者モードがオフで、Windows SDKのツール(makeappx、signtool)も見つかりませんでした。' `
            '[提示] 开发人员模式已关闭，也找不到 Windows SDK 工具（makeappx、signtool）。') -ForegroundColor Yellow
        Write-Host (Text '가장 간단한 방법: Windows 설정 -> 시스템 -> 개발자용 -> "개발자 모드"를 켠 뒤 다시 실행해 주세요.' `
            'The easiest way: turn on "Developer Mode" in Settings -> System -> For developers, then run this again.' `
            '最も簡単な方法: 設定 -> システム -> 開発者向け で「開発者モード」をオンにしてから、もう一度実行してください。' `
            '最简单的方法：在 设置 -> 系统 -> 开发者选项 中开启“开发人员模式”，然后重新运行。') -ForegroundColor White
        exit 1
    }

    New-Item -ItemType Directory -Path $WorkDir -Force | Out-Null
    Write-Host (Text '[1/3] Sparse Package(.msix)를 생성합니다...' `
        '[1/3] Creating the sparse package (.msix)...' `
        '[1/3] スパース パッケージ(.msix)を作成しています...' `
        '[1/3] 正在创建稀疏包（.msix）...') -ForegroundColor Cyan
    & $makeappx pack /d $IdentityDir /p $MsixPath /nv /o | Out-Null
    if ($LASTEXITCODE -ne 0) {
        throw (Text 'makeappx.exe 실패 (종료 코드: {0})' `
            'makeappx.exe failed (exit code: {0})' `
            'makeappx.exeが失敗しました(終了コード: {0})' `
            'makeappx.exe 失败（退出代码：{0}）' $LASTEXITCODE)
    }

    $now = Get-Date
    $cert = Get-ChildItem 'Cert:\CurrentUser\My' -ErrorAction SilentlyContinue |
        Where-Object { $_.Subject -eq $Publisher -and $_.FriendlyName -eq $CertificateName -and $_.HasPrivateKey -and $_.NotAfter -gt $now.AddDays(30) } |
        Sort-Object NotAfter -Descending |
        Select-Object -First 1

    if (-not $cert) {
        Write-Host (Text '[2/3] 로컬 코드 서명 인증서({0})를 생성합니다...' `
            '[2/3] Creating a local code signing certificate ({0})...' `
            '[2/3] ローカルのコード署名証明書({0})を作成しています...' `
            '[2/3] 正在创建本地代码签名证书（{0}）...' $Publisher) -ForegroundColor Cyan
        $cert = New-SelfSignedCertificate `
            -Type Custom `
            -Subject $Publisher `
            -FriendlyName $CertificateName `
            -KeyUsage DigitalSignature `
            -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}') `
            -CertStoreLocation 'Cert:\CurrentUser\My' `
            -NotAfter $now.AddYears(5)
    }

    & $signtool sign /fd SHA256 /sha1 $cert.Thumbprint $MsixPath | Out-Null
    if ($LASTEXITCODE -ne 0) {
        throw (Text 'signtool.exe 서명 실패 (종료 코드: {0})' `
            'signtool.exe could not sign the package (exit code: {0})' `
            'signtool.exeで署名できませんでした(終了コード: {0})' `
            'signtool.exe 签名失败（退出代码：{0}）' $LASTEXITCODE)
    }

    $trusted = Get-ChildItem 'Cert:\LocalMachine\TrustedPeople' -ErrorAction SilentlyContinue |
        Where-Object { $_.Thumbprint -eq $cert.Thumbprint }

    if (-not $trusted) {
        if (-not $isAdmin) {
            Write-Host ""
            Write-Host (Text '[필요] Windows 개발자 모드가 꺼져 있어 서명된 패키지를 등록하려면 아래 둘 중 하나가 한 번 필요합니다:' `
                '[Action needed] Developer Mode is off. To register the signed package, do one of these once:' `
                '[要対応] 開発者モードがオフです。署名したパッケージを登録するには、次のどちらかを一度だけ行ってください:' `
                '[需要操作] 开发人员模式已关闭。若要注册已签名的包，请执行以下任一操作（只需一次）：') -ForegroundColor Yellow
            Write-Host (Text '  방법 A (권장 · 인증서 불필요): Windows 설정(ms-settings:developers)에서 "개발자 모드" 켜기 -> 다시 register-identity.cmd 실행' `
                '  Option A (recommended, no certificate): turn on "Developer Mode" in Settings (ms-settings:developers), then run register-identity.cmd again' `
                '  方法A(推奨、証明書は不要): 設定(ms-settings:developers)で「開発者モード」をオンにし、register-identity.cmdをもう一度実行' `
                '  方法 A（推荐，无需证书）：在设置（ms-settings:developers）中开启“开发人员模式”，然后再次运行 register-identity.cmd') -ForegroundColor White
            Write-Host (Text '  방법 B (개발자 모드 없이):     register-identity.cmd를 "관리자 권한으로 실행" (로컬 인증서 신뢰 후 자동 등록)' `
                '  Option B (without Developer Mode): choose "Run as administrator" for register-identity.cmd (it trusts the local certificate, then registers)' `
                '  方法B(開発者モードなし): register-identity.cmdを「管理者として実行」(ローカル証明書を信頼してから自動で登録)' `
                '  方法 B（不使用开发人员模式）：对 register-identity.cmd 选择“以管理员身份运行”（信任本地证书后自动注册）') -ForegroundColor White
            Write-Host ""
            Write-Host (Text '생성된 서명 패키지 위치: {0}' `
                'Signed package: {0}' `
                '署名したパッケージ: {0}' `
                '已签名的包：{0}' $MsixPath) -ForegroundColor DarkGray
            exit 2
        }
        Write-Host (Text '[3/3] 로컬 인증서를 신뢰된 사용자(LocalMachine\TrustedPeople)에 등록합니다...' `
            '[3/3] Adding the local certificate to Trusted People (LocalMachine\TrustedPeople)...' `
            '[3/3] ローカル証明書を「信頼されたユーザー」(LocalMachine\TrustedPeople)に追加しています...' `
            '[3/3] 正在将本地证书添加到“受信任人”（LocalMachine\TrustedPeople）...') -ForegroundColor Cyan
        $store = [System.Security.Cryptography.X509Certificates.X509Store]::new('TrustedPeople', 'LocalMachine')
        try {
            $store.Open('ReadWrite')
            $store.Add([System.Security.Cryptography.X509Certificates.X509Certificate2]::new($cert.RawData))
        } finally {
            $store.Close()
        }
    }

    Write-Host (Text '[등록] 서명된 Sparse Package를 등록합니다...' `
        '[Register] Registering the signed sparse package...' `
        '[登録] 署名したスパース パッケージを登録しています...' `
        '[注册] 正在注册已签名的稀疏包...') -ForegroundColor Cyan
    Remove-PreviousRegistration
    Add-AppxPackage -Path $MsixPath -ExternalLocation $ExternalLocation
}

$installed = Get-AppxPackage -Name $PackageName -ErrorAction SilentlyContinue
if (-not $installed) {
    throw (Text '패키지 등록 확인에 실패했습니다.' `
        'The package does not appear to be registered.' `
        'パッケージの登録を確認できませんでした。' `
        '无法确认包已注册。')
}

Write-Host ""
Write-Host (Text '[성공] 패키지 신원이 등록되었습니다!' `
    '[Success] The package identity is registered.' `
    '[成功] パッケージIDを登録しました。' `
    '[成功] 已注册包标识。') -ForegroundColor Green
Write-Host "  PackageFullName : $($installed.PackageFullName)" -ForegroundColor Gray
Write-Host "  ExternalLocation: $ExternalLocation" -ForegroundColor Gray
Write-Host ""
Write-Host (Text '이제 Windows 설정 -> 시스템 -> 알림에서:' `
    'Next, in Settings -> System -> Notifications:' `
    '次に、設定 -> システム -> 通知 で:' `
    '接下来，在 设置 -> 系统 -> 通知 中：') -ForegroundColor White
Write-Host (Text '  1) "방해 금지"를 켜거나, 원하는 앱의 "알림 배너 표시"만 끄고 "알림 센터에 알림 표시"는 켜 두세요.' `
    '  1) Turn on "Do not disturb". Or, for the apps you want, turn off only "Show notification banners" and leave "Show notifications in notification center" on.' `
    '  1) 「応答不可」をオンにするか、目的のアプリの「通知バナーを表示する」だけをオフにして、「通知センターに通知を表示する」はオンのままにしてください。' `
    '  1) 开启“请勿打扰”，或者仅关闭所需应用的“显示通知横幅”，并保持“在通知中心显示通知”开启。') -ForegroundColor White
Write-Host (Text '  2) 처음 한 번 Windows 알림 접근 허용 창이 뜨면 "예"를 누르세요.' `
    '  2) The first time, Windows may ask whether to let Mactatus access your notifications. Choose "Yes".' `
    '  2) 最初に一度だけ、通知へのアクセスを求める画面が表示されたら「はい」を押してください。' `
    '  2) 首次出现允许访问通知的窗口时，请选择“是”。') -ForegroundColor White
Write-Host (Text '  3) 아일랜드 알림 탭 상단에 "실시간" 표시가 보이면 우측 하단 배너 없이 즉시 수신 중입니다.' `
    '  3) When "Live" appears at the top of the Notifications tab in the island, notifications arrive right away, even without a banner in the corner of the screen.' `
    '  3) アイランドの「通知」タブの上部に「リアルタイム」と表示されていれば、画面右下のバナーがなくてもすぐに受信できます。' `
    '  3) 灵动岛“通知”标签页顶部显示“实时”时，即使屏幕右下角没有横幅，也能立即收到通知。') -ForegroundColor White

Restart-Mactatus
