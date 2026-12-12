param([switch]$Release)

$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
$previousChannel = [Environment]::GetEnvironmentVariable('GPC_BUILD_CHANNEL', 'Process')
$previousNumber = [Environment]::GetEnvironmentVariable('GPC_BUILD_NUMBER', 'Process')
try {
    if ($Release) {
        $env:GPC_BUILD_CHANNEL = 'release'
        $outputDirectory = Join-Path $PSScriptRoot 'dist/release'
        $outputName = 'GimpPaletteConverter.exe'
        $cliName = 'GimpPaletteConverter-cli.exe'
    } else {
        $buildDirectory = Join-Path $PSScriptRoot '.build'
        New-Item -ItemType Directory -Force -Path $buildDirectory | Out-Null
        $counterPath = Join-Path $buildDirectory 'dev-counter.txt'
        $number = if (Test-Path -LiteralPath $counterPath) { [long](Get-Content -LiteralPath $counterPath -Raw) + 1 } else { 1 }
        [IO.File]::WriteAllText($counterPath, $number.ToString())
        $env:GPC_BUILD_CHANNEL = 'dev'
        $env:GPC_BUILD_NUMBER = $number.ToString()
        $outputDirectory = Join-Path $PSScriptRoot 'dist/dev'
        $outputName = "GimpPaletteConverter-dev.$number.exe"
        $cliName = "GimpPaletteConverter-cli-dev.$number.exe"
    }
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw 'Rust build failed.' }
    New-Item -ItemType Directory -Force -Path $outputDirectory | Out-Null
    $outputPath = Join-Path $outputDirectory $outputName
    Copy-Item -LiteralPath 'target/release/GimpPaletteConverter.exe' -Destination $outputPath
    Copy-Item -LiteralPath 'target/release/GimpPaletteConverter-cli.exe' -Destination (Join-Path $outputDirectory $cliName)
    Get-Item -LiteralPath $outputPath | Select-Object FullName, @{Name='Version'; Expression={$_.VersionInfo.ProductVersion}}
} finally {
    [Environment]::SetEnvironmentVariable('GPC_BUILD_CHANNEL', $previousChannel, 'Process')
    [Environment]::SetEnvironmentVariable('GPC_BUILD_NUMBER', $previousNumber, 'Process')
    Pop-Location
}
