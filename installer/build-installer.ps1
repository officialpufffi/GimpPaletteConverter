param(
    [string]$BinaryDirectory,
    [string]$BuildVersion,
    [string]$GuiName = 'GimpPaletteConverter.exe',
    [string]$CliName = 'GimpPaletteConverter-cli.exe',
    [string]$CompilerPath,
    [switch]$CheckOnly
)

$ErrorActionPreference = 'Stop'
if (-not $CompilerPath) {
    $compilerCommand = Get-Command ISCC.exe -CommandType Application -ErrorAction SilentlyContinue
    if ($compilerCommand) {
        $CompilerPath = $compilerCommand.Source
    } else {
        foreach ($baseDirectory in @(${env:ProgramFiles(x86)}, $env:ProgramFiles, $env:LOCALAPPDATA)) {
            if (-not $baseDirectory) { continue }
            foreach ($relativePath in @('Inno Setup 7/ISCC.exe', 'Programs/Inno Setup 7/ISCC.exe', 'Inno Setup 6/ISCC.exe', 'Programs/Inno Setup 6/ISCC.exe')) {
                $candidate = Join-Path $baseDirectory $relativePath
                if (Test-Path -LiteralPath $candidate -PathType Leaf) {
                    $CompilerPath = $candidate
                    break
                }
            }
            if ($CompilerPath) { break }
        }
    }
}
if (-not $CompilerPath -or -not (Test-Path -LiteralPath $CompilerPath -PathType Leaf)) {
    throw 'Install Inno Setup 6.3 or newer, add ISCC.exe to PATH, or supply its path with -CompilerPath (-InnoSetupCompiler in build.ps1).'
}
$CompilerPath = (Resolve-Path -LiteralPath $CompilerPath).Path
if ($CheckOnly) {
    Write-Output $CompilerPath
    return
}

$projectDirectory = Split-Path -Parent $PSScriptRoot
$packageVersion = [regex]::Match((Get-Content -LiteralPath (Join-Path $projectDirectory 'Cargo.toml') -Raw), '(?m)^version\s*=\s*"([^"]+)"').Groups[1].Value
if ($packageVersion -notmatch '^\d+\.\d+\.\d+$') { throw 'Invalid package version in Cargo.toml.' }
if (-not $BuildVersion) { $BuildVersion = $packageVersion }
if ($BuildVersion -notmatch ('^' + [regex]::Escape($packageVersion) + '(?:-dev\.(?:[1-9]\d*|local))?$')) {
    throw 'BuildVersion must match the package version, optionally followed by -dev.<number> or -dev.local.'
}
if (-not $BinaryDirectory) { throw 'Supply the folder containing the existing GUI and CLI with -BinaryDirectory.' }
$BinaryDirectory = (Resolve-Path -LiteralPath $BinaryDirectory).Path
foreach ($name in @($GuiName, $CliName)) {
    if ([IO.Path]::GetFileName($name) -ne $name -or $name -notlike '*.exe') {
        throw 'GUI and CLI names must be executable filenames without directories.'
    }
    if (-not (Test-Path -LiteralPath (Join-Path $BinaryDirectory $name) -PathType Leaf)) {
        throw "Missing installer input: $name"
    }
}
$development = if ($BuildVersion.Contains('-dev.')) { 'true' } else { 'false' }
$arguments = @(
    "/DBuildVersion=$BuildVersion",
    "/DPackageVersion=$packageVersion",
    "/DDevelopment=$development",
    "/DBinaryDirectory=$BinaryDirectory",
    "/DProjectDirectory=$projectDirectory",
    "/DGuiName=$GuiName",
    "/DCliName=$CliName",
    (Join-Path $PSScriptRoot 'GimpPaletteConverter.iss')
)
& $CompilerPath @arguments
if ($LASTEXITCODE -ne 0) { throw 'Inno Setup compilation failed.' }
$installerPath = Join-Path $BinaryDirectory "GimpPaletteConverter-v$BuildVersion-windows-x86_64-setup.exe"
if (-not (Test-Path -LiteralPath $installerPath -PathType Leaf)) { throw 'Inno Setup did not create the expected installer.' }
Write-Output "Installer: $installerPath"
