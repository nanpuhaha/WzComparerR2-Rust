<#
.SYNOPSIS
    Build the BC7 reference CLI used to generate tests\data\bc7_vectors.rs.

.DESCRIPTION
    bcdec.h is the BC7 reference decoder (Sergii Kudlai, dual MIT / Unlicense).
    It is a single header, so this only needs MSVC and the Windows SDK.

    After running this:
        python tests\gen_bc7_vectors.py tests\data\bc7_vectors.rs

    The generated vectors are committed, so a plain `cargo test` needs none of
    this and no C toolchain.
#>

[CmdletBinding()]
param(
    # Overrides for the auto-detection, mostly useful on an unusual layout.
    [string]$MsvcTools,
    [string]$WindowsSdkInclude
)

$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path

function Find-Msvc {
    $roots = @(
        "${env:ProgramFiles}\Microsoft Visual Studio",
        "${env:ProgramFiles(x86)}\Microsoft Visual Studio"
    ) | Where-Object { $_ -and (Test-Path $_) }

    foreach ($root in $roots) {
        $cl = Get-ChildItem -Path $root -Recurse -Filter cl.exe -ErrorAction SilentlyContinue |
            Where-Object { $_.DirectoryName -match 'bin\\Hostx64\\x64$' } |
            Select-Object -First 1
        if ($cl) { return $cl.DirectoryName }
    }
    return $null
}

function Find-SdkInclude {
    $base = "${env:ProgramFiles(x86)}\Windows Kits\10\Include"
    if (-not (Test-Path $base)) { return $null }
    # Newest SDK last in sort order.
    $dir = Get-ChildItem -Path $base -Directory |
        Where-Object { Test-Path (Join-Path $_.FullName 'ucrt') } |
        Sort-Object Name -Descending |
        Select-Object -First 1
    if ($dir) { return $dir.FullName }
    return $null
}

if (-not $MsvcTools) { $MsvcTools = Find-Msvc }
if (-not $WindowsSdkInclude) { $WindowsSdkInclude = Find-SdkInclude }

if (-not $MsvcTools) {
    throw 'Could not find cl.exe. Pass -MsvcTools <dir containing cl.exe>.'
}
if (-not $WindowsSdkInclude) {
    throw 'Could not find the Windows SDK. Pass -WindowsSdkInclude <dir>.'
}

$cl = Join-Path $MsvcTools 'cl.exe'
# ...\VC\Tools\MSVC\<ver>\bin\Hostx64\x64 -> three levels up is the version root.
$vcRoot = Split-Path -Parent (Split-Path -Parent (Split-Path -Parent $MsvcTools))
$msvcInclude = Join-Path $vcRoot 'include'
$msvcLib = Join-Path $vcRoot 'lib\x64'

$sdkRoot = Split-Path -Parent $WindowsSdkInclude
$sdkVersion = Split-Path -Leaf $WindowsSdkInclude
$sdkLib = Join-Path (Split-Path -Parent $sdkRoot) "Lib\$sdkVersion"

foreach ($dir in @($cl, $msvcInclude, $msvcLib, (Join-Path $WindowsSdkInclude 'ucrt'))) {
    if (-not (Test-Path $dir)) { throw "Path not found: $dir" }
}

Write-Host "MSVC:  $vcRoot"
Write-Host "SDK:   $sdkVersion"

$args = @(
    '/nologo', '/O2',
    "/I$here",
    "/I$msvcInclude",
    "/I$(Join-Path $WindowsSdkInclude 'ucrt')",
    "/I$(Join-Path $WindowsSdkInclude 'shared')",
    "/I$(Join-Path $WindowsSdkInclude 'um')",
    "/I$(Join-Path $WindowsSdkInclude 'winrt')",
    (Join-Path $here 'bc7_ref.c'),
    "/Fe:$here\bc7_ref.exe",
    '/link',
    "/LIBPATH:$msvcLib",
    "/LIBPATH:$(Join-Path $sdkLib 'ucrt\x64')",
    "/LIBPATH:$(Join-Path $sdkLib 'um\x64')"
)

& $cl @args
if ($LASTEXITCODE -ne 0) { throw "cl.exe failed with exit code $LASTEXITCODE" }

Write-Host "Built $here\bc7_ref.exe" -ForegroundColor Green