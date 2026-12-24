# HyperTrigger 바로가기 만들기 (Windows) — 바탕화면과 시작 메뉴(Nexus 폴더).
#
#     powershell -ExecutionPolicy Bypass -File scripts\install_shortcuts.ps1            # release 빌드 후 바로가기
#     powershell -ExecutionPolicy Bypass -File scripts\install_shortcuts.ps1 -NoBuild   # 빌드 없이 바로가기만
#     powershell -ExecutionPolicy Bypass -File scripts\install_shortcuts.ps1 -Remove    # 바로가기 지우기
param(
    [switch]$NoBuild,
    [switch]$Remove
)
$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'target\release\hyper_trigger.exe'
$menu = Join-Path ([Environment]::GetFolderPath('Programs')) 'Nexus'
$dirs = @([Environment]::GetFolderPath('Desktop'), $menu)

if ($Remove) {
    foreach ($dir in $dirs) {
        $p = Join-Path $dir 'HyperTrigger.lnk'
        if (Test-Path $p) { Remove-Item $p; Write-Host "지움: $p" }
    }
    return
}

if (-not $NoBuild) {
    Push-Location $root
    try {
        cargo build --release -p hyper_trigger
        if ($LASTEXITCODE -ne 0) { throw 'release 빌드 실패' }
    } finally { Pop-Location }
}
if (-not (Test-Path $exe)) { throw "실행 파일이 없습니다: $exe (먼저 빌드하세요)" }

New-Item -ItemType Directory -Force $menu | Out-Null
$shell = New-Object -ComObject WScript.Shell
foreach ($dir in $dirs) {
    $p = Join-Path $dir 'HyperTrigger.lnk'
    $s = $shell.CreateShortcut($p)
    $s.TargetPath = $exe
    $s.WorkingDirectory = $root
    $s.IconLocation = "$exe,0"
    $s.Description = 'HyperTrigger — 프롬프트로 만드는 FPS 엔진'
    $s.Save()
    Write-Host "바로가기: $p"
}
