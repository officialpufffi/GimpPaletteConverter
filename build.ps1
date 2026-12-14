param([switch]$Release, [switch]$IncludeSource, [switch]$Installer, [string]$InnoSetupCompiler, [ValidateRange(1, 2147483647)][int]$DevBuildNumber)

function Assert-BuildPath([string]$Path) {
    $projectRoot = [IO.Path]::GetFullPath($PSScriptRoot).TrimEnd('\', '/')
    $absolutePath = [IO.Path]::GetFullPath($Path)
    if (-not $absolutePath.StartsWith($projectRoot + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) { throw "Build path is outside the project: $absolutePath" }
    $currentPath = $absolutePath
    while ($currentPath -ne $projectRoot) {
        if (Test-Path -LiteralPath $currentPath) {
            if ((Get-Item -LiteralPath $currentPath -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Build path must not use a symbolic link or junction: $currentPath" }
        }
        $currentPath = [IO.Path]::GetDirectoryName($currentPath)
    }
}

function Archive-DevBuilds([string]$DevDirectory, [string]$Version) {
    Assert-BuildPath $DevDirectory
    $archiveDirectory = Join-Path $DevDirectory 'archive'
    Assert-BuildPath $archiveDirectory
    $moves = @()
    foreach ($entry in Get-ChildItem -LiteralPath $DevDirectory -Directory) {
        if ($entry.Name -notmatch '^(\d+\.\d+\.\d+)-dev\.([1-9]\d*)$') { continue }
        $entryVersion = $Matches[1]
        if ($entryVersion -eq $Version) { continue }
        $destination = Join-Path (Join-Path $archiveDirectory $entryVersion) $entry.Name
        Assert-BuildPath $entry.FullName
        Assert-BuildPath $destination
        if (Test-Path -LiteralPath $destination) { throw "Archive destination already exists; nothing was overwritten: $destination" }
        $moves += [pscustomobject]@{Source=$entry.FullName; Destination=$destination}
    }
    foreach ($move in $moves) {
        Assert-BuildPath $move.Source
        Assert-BuildPath $move.Destination
        New-Item -ItemType Directory -Force -Path ([IO.Path]::GetDirectoryName($move.Destination)) | Out-Null
        [IO.Directory]::Move($move.Source, $move.Destination)
        Write-Output "Archived: $($move.Destination)"
    }
}

function Publish-Release([string]$StagingDirectory) {
    $currentDirectory = Join-Path $PSScriptRoot 'dist/release/windows'
    Assert-BuildPath $StagingDirectory
    Assert-BuildPath $currentDirectory
    $destination = $null
    if (Test-Path -LiteralPath $currentDirectory) {
        $previousVersion = ''
        $versionFile = Join-Path $currentDirectory 'build-version.txt'
        if (Test-Path -LiteralPath $versionFile) { $previousVersion = (Get-Content -LiteralPath $versionFile -Raw).Trim() }
        if (-not $previousVersion) {
            foreach ($entry in Get-ChildItem -LiteralPath $currentDirectory) {
                if ($entry.Name -match '^GimpPaletteConverter-v(\d+\.\d+\.\d+)-') { $previousVersion = $Matches[1]; break }
            }
        }
        if (-not $previousVersion) {
            $binary = Join-Path $currentDirectory 'GimpPaletteConverter.exe'
            if (Test-Path -LiteralPath $binary) { $previousVersion = (Get-Item -LiteralPath $binary).VersionInfo.ProductVersion }
        }
        if ($previousVersion -notmatch '^\d+\.\d+\.\d+$') { $previousVersion = 'unversioned-' + (Get-Date -Format 'yyyyMMdd-HHmmss') }
        $archiveRoot = Join-Path $PSScriptRoot "dist/release/archive/$previousVersion"
        $destination = Join-Path $archiveRoot 'windows'
        $number = 2
        while (Test-Path -LiteralPath $destination) { $destination = Join-Path $archiveRoot "windows-$number"; $number++ }
        Assert-BuildPath $destination
        New-Item -ItemType Directory -Force -Path $archiveRoot | Out-Null
        [IO.Directory]::Move($currentDirectory, $destination)
    }
    try {
        New-Item -ItemType Directory -Force -Path (Split-Path $currentDirectory) | Out-Null
        [IO.Directory]::Move($StagingDirectory, $currentDirectory)
    } catch {
        if ($destination -and -not (Test-Path -LiteralPath $currentDirectory)) { [IO.Directory]::Move($destination, $currentDirectory) }
        throw
    }
    if ($destination) { Write-Output "Archived: $destination" }
}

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
        $outputDirectory = Join-Path $PSScriptRoot ('.build/release-output/windows-' + [guid]::NewGuid().ToString('N'))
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
        foreach ($scanDirectory in @($devDirectory, (Join-Path $devDirectory "archive/$packageVersion"))) {
            Assert-BuildPath $scanDirectory
            if (-not (Test-Path -LiteralPath $scanDirectory)) { continue }
            foreach ($entry in Get-ChildItem -LiteralPath $scanDirectory) {
                if ($entry.Name -match "^(?:GimpPaletteConverter(?:-cli)?-v)?$escapedVersion-dev\.(\d+)(?:\.exe)?$") {
                    $lastNumber = [math]::Max($lastNumber, [long]$Matches[1])
                }
            }
        }
        $number = if ($DevBuildNumber) { $DevBuildNumber } else { $lastNumber + 1 }
        if (-not $DevBuildNumber) { [IO.File]::WriteAllText($counterPath, $number.ToString()) }
        $env:GPC_BUILD_CHANNEL = 'dev'
        $env:GPC_BUILD_NUMBER = $number.ToString()
        $outputDirectory = Join-Path $devDirectory "$packageVersion-dev.$number/windows"
        if ($DevBuildNumber -and (Test-Path -LiteralPath $outputDirectory)) { throw "Development output already exists: $outputDirectory" }
        $outputName = "GimpPaletteConverter-v$packageVersion-dev.$number.exe"
        $cliName = "GimpPaletteConverter-cli-v$packageVersion-dev.$number.exe"
        $buildVersion = "$packageVersion-dev.$number"
    }
    $previousErrorPreference = $ErrorActionPreference
    try {
        $ErrorActionPreference = 'Continue'
        cargo build --release --locked 2>&1 | ForEach-Object {
            $message = if ($_ -is [Management.Automation.ErrorRecord]) { $_.Exception.Message } else { $_.ToString() }
            if (-not [string]::IsNullOrWhiteSpace($message)) { $message }
        }
    } finally {
        $ErrorActionPreference = $previousErrorPreference
    }
    if ($LASTEXITCODE -ne 0) { throw 'Rust build failed.' }
    Assert-BuildPath $outputDirectory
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
        $exclusions = @('.git', 'target', 'dist', 'archive', '.build', '__pycache__', 'ROADMAP.md', 'build-local.ps1', '*.local.ps1', '*.pdb', '*.tmp', '.DS_Store', 'Thumbs.db')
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
    if ($Release) {
        Set-Content -LiteralPath (Join-Path $outputDirectory 'build-version.txt') -Value $packageVersion
        Publish-Release $outputDirectory
        $outputPath = Join-Path $PSScriptRoot "dist/release/windows/$outputName"
        Write-Output "Release: $(Split-Path $outputPath)"
    } else { Archive-DevBuilds $devDirectory $packageVersion }
    Get-Item -LiteralPath $outputPath | Select-Object FullName, @{Name='Version'; Expression={$_.VersionInfo.ProductVersion}}
} finally {
    [Environment]::SetEnvironmentVariable('GPC_BUILD_CHANNEL', $previousChannel, 'Process')
    [Environment]::SetEnvironmentVariable('GPC_BUILD_NUMBER', $previousNumber, 'Process')
    Pop-Location
}
