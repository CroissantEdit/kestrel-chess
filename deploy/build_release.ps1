param(
    [string]$EngineDir = (Join-Path $PSScriptRoot '..\engine')
)

$ErrorActionPreference = 'Stop'
$EngineDir = (Resolve-Path -LiteralPath $EngineDir).Path
$BinDir = Join-Path $PSScriptRoot 'bin'
New-Item -ItemType Directory -Force -Path $BinDir | Out-Null

$variants = @(
    @{ Name = 'native'; Cpu = 'native' },
    @{ Name = 'x86-64-v3'; Cpu = 'x86-64-v3' },
    @{ Name = 'x86-64-v4'; Cpu = 'x86-64-v4' }
)

$counts = @()
try {
    foreach ($variant in $variants) {
        $targetDir = Join-Path $PSScriptRoot (".build\" + $variant.Name)
        Write-Host "Building Kestrel ($($variant.Name), target-cpu=$($variant.Cpu))..."
        $env:RUSTFLAGS = "-C target-cpu=$($variant.Cpu)"
        Push-Location $EngineDir
        try {
        & cargo build --release --target-dir $targetDir
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed for $($variant.Name) (exit $LASTEXITCODE)" }
        }
        finally {
            Pop-Location
        }

        $builtExe = Join-Path $targetDir 'release\kestrel.exe'
        if (-not (Test-Path -LiteralPath $builtExe)) { throw "Build output not found: $builtExe" }
        $outputExe = Join-Path $BinDir ("kestrel-" + $variant.Name + '.exe')
        Copy-Item -LiteralPath $builtExe -Destination $outputExe -Force

        Write-Host "Running bench for $($variant.Name)..."
        $benchOutput = & $outputExe bench 10 2>&1
        if ($LASTEXITCODE -ne 0) { throw "bench failed for $($variant.Name) (exit $LASTEXITCODE): $benchOutput" }
        $benchLine = $benchOutput | Where-Object { $_ -match '^\s*\d+\s+nodes\s+\d+\s+nps\s*$' } | Select-Object -Last 1
        if (-not $benchLine) { throw "Could not parse final bench node count for $($variant.Name): $benchOutput" }
        $nodeCount = [long]([regex]::Match($benchLine, '(\d+)\s+nodes').Groups[1].Value)
        $counts += [pscustomobject]@{ Variant = $variant.Name; Nodes = $nodeCount; File = $outputExe }
        Write-Host ("{0}: {1} nodes ({2})" -f $variant.Name, $nodeCount, $outputExe)
    }
}
finally {
    Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
}

if (($counts.Nodes | Select-Object -Unique).Count -ne 1) {
    $summary = ($counts | ForEach-Object { "$($_.Variant)=$($_.Nodes)" }) -join ', '
    throw "Bench node counts differ across variants: $summary"
}

Write-Host "All variants produced the same bench count: $($counts[0].Nodes) nodes."
