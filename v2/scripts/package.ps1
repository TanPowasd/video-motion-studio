<#
.SYNOPSIS
    Package Vmotion v2 portable Windows x64 release archive + SHA256SUMS.txt.
.DESCRIPTION
    Windows PowerShell 5.1 compatible packager for Vmotion v2 (`v0.1.0-pre.1`).
    Builds `studio-ui`, compiles release `vmotion.exe` and `vmotion-studio.exe`,
    audits and bundles required non-system MinGW runtime DLLs via `objdump -p`,
    copies sibling FFmpeg/FFprobe (resolving WinGet symlinks), bundles open-source
    OFL CJK/mono fonts, Agent Skill, @vmotion/sdk, examples, and legal notices,
    then writes `v2/release/vmotion-v<Version>-win-x64.zip` and `SHA256SUMS.txt`.
#>
[CmdletBinding()]
param(
    [string]$Version = '0.1.0-pre.1',
    [switch]$SkipUiBuild,
    [switch]$SkipRustBuild,
    [switch]$SkipFfmpeg,
    [string]$FfmpegBinDir = '',
    [string]$FontsDir = '',
    [string]$OutDir = ''
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Join-PathParts {
    param([Parameter(Mandatory = $true)][string[]]$Parts)
    $acc = $Parts[0]
    for ($i = 1; $i -lt $Parts.Length; $i++) {
        $acc = Join-Path -Path $acc -ChildPath $Parts[$i]
    }
    return $acc
}

function Test-PathSafe {
    param([string]$Path)
    if (-not $Path) {
        return $false
    }
    try {
        return [bool](Test-Path -LiteralPath $Path -ErrorAction SilentlyContinue)
    }
    catch {
        return $false
    }
}

function Write-Step {
    param([string]$Message)
    Write-Host ""
    Write-Host "==> $Message" -ForegroundColor Cyan
}

function Assert-ExitCode {
    param([string]$Label)
    if ($LASTEXITCODE -ne 0) {
        throw "$Label failed with exit code $LASTEXITCODE"
    }
}

function Resolve-RealFilePath {
    param([Parameter(Mandatory = $true)][string]$FilePath)
    $current = $FilePath
    for ($depth = 0; $depth -lt 8; $depth++) {
        $item = Get-Item -LiteralPath $current -Force -ErrorAction Stop
        $linkType = $null
        if ($item.PSObject.Properties['LinkType']) {
            $linkType = $item.LinkType
        }
        $targetProp = $null
        if ($item.PSObject.Properties['Target']) {
            $targetProp = $item.Target
        }
        if ($linkType -and $targetProp) {
            $target = @($targetProp)[0]
            if (-not [System.IO.Path]::IsPathRooted($target)) {
                $parent = Split-Path -Path $current -Parent
                $target = [System.IO.Path]::GetFullPath((Join-Path -Path $parent -ChildPath $target))
            }
            $current = $target
        }
        else {
            break
        }
    }
    return [System.IO.Path]::GetFullPath($current)
}

function Get-PeImportedDlls {
    param(
        [Parameter(Mandatory = $true)][string]$BinaryPath,
        [Parameter(Mandatory = $true)][string]$ObjdumpPath
    )
    $output = & $ObjdumpPath -p $BinaryPath 2>&1
    Assert-ExitCode "objdump -p $BinaryPath"
    $dlls = New-Object 'System.Collections.Generic.List[string]'
    foreach ($line in $output) {
        $text = [string]$line
        if ($text -match '^\s*DLL Name:\s*(\S+)\s*$') {
            $dlls.Add($Matches[1])
        }
    }
    return $dlls
}

function Test-IsWindowsSystemDll {
    param([Parameter(Mandatory = $true)][string]$DllName)
    $lower = $DllName.ToLowerInvariant()
    if ($lower -match '^(api|ext)-ms-win-') {
        return $true
    }
    $knownSystem = @(
        'advapi32.dll', 'avrt.dll', 'bcrypt.dll', 'bcryptprimitives.dll', 'cfgmgr32.dll',
        'comctl32.dll', 'comdlg32.dll', 'crypt32.dll', 'cryptbase.dll', 'd2d1.dll',
        'd3d11.dll', 'd3d12.dll', 'd3dcompiler_47.dll', 'dbghelp.dll', 'dnsapi.dll',
        'dwmapi.dll', 'dwrite.dll', 'dxgi.dll', 'gdi32.dll', 'hid.dll', 'imm32.dll',
        'iphlpapi.dll', 'kernel32.dll', 'kernelbase.dll', 'ksuser.dll', 'mfplat.dll',
        'mmdevapi.dll', 'msimg32.dll', 'msvcrt.dll', 'ncrypt.dll', 'netapi32.dll',
        'netutils.dll', 'normaliz.dll', 'ntdll.dll', 'ole32.dll', 'oleacc.dll',
        'oleaut32.dll', 'opengl32.dll', 'powrprof.dll', 'propsys.dll', 'psapi.dll',
        'rpcrt4.dll', 'sechost.dll', 'secur32.dll', 'setupapi.dll', 'shcore.dll',
        'shell32.dll', 'shlwapi.dll', 'srvcli.dll', 'sspicli.dll', 'ucrtbase.dll',
        'uiautomationcore.dll', 'urlmon.dll', 'user32.dll', 'userenv.dll', 'usp10.dll',
        'uxtheme.dll', 'version.dll', 'winhttp.dll', 'wininet.dll', 'winmm.dll',
        'wkscli.dll', 'ws2_32.dll', 'wtsapi32.dll'
    )
    return ($knownSystem -contains $lower)
}

function Copy-FilteredTree {
    param(
        [Parameter(Mandatory = $true)][string]$SourceDir,
        [Parameter(Mandatory = $true)][string]$DestDir
    )
    $skipDirs = @('.vmotion', 'exports', 'out', 'node_modules', 'target', '.git', '__pycache__')
    $skipExts = @('.tmp', '.log')
    if (-not (Test-Path -LiteralPath $DestDir)) {
        New-Item -ItemType Directory -Path $DestDir -Force | Out-Null
    }
    $items = Get-ChildItem -LiteralPath $SourceDir -Force
    foreach ($item in $items) {
        if ($item.PSIsContainer) {
            if ($skipDirs -contains $item.Name.ToLowerInvariant()) {
                continue
            }
            $childDest = Join-Path -Path $DestDir -ChildPath $item.Name
            Copy-FilteredTree -SourceDir $item.FullName -DestDir $childDest
        }
        else {
            if ($skipExts -contains $item.Extension.ToLowerInvariant()) {
                continue
            }
            $fileDest = Join-Path -Path $DestDir -ChildPath $item.Name
            Copy-Item -LiteralPath $item.FullName -Destination $fileDest -Force
        }
    }
}

$v2Root = Split-Path -Path $PSScriptRoot -Parent
$repoRoot = Split-Path -Path $v2Root -Parent
$cargoToml = Join-Path -Path $v2Root -ChildPath 'Cargo.toml'
$uiDir = Join-Path -Path $v2Root -ChildPath 'studio-ui'
if (-not $OutDir) {
    $OutDir = Join-Path -Path $v2Root -ChildPath 'release'
}

if (-not (Test-Path -LiteralPath $cargoToml)) {
    throw "Could not find v2 Cargo.toml at $cargoToml"
}

$packageName = "vmotion-v$Version-win-x64"
$stageParent = Join-Path -Path $OutDir -ChildPath '.staging'
$stageRoot = Join-Path -Path $stageParent -ChildPath $packageName
$zipName = "$packageName.zip"
$zipPath = Join-Path -Path $OutDir -ChildPath $zipName
$sumsPath = Join-Path -Path $OutDir -ChildPath 'SHA256SUMS.txt'

Write-Host "Vmotion v2 Portable Packager ($packageName)" -ForegroundColor Green
Write-Host "  v2Root : $v2Root"
Write-Host "  OutDir : $OutDir"

# 1. Build embedded Studio UI
if (-not $SkipUiBuild) {
    Write-Step "Building studio-ui (React 19 + Vite)"
    if (-not (Test-Path -LiteralPath (Join-Path -Path $uiDir -ChildPath 'package.json'))) {
        throw "studio-ui/package.json not found at $uiDir"
    }
    Push-Location -LiteralPath $uiDir
    try {
        $nodeModules = Join-Path -Path $uiDir -ChildPath 'node_modules'
        $lockFile = Join-Path -Path $uiDir -ChildPath 'package-lock.json'
        if (-not (Test-Path -LiteralPath $nodeModules)) {
            if (Test-Path -LiteralPath $lockFile) {
                & npm ci
                Assert-ExitCode 'npm ci'
            }
            else {
                & npm install
                Assert-ExitCode 'npm install'
            }
        }
        & npm run build
        Assert-ExitCode 'npm run build'
    }
    finally {
        Pop-Location
    }
}

$uiDistIndex = Join-PathParts @($uiDir, 'dist', 'index.html')
if (-not (Test-Path -LiteralPath $uiDistIndex)) {
    throw "studio-ui dist build missing ($uiDistIndex). Re-run without -SkipUiBuild."
}

# 2. Build release Rust binaries
if (-not $SkipRustBuild) {
    Write-Step "Building release binaries (vmotion, vmotion-studio)"
    & cargo build --manifest-path $cargoToml --release --bin vmotion --bin vmotion-studio
    Assert-ExitCode 'cargo build --release'
}

$releaseBinDir = Join-PathParts @($v2Root, 'target', 'release')
$cliExe = Join-Path -Path $releaseBinDir -ChildPath 'vmotion.exe'
$studioExe = Join-Path -Path $releaseBinDir -ChildPath 'vmotion-studio.exe'
foreach ($exe in @($cliExe, $studioExe)) {
    if (-not (Test-Path -LiteralPath $exe)) {
        throw "Expected release binary not found: $exe"
    }
}

# 3. Prepare clean staging directory
Write-Step "Preparing staging directory"
if (-not (Test-Path -LiteralPath $OutDir)) {
    New-Item -ItemType Directory -Path $OutDir -Force | Out-Null
}
if (Test-Path -LiteralPath $stageParent) {
    Remove-Item -LiteralPath $stageParent -Recurse -Force
}
New-Item -ItemType Directory -Path $stageRoot -Force | Out-Null

Copy-Item -LiteralPath $cliExe -Destination (Join-Path -Path $stageRoot -ChildPath 'vmotion.exe') -Force
Copy-Item -LiteralPath $studioExe -Destination (Join-Path -Path $stageRoot -ChildPath 'vmotion-studio.exe') -Force

# 4. Inspect DLL dependencies via objdump -p and bundle non-Windows runtime DLLs
Write-Step "Auditing PE DLL dependencies (objdump -p)"
$objdumpCmd = Get-Command -Name 'objdump' -ErrorAction SilentlyContinue
$bundledDlls = New-Object 'System.Collections.Generic.List[string]'
$systemDlls = New-Object 'System.Collections.Generic.HashSet[string]' ([System.StringComparer]::OrdinalIgnoreCase)

if (-not $objdumpCmd) {
    Write-Warning "objdump not found on PATH; skipping MinGW DLL audit (ensure binaries are statically linked or run under MinGW toolchain)."
}
else {
    $dllSearchDirs = New-Object 'System.Collections.Generic.List[string]'
    $dllSearchDirs.Add($releaseBinDir)
    $gccCmd = Get-Command -Name 'gcc' -ErrorAction SilentlyContinue
    if ($gccCmd) {
        $dllSearchDirs.Add((Split-Path -Path $gccCmd.Source -Parent))
    }
    $dllSearchDirs.Add((Split-Path -Path $objdumpCmd.Source -Parent))
    foreach ($p in ($env:PATH -split ';')) {
        $cleanP = $p.Trim().Trim('"')
        if (-not $cleanP) {
            continue
        }
        $lowerP = $cleanP.ToLowerInvariant()
        if (($lowerP -like 'c:\windows*') -or ($lowerP -like '*\windowsapps*')) {
            continue
        }
        if (Test-PathSafe -Path $cleanP) {
            if (-not ($dllSearchDirs -contains $cleanP)) {
                $dllSearchDirs.Add($cleanP)
            }
        }
    }

    $visited = New-Object 'System.Collections.Generic.HashSet[string]' ([System.StringComparer]::OrdinalIgnoreCase)
    $queue = New-Object 'System.Collections.Generic.Queue[string]'
    $queue.Enqueue((Join-Path -Path $stageRoot -ChildPath 'vmotion.exe'))
    $queue.Enqueue((Join-Path -Path $stageRoot -ChildPath 'vmotion-studio.exe'))

    while ($queue.Count -gt 0) {
        $currentBin = $queue.Dequeue()
        $imports = Get-PeImportedDlls -BinaryPath $currentBin -ObjdumpPath $objdumpCmd.Source
        foreach ($dll in $imports) {
            if (Test-IsWindowsSystemDll -DllName $dll) {
                [void]$systemDlls.Add($dll)
                continue
            }
            if ($visited.Contains($dll)) {
                continue
            }
            [void]$visited.Add($dll)

            $foundPath = $null
            foreach ($dir in $dllSearchDirs) {
                $candidate = Join-Path -Path $dir -ChildPath $dll
                if (Test-PathSafe -Path $candidate) {
                    $foundPath = Resolve-RealFilePath -FilePath $candidate
                    break
                }
            }

            if ($foundPath) {
                $destDll = Join-Path -Path $stageRoot -ChildPath $dll
                Copy-Item -LiteralPath $foundPath -Destination $destDll -Force
                $bundledDlls.Add("$dll <= $foundPath")
                $queue.Enqueue($destDll)
            }
            else {
                $sys32 = Join-PathParts @($env:SystemRoot, 'System32', $dll)
                if (Test-PathSafe -Path $sys32) {
                    [void]$systemDlls.Add($dll)
                }
                else {
                    throw "Unresolved non-system DLL dependency '$dll' required by '$currentBin'"
                }
            }
        }
    }

    Write-Host "  Windows OS DLLs referenced : $($systemDlls.Count)"
    if ($bundledDlls.Count -eq 0) {
        Write-Host "  Bundled runtime DLLs       : 0 (fully self-contained against Windows OS DLLs)"
    }
    else {
        Write-Host "  Bundled runtime DLLs       : $($bundledDlls.Count)"
        foreach ($entry in $bundledDlls) {
            Write-Host "    + $entry"
        }
    }
}

# 5. Bundle FFmpeg & FFprobe into bin/
$binDest = Join-Path -Path $stageRoot -ChildPath 'bin'
New-Item -ItemType Directory -Path $binDest -Force | Out-Null
$bundledMedia = New-Object 'System.Collections.Generic.List[string]'

if (-not $SkipFfmpeg) {
    Write-Step "Bundling FFmpeg & FFprobe into bin/"
    foreach ($tool in @('ffmpeg.exe', 'ffprobe.exe')) {
        $src = $null
        if ($FfmpegBinDir) {
            $cand = Join-Path -Path $FfmpegBinDir -ChildPath $tool
            if (Test-Path -LiteralPath $cand) {
                $src = Resolve-RealFilePath -FilePath $cand
            }
        }
        if (-not $src) {
            $cmd = Get-Command -Name $tool -ErrorAction SilentlyContinue
            if ($cmd) {
                $src = Resolve-RealFilePath -FilePath $cmd.Source
            }
        }
        if (-not $src) {
            throw "Could not locate $tool on PATH or in -FfmpegBinDir (pass -SkipFfmpeg to omit)"
        }
        $dst = Join-Path -Path $binDest -ChildPath $tool
        Copy-Item -LiteralPath $src -Destination $dst -Force
        $sizeBytes = (Get-Item -LiteralPath $dst).Length
        if ($sizeBytes -lt 1048576) {
            throw "Copied $dst is unexpectedly small ($sizeBytes bytes); symlink resolution may have failed for $src"
        }
        $bundledMedia.Add("$tool ($([math]::Round($sizeBytes / 1MB, 1)) MB)")

        # Copy sibling shared DLLs if this is a shared FFmpeg build
        $srcDir = Split-Path -Path $src -Parent
        $siblingDlls = Get-ChildItem -LiteralPath $srcDir -Filter '*.dll' -ErrorAction SilentlyContinue
        foreach ($sDll in $siblingDlls) {
            $sDst = Join-Path -Path $binDest -ChildPath $sDll.Name
            if (-not (Test-Path -LiteralPath $sDst)) {
                Copy-Item -LiteralPath $sDll.FullName -Destination $sDst -Force
                $bundledMedia.Add($sDll.Name)
            }
        }
    }
    foreach ($m in $bundledMedia) {
        Write-Host "    + bin/$m"
    }
}
else {
    Write-Step "Skipping FFmpeg bundling (-SkipFfmpeg)"
}

# 6. Bundle open-source OFL CJK & monospace fonts into fonts/
Write-Step "Bundling open-source fonts into fonts/"
$fontsDest = Join-Path -Path $stageRoot -ChildPath 'fonts'
New-Item -ItemType Directory -Path $fontsDest -Force | Out-Null

$fontCandidates = New-Object 'System.Collections.Generic.List[string]'
if ($FontsDir) { $fontCandidates.Add($FontsDir) }
if ($env:VMOTION_FONTS_DIR) { $fontCandidates.Add($env:VMOTION_FONTS_DIR) }
$fontCandidates.Add((Join-Path -Path $v2Root -ChildPath 'fonts'))
$fontCandidates.Add((Join-PathParts @($repoRoot, 'dist', 'runtime', 'fonts')))
$fontCandidates.Add((Join-PathParts @($repoRoot, 'release', 'Vmotion', 'resources', 'runtime', 'fonts')))

$bundledFonts = New-Object 'System.Collections.Generic.List[string]'
foreach ($dir in $fontCandidates) {
    if (-not (Test-PathSafe -Path $dir)) {
        continue
    }
    $files = Get-ChildItem -LiteralPath $dir -File -ErrorAction SilentlyContinue | Where-Object {
        $ext = $_.Extension.ToLowerInvariant()
        ($ext -eq '.ttf') -or ($ext -eq '.otf') -or ($ext -eq '.ttc')
    }
    foreach ($f in $files) {
        $dst = Join-Path -Path $fontsDest -ChildPath $f.Name
        if (-not (Test-Path -LiteralPath $dst)) {
            Copy-Item -LiteralPath $f.FullName -Destination $dst -Force
            $bundledFonts.Add($f.Name)
        }
    }
    if ($bundledFonts.Count -gt 0) {
        break
    }
}

# Optionally add OFL monospace font (CascadiaMono / NotoSansMono) if available on Windows
$monoPatterns = @('CascadiaMono.ttf', 'CascadiaCode.ttf', 'NotoSansMono-Regular.ttf', 'JetBrainsMono-Regular.ttf')
$winFontDirs = @(
    (Join-Path -Path $env:SystemRoot -ChildPath 'Fonts'),
    (Join-PathParts @($env:LOCALAPPDATA, 'Microsoft', 'Windows', 'Fonts'))
)
foreach ($wDir in $winFontDirs) {
    if (-not (Test-PathSafe -Path $wDir)) { continue }
    foreach ($pat in $monoPatterns) {
        $cand = Join-Path -Path $wDir -ChildPath $pat
        $dst = Join-Path -Path $fontsDest -ChildPath $pat
        if ((Test-PathSafe -Path $cand) -and (-not (Test-PathSafe -Path $dst))) {
            Copy-Item -LiteralPath $cand -Destination $dst -Force
            $bundledFonts.Add($pat)
        }
    }
}

if ($bundledFonts.Count -eq 0) {
    Write-Warning "No open-source CJK/Mono fonts found locally. Supply -FontsDir <dir> to bundle NotoSansSC/NotoSerifSC; writing fallback note."
    $fallbackNote = "Place open-source .ttf/.otf/.ttc fonts (e.g. NotoSansSC-Regular.otf, NotoSansSC-Bold.otf, NotoSerifSC-Regular.otf, CascadiaMono.ttf) in this directory.`r`nVmotion v2 auto-discovers every font under <exe_dir>/fonts/ at startup.`r`n"
    [System.IO.File]::WriteAllText((Join-Path -Path $fontsDest -ChildPath 'README.txt'), $fallbackNote, (New-Object System.Text.UTF8Encoding($false)))
}
else {
    foreach ($fn in $bundledFonts) {
        Write-Host "    + fonts/$fn"
    }
}

# 7. Bundle Agent Skill, @vmotion/sdk, Examples, and Documentation/Notices
Write-Step "Bundling Agent Skill, @vmotion/sdk, examples, and release docs"

$skillSrc = Join-PathParts @($v2Root, 'skills', 'vmotion', 'SKILL.md')
$skillDstDir = Join-PathParts @($stageRoot, 'skills', 'vmotion')
New-Item -ItemType Directory -Path $skillDstDir -Force | Out-Null
Copy-Item -LiteralPath $skillSrc -Destination (Join-Path -Path $skillDstDir -ChildPath 'SKILL.md') -Force

$sdkDstDir = Join-Path -Path $stageRoot -ChildPath 'sdk'
New-Item -ItemType Directory -Path $sdkDstDir -Force | Out-Null
foreach ($sdkFile in @('index.d.ts', 'package.json')) {
    $src = Join-PathParts @($v2Root, 'sdk', $sdkFile)
    Copy-Item -LiteralPath $src -Destination (Join-Path -Path $sdkDstDir -ChildPath $sdkFile) -Force
}

$projectsSrc = Join-Path -Path $v2Root -ChildPath 'projects'
$examplesDst = Join-Path -Path $stageRoot -ChildPath 'examples'
if (Test-Path -LiteralPath $projectsSrc) {
    Copy-FilteredTree -SourceDir $projectsSrc -DestDir $examplesDst
}
else {
    New-Item -ItemType Directory -Path $examplesDst -Force | Out-Null
}

foreach ($doc in @('README.md', 'CHANGELOG.md', 'THIRD_PARTY_NOTICES.md', 'mcp-config.example.json')) {
    $src = Join-Path -Path $v2Root -ChildPath $doc
    if (-not (Test-Path -LiteralPath $src)) {
        throw "Required release doc missing: $src"
    }
    Copy-Item -LiteralPath $src -Destination (Join-Path -Path $stageRoot -ChildPath $doc) -Force
}

$licenseSrc = Join-Path -Path $repoRoot -ChildPath 'LICENSE'
if (Test-Path -LiteralPath $licenseSrc) {
    Copy-Item -LiteralPath $licenseSrc -Destination (Join-Path -Path $stageRoot -ChildPath 'LICENSE') -Force
}

# 8. Compress portable zip & write SHA256SUMS.txt
Write-Step "Creating portable zip archive and SHA256SUMS.txt"
if (Test-Path -LiteralPath $zipPath) {
    Remove-Item -LiteralPath $zipPath -Force
}

Add-Type -AssemblyName 'System.IO.Compression.FileSystem'
[System.IO.Compression.ZipFile]::CreateFromDirectory(
    $stageRoot,
    $zipPath,
    [System.IO.Compression.CompressionLevel]::Optimal,
    $true
)

$hash = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
[System.IO.File]::WriteAllText($sumsPath, "$hash  $zipName`n", $utf8NoBom)

# Clean staging folder
Remove-Item -LiteralPath $stageParent -Recurse -Force

$zipSizeMb = [math]::Round(((Get-Item -LiteralPath $zipPath).Length / 1MB), 2)
Write-Host ""
Write-Host "Release package created successfully:" -ForegroundColor Green
Write-Host "  Archive : $zipPath ($zipSizeMb MB)"
Write-Host "  SHA256  : $hash"
Write-Host "  Sums    : $sumsPath"
Write-Host "  Fonts   : $($bundledFonts.Count) bundled"
Write-Host "  DLLs    : $($bundledDlls.Count) non-system DLL(s) bundled"
