param(
    [Parameter(Mandatory)][string]$DataRoot,
    [Parameter(Mandatory)][string]$SeotbeoDir,
    [Parameter(Mandatory)][string]$KagamiaDir,
    [Parameter(Mandatory)][string]$WzExe,
    [Parameter(Mandatory)][string]$MsInventoryExe,
    [string]$WzFixture = 'String/String_000.wz',
    [string]$MsFixture = 'Packs/Mob_00000.ms',
    [string]$BaselineReport
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$project = Join-Path $repo 'tools/release-parity/Wcr2ReleaseProbe.csproj'
$run = Join-Path $repo ('target/verify/' + [guid]::NewGuid().ToString('N'))
$wz = (Resolve-Path -LiteralPath $WzExe).Path
$msInventory = (Resolve-Path -LiteralPath $MsInventoryExe).Path
$releases = [ordered]@{ seotbeo = $SeotbeoDir; kagamia = $KagamiaDir }
$releaseHashes = [ordered]@{}
foreach ($release in $releases.GetEnumerator()) {
    $application = Join-Path $release.Value 'WzComparerR2.dll'
    $library = Join-Path $release.Value 'Lib/WzComparerR2.WzLib.dll'
    if (-not (Test-Path -LiteralPath $library -PathType Leaf)) {
        $library = Join-Path $release.Value 'WzComparerR2.WzLib.dll'
    }
    $releaseHashes[$release.Key] = [ordered]@{
        application = (Get-FileHash -LiteralPath $application).Hash
        library = (Get-FileHash -LiteralPath $library).Hash
    }
}

$fixtures = [ordered]@{ wz = $WzFixture; ms = $MsFixture }
foreach ($kind in @('wz', 'ms')) {
    $path = $fixtures[$kind]
    if (-not [IO.Path]::IsPathRooted($path)) { $path = Join-Path $DataRoot $path }
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        throw "Required parity fixture missing: $path"
    }
    $fixtures[$kind] = (Resolve-Path -LiteralPath $path).Path
}

New-Item -ItemType Directory -Path $run | Out-Null
Write-Host "Evidence directory: $run"
dotnet build $project -c Release --nologo
if ($LASTEXITCODE -ne 0) { throw 'Release probe build failed' }
$probe = Join-Path $repo 'tools/release-parity/bin/Release/net8.0-windows/Wcr2ReleaseProbe.dll'

function Get-Inventory {
    param([string[]]$Names)
    if ($Names.Count -eq 0) { throw 'Inventory is empty' }
    [Array]::Sort($Names, [StringComparer]::Ordinal)
    $bytes = New-Object IO.MemoryStream
    $writer = [IO.BinaryWriter]::new($bytes)
    $sha = [Security.Cryptography.SHA256]::Create()
    try {
        foreach ($name in $Names) { $writer.Write($name) }
        $writer.Flush()
        $bytes.Position = 0
        $hash = [BitConverter]::ToString($sha.ComputeHash($bytes)).Replace('-', '')
        return [ordered]@{ count = $Names.Count; hash = $hash }
    } finally {
        $sha.Dispose()
        $writer.Dispose()
        $bytes.Dispose()
    }
}

function Invoke-RustInventory {
    param([string]$Kind, [string]$Archive, [string]$EvidencePrefix)
    $stderr = "$EvidencePrefix.stderr"
    # Windows PowerShell can treat redirected native stderr as an error record.
    $ErrorActionPreference = 'Continue'
    if ($Kind -eq 'ms') {
        $output = & $msInventory $Archive 2> $stderr
    } else {
        $output = & $wz tree $Archive --json 2> $stderr
    }
    $exitCode = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    $output | Set-Content -LiteralPath "$EvidencePrefix.json" -Encoding UTF8
    if ($exitCode -ne 0) {
        return [ordered]@{ exitCode = $exitCode; diagnostic = [IO.File]::ReadAllText($stderr) }
    }
    $value = ConvertFrom-Json -InputObject ($output -join "`n")
    if ($Kind -eq 'wz') {
        if ($null -eq $value.root) { throw "Rust tree output has no root: $Archive" }
        $value = @($value.root | ForEach-Object { $_.name })
    }
    return [ordered]@{ exitCode = 0; inventory = (Get-Inventory ([string[]]$value)) }
}

$matches = $true
$report = [ordered]@{
    wzBinary = (Get-FileHash -LiteralPath $wz).Hash
    msInventoryBinary = (Get-FileHash -LiteralPath $msInventory).Hash
    releases = $releaseHashes
    fixtures = [ordered]@{}
}
foreach ($kind in $fixtures.Keys) {
    $archive = $fixtures[$kind]
    $rust = Invoke-RustInventory $kind $archive (Join-Path $run "$kind.rust")
    $result = [ordered]@{
        inputPath = $archive
        inputHash = (Get-FileHash -LiteralPath $archive).Hash
        rust = $rust
    }
    foreach ($release in $releases.GetEnumerator()) {
        $prefix = "$kind.$($release.Key)"
        $ErrorActionPreference = 'Continue'
        $probeOutput = & dotnet $probe $release.Value $archive 2> (Join-Path $run "$prefix.stderr")
        $probeExit = $LASTEXITCODE
        $ErrorActionPreference = 'Stop'
        if ($probeExit -ne 0) { throw "Release probe failed: $prefix" }
        $probeOutput | Set-Content -LiteralPath (Join-Path $run "$prefix.json") -Encoding UTF8
        $inventory = Get-Inventory ([string[]](ConvertFrom-Json -InputObject ($probeOutput -join "`n")))
        $equal = $rust.exitCode -eq 0 -and $rust.inventory.hash -eq $inventory.hash
        $result[$release.Key] = [ordered]@{ matches = $equal; inventory = $inventory }
        if ($equal) {
            Write-Host "PASS $kind $($release.Key) ($($inventory.count) entries)"
        } else {
            $matches = $false
            Write-Host "DIFFERENCE $kind $($release.Key) (Rust exit $($rust.exitCode), release $($inventory.count) entries)"
        }
    }
    $report.fixtures[$kind] = $result
}

$report | ConvertTo-Json -Depth 10 | Set-Content -LiteralPath (Join-Path $run 'comparison.json') -Encoding UTF8

if ($BaselineReport) {
    $baseline = Get-Content -LiteralPath $BaselineReport -Raw | ConvertFrom-Json
    foreach ($release in $releases.Keys) {
        foreach ($binary in $releaseHashes[$release].Keys) {
            if ($baseline.releases.$release.$binary -ne $report.releases[$release][$binary]) {
                throw "Baseline release binary changed: $release $binary"
            }
        }
    }
    foreach ($kind in $fixtures.Keys) {
        $previous = $baseline.fixtures.$kind
        $current = $report.fixtures[$kind]
        if ($previous.inputHash -ne $current.inputHash) {
            throw "Baseline fixture changed: $kind"
        }
        foreach ($release in $releases.Keys) {
            if ($previous.$release.inventory.hash -ne $current[$release].inventory.hash) {
                throw "Release inventory changed since baseline: $kind $release"
            }
        }
        if ($previous.rust.exitCode -ne $current.rust.exitCode -or
            $previous.rust.diagnostic -cne $current.rust.diagnostic -or
            $previous.rust.inventory.hash -ne $current.rust.inventory.hash) {
            throw "Rust result changed since baseline: $kind"
        }
    }
    Write-Host 'PASS Rust results match the baseline for both fixtures'
    exit 0
}
if (-not $matches) { exit 1 }
