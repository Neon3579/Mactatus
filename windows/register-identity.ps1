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
            Write-Warning '실행 중인 Mactatus를 직접 종료한 뒤 다시 실행해 주세요.'
            return
        }
    }
    # explorer.exe를 통해 실행하면 관리자 권한 창에서 실행했더라도 일반 사용자(Medium IL)로 안전하게 재시작됩니다.
    Start-Process -FilePath "$env:SystemRoot\explorer.exe" -ArgumentList ('"' + $ExePath + '"')
    Write-Host "[완료] Mactatus를 다시 실행했습니다: $ExePath" -ForegroundColor Green
}

if ($Uninstall) {
    $existing = Get-AppxPackage -Name $PackageName -ErrorAction SilentlyContinue |
        Where-Object { $_.Publisher -eq $Publisher }
    if ($existing) {
        $existing | Remove-AppxPackage
        Write-Host "[완료] Sparse Package($PackageName)를 제거했습니다." -ForegroundColor Green
    } else {
        Write-Host "[안내] 등록된 $PackageName 패키지가 없습니다." -ForegroundColor Yellow
    }
    Remove-Item -LiteralPath $MsixPath -Force -ErrorAction SilentlyContinue
    # 같은 주체 이름으로 만든 다른 인증서는 보존한다.
    $owned = @(Get-ChildItem 'Cert:\CurrentUser\My' -ErrorAction SilentlyContinue |
        Where-Object { $_.Subject -eq $Publisher -and $_.FriendlyName -eq $CertificateName })
    foreach ($cert in $owned) {
        $trustPath = "Cert:\LocalMachine\TrustedPeople\$($cert.Thumbprint)"
        if (Test-Path -LiteralPath $trustPath) {
            if (-not (Test-IsAdmin)) {
                Write-Warning '인증서까지 제거하려면 관리자 권한으로 -Uninstall을 다시 실행해 주세요.'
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
    throw "AppxManifest.xml을 찾을 수 없습니다: $ManifestPath"
}
if (-not (Test-Path -LiteralPath $ExePath)) {
    throw "Mactatus.exe를 찾을 수 없습니다: $ExePath (배포 ZIP 전체를 풀거나 windows\build.cmd를 실행해 주세요.)"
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
    Write-Host "[모드] Windows 개발자 모드 감지 — 인증서 없이 AppxManifest.xml로 직접 등록합니다." -ForegroundColor Cyan
    Remove-PreviousRegistration
    Add-AppxPackage -Register $ManifestPath -ExternalLocation $ExternalLocation
} else {
    $makeappx = Find-SdkTool 'makeappx.exe'
    $signtool = Find-SdkTool 'signtool.exe'
    if (-not $makeappx -or -not $signtool) {
        Write-Host ""
        Write-Host "[안내] Windows 개발자 모드가 꺼져 있고, Windows SDK(makeappx/signtool)도 찾지 못했습니다." -ForegroundColor Yellow
        Write-Host "가장 간단한 방법: Windows 설정 -> 시스템 -> 개발자용 -> '개발자 모드'를 켠 뒤 다시 실행해 주세요." -ForegroundColor White
        exit 1
    }

    New-Item -ItemType Directory -Path $WorkDir -Force | Out-Null
    Write-Host "[1/3] Sparse Package(.msix)를 생성합니다..." -ForegroundColor Cyan
    & $makeappx pack /d $IdentityDir /p $MsixPath /nv /o | Out-Null
    if ($LASTEXITCODE -ne 0) {
        throw "makeappx.exe 실패 (종료 코드: $LASTEXITCODE)"
    }

    $now = Get-Date
    $cert = Get-ChildItem 'Cert:\CurrentUser\My' -ErrorAction SilentlyContinue |
        Where-Object { $_.Subject -eq $Publisher -and $_.FriendlyName -eq $CertificateName -and $_.HasPrivateKey -and $_.NotAfter -gt $now.AddDays(30) } |
        Sort-Object NotAfter -Descending |
        Select-Object -First 1

    if (-not $cert) {
        Write-Host "[2/3] 로컬 코드 서명 인증서($Publisher)를 생성합니다..." -ForegroundColor Cyan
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
        throw "signtool.exe 서명 실패 (종료 코드: $LASTEXITCODE)"
    }

    $trusted = Get-ChildItem 'Cert:\LocalMachine\TrustedPeople' -ErrorAction SilentlyContinue |
        Where-Object { $_.Thumbprint -eq $cert.Thumbprint }

    if (-not $trusted) {
        if (-not $isAdmin) {
            Write-Host ""
            Write-Host "[필요] Windows 개발자 모드가 꺼져 있어 서명된 패키지를 등록하려면 아래 둘 중 하나가 한 번 필요합니다:" -ForegroundColor Yellow
            Write-Host "  방법 A (권장 · 인증서 불필요): Windows 설정(ms-settings:developers)에서 '개발자 모드' 켜기 -> 다시 register-identity.cmd 실행" -ForegroundColor White
            Write-Host "  방법 B (개발자 모드 없이):     register-identity.cmd를 '관리자 권한으로 실행' (로컬 인증서 신뢰 후 자동 등록)" -ForegroundColor White
            Write-Host ""
            Write-Host "생성된 서명 패키지 위치: $MsixPath" -ForegroundColor DarkGray
            exit 2
        }
        Write-Host "[3/3] 로컬 인증서를 신뢰된 사용자(LocalMachine\TrustedPeople)에 등록합니다..." -ForegroundColor Cyan
        $store = [System.Security.Cryptography.X509Certificates.X509Store]::new('TrustedPeople', 'LocalMachine')
        try {
            $store.Open('ReadWrite')
            $store.Add([System.Security.Cryptography.X509Certificates.X509Certificate2]::new($cert.RawData))
        } finally {
            $store.Close()
        }
    }

    Write-Host "[등록] 서명된 Sparse Package를 등록합니다..." -ForegroundColor Cyan
    Remove-PreviousRegistration
    Add-AppxPackage -Path $MsixPath -ExternalLocation $ExternalLocation
}

$installed = Get-AppxPackage -Name $PackageName -ErrorAction SilentlyContinue
if (-not $installed) {
    throw "패키지 등록 확인에 실패했습니다."
}

Write-Host ""
Write-Host "[성공] 패키지 신원이 등록되었습니다!" -ForegroundColor Green
Write-Host "  PackageFullName : $($installed.PackageFullName)" -ForegroundColor Gray
Write-Host "  ExternalLocation: $ExternalLocation" -ForegroundColor Gray
Write-Host ""
Write-Host "이제 Windows 설정 -> 시스템 -> 알림에서:" -ForegroundColor White
Write-Host "  1) '방해 금지'를 켜거나, 원하는 앱의 '알림 배너 표시'만 끄고 '알림 센터에 알림 표시'는 켜 두세요." -ForegroundColor White
Write-Host "  2) 처음 한 번 Windows 알림 접근 허용 창이 뜨면 '예'를 누르세요." -ForegroundColor White
Write-Host "  3) 아일랜드 알림 탭 상단에 '실시간' 표시가 보이면 우측 하단 배너 없이 즉시 수신 중입니다." -ForegroundColor White

Restart-Mactatus
