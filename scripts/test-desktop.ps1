param(
    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]] $TestArgs
)

$ErrorActionPreference = "Stop"
$root = Join-Path $PSScriptRoot ".."
Push-Location $root
try {
    $openssl = Join-Path $env:USERPROFILE "scoop\apps\openssl-lts\current"
    if (Test-Path $openssl) {
        $env:OPENSSL_LIB_DIR = Join-Path $openssl "lib\VC\x64\MD"
        $env:OPENSSL_INCLUDE_DIR = Join-Path $openssl "include"
        $env:PATH = (Join-Path $openssl "bin") + ";$env:PATH"
    }

    cargo test -p horus-desktop --lib --no-run
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    $exe = Get-ChildItem "target\debug\build\horus-desktop" -Recurse -Filter "horus_desktop_lib-*.exe" |
        Sort-Object LastWriteTime -Descending |
        Select-Object -First 1
    if (-not $exe) { throw "desktop test executable not found" }
    $manifest = Join-Path $exe.Directory.FullName "test.manifest"
    if (-not (Test-Path $manifest)) { throw "test.manifest not found next to $($exe.FullName)" }

    $mt = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin" -Recurse -Filter "mt.exe" |
        Where-Object { $_.FullName -match "\\x64\\mt\.exe$" } |
        Sort-Object FullName -Descending |
        Select-Object -First 1
    if (-not $mt) { throw "mt.exe not found; install the Windows SDK" }

    & $mt.FullName -manifest $manifest -outputresource:"$($exe.FullName);#1" | Out-Null
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    & $exe.FullName @TestArgs
    exit $LASTEXITCODE
}
finally {
    Pop-Location
}
