param([switch]$Release, [switch]$IncludeSource, [switch]$Installer, [string]$InnoSetupCompiler)

$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
$previousChannel = [Environment]::GetEnvironmentVariable('GPC_BUILD_CHANNEL', 'Process')
$previousNumber = [Environment]::GetEnvironmentVariable('GPC_BUILD_NUMBER', 'Process')
try {
    $packageVersion = [regex]::Match((Get-Content -LiteralPath 'Cargo.toml' -Raw), '(?m)^version\s*=\s*"([^"]+)"').Groups[1].Value
    if (-not $packageVersion) { throw 'Package version was not found in Cargo.toml.' }
    if ($Installer) {
        $InnoSetupCompiler = & "$PSScriptRoot/installer/build-installer.ps1" -CheckOnly -CompilerPath $InnoSetupCompiler
    }
    if ($IncludeSource) {
        $tarCommand = (Get-Command tar -CommandType Application -ErrorAction Stop).Source
    }
    if ($Release) {
        $env:GPC_BUILD_CHANNEL = 'release'
        $outputDirectory = Join-Path $PSScriptRoot 'dist/release/windows'
        $outputName = 'GimpPaletteConverter.exe'
        $cliName = 'GimpPaletteConverter-cli.exe'
        $buildVersion = $packageVersion
    } else {
        $buildDirectory = Join-Path $PSScriptRoot '.build/dev-counters'
        New-Item -ItemType Directory -Force -Path $buildDirectory | Out-Null
        $counterPath = Join-Path $buildDirectory "$packageVersion.txt"
        [long]$lastNumber = 0
        if (Test-Path -LiteralPath $counterPath) {
            $storedNumber = (Get-Content -LiteralPath $counterPath -Raw).Trim()
            if ($storedNumber -notmatch '^\d+$' -or -not [long]::TryParse($storedNumber, [ref]$lastNumber)) {
                throw 'Invalid development build counter.'
            }
        }
        $escapedVersion = [regex]::Escape($packageVersion)
        $devDirectory = Join-Path $PSScriptRoot 'dist/dev'
        if (Test-Path -LiteralPath $devDirectory) {
            foreach ($entry in Get-ChildItem -LiteralPath $devDirectory) {
                if ($entry.Name -match "^(?:GimpPaletteConverter(?:-cli)?-v)?$escapedVersion-dev\.(\d+)(?:\.exe)?$") {
                    $lastNumber = [math]::Max($lastNumber, [long]$Matches[1])
                }
            }
        }
        $number = $lastNumber + 1
        [IO.File]::WriteAllText($counterPath, $number.ToString())
        $env:GPC_BUILD_CHANNEL = 'dev'
        $env:GPC_BUILD_NUMBER = $number.ToString()
        $outputDirectory = Join-Path $devDirectory "$packageVersion-dev.$number/windows"
        $outputName = "GimpPaletteConverter-v$packageVersion-dev.$number.exe"
        $cliName = "GimpPaletteConverter-cli-v$packageVersion-dev.$number.exe"
        $buildVersion = "$packageVersion-dev.$number"
    }
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw 'Rust build failed.' }
    New-Item -ItemType Directory -Force -Path $outputDirectory | Out-Null
    $outputPath = Join-Path $outputDirectory $outputName
    Copy-Item -LiteralPath 'target/release/GimpPaletteConverter.exe' -Destination $outputPath
    Copy-Item -LiteralPath 'target/release/GimpPaletteConverter-cli.exe' -Destination (Join-Path $outputDirectory $cliName)
    if ($Installer) {
        & "$PSScriptRoot/installer/build-installer.ps1" -BinaryDirectory $outputDirectory -BuildVersion $buildVersion -GuiName $outputName -CliName $cliName -CompilerPath $InnoSetupCompiler
    }
    if ($IncludeSource) {
        $sourceArchive = Join-Path $outputDirectory "GimpPaletteConverter-v$buildVersion-source.tar.gz"
        $temporaryArchive = Join-Path $outputDirectory ('.source-' + [guid]::NewGuid().ToString('N') + '.tmp')
        $exclusions = @('.git', 'target', 'dist', 'archive', '.build', '__pycache__', '*.pdb', '*.tmp', '.DS_Store', 'Thumbs.db')
        $tarArguments = @('-czf', $temporaryArchive, '-C', $PSScriptRoot)
        $tarArguments += $exclusions | ForEach-Object { "--exclude=$_" }
        $tarArguments += '.'
        try {
            & $tarCommand @tarArguments
            if ($LASTEXITCODE -ne 0) { throw 'Source archive creation failed.' }
            Move-Item -LiteralPath $temporaryArchive -Destination $sourceArchive -Force -ErrorAction Stop
            Write-Output "Source archive: $sourceArchive"
        } finally {
            if (Test-Path -LiteralPath $temporaryArchive) {
                Remove-Item -LiteralPath $temporaryArchive -ErrorAction Stop
            }
        }
    }
    Get-Item -LiteralPath $outputPath | Select-Object FullName, @{Name='Version'; Expression={$_.VersionInfo.ProductVersion}}
} finally {
    [Environment]::SetEnvironmentVariable('GPC_BUILD_CHANNEL', $previousChannel, 'Process')
    [Environment]::SetEnvironmentVariable('GPC_BUILD_NUMBER', $previousNumber, 'Process')
    Pop-Location
}
