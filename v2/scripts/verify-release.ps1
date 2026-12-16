<#
.SYNOPSIS
    End-to-end clean-PATH release verification for Vmotion v2 portable Windows x64 zip.
.DESCRIPTION
    Windows PowerShell 5.1 compatible release verifier.
    1. Validates SHA256 of `v2/release/vmotion-v<Version>-win-x64.zip` against `SHA256SUMS.txt`.
    2. Extracts to an isolated temporary directory whose path contains spaces.
    3. Strips external FFmpeg/FFprobe from PATH and clears VMOTION_FFMPEG/VMOTION_FFPROBE
       to prove bundled `bin/ffmpeg.exe` auto-discovery works on clean machines.
    4. Runs `vmotion.exe --version`, `vmotion.exe doctor`, validates/samples/audits/renders
       every bundled example (verifying `determinism_max_diff == 0` and valid `ffprobe` streams).
    5. Executes a real external stdio JSON-RPC 2.0 MCP smoke test (`initialize` -> `tools/list`
       asserting <= 15 tools and < 4,096 bytes -> `schema_reference`).
    6. Launches `vmotion-studio.exe --smoke-test --screenshot <out.png>` verifying exit 0 + valid PNG.
#>
[CmdletBinding()]
param(
    [string]$Version = '0.1.0-pre.1',
    [string]$ZipPath = '',
    [string]$ChecksumFile = '',
    [switch]$KeepTemp,
    [switch]$SkipStudioSmoke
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

function Get-JsonProp {
    param(
        $Obj,
        [Parameter(Mandatory = $true)][string]$Name
    )
    if ($null -eq $Obj) {
        return $null
    }
    $prop = $Obj.PSObject.Properties[$Name]
    if ($null -ne $prop) {
        return $prop.Value
    }
    return $null
}

function Write-Gate {
    param([string]$Message)
    Write-Host ""
    Write-Host "==> $Message" -ForegroundColor Cyan
}

function Assert-PngFile {
    param(
        [Parameter(Mandatory = $true)][string]$Path,
        [int]$MinBytes = 128
    )
    if (-not (Test-Path -LiteralPath $Path)) {
        throw "Expected PNG file does not exist: $Path"
    }
    $info = Get-Item -LiteralPath $Path
    if ($info.Length -lt $MinBytes) {
        throw "PNG file too small ($($info.Length) bytes < $MinBytes): $Path"
    }
    $stream = [System.IO.File]::OpenRead($Path)
    try {
        $sig = New-Object byte[] 8
        $read = $stream.Read($sig, 0, 8)
        if ($read -lt 8) {
            throw "Failed to read PNG header: $Path"
        }
        $expected = @(0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A)
        for ($i = 0; $i -lt 8; $i++) {
            if ($sig[$i] -ne $expected[$i]) {
                throw "Invalid PNG signature in $Path"
            }
        }
    }
    finally {
        $stream.Dispose()
    }
}

function Assert-MagicBytes {
    param(
        [Parameter(Mandatory = $true)][string]$Path,
        [Parameter(Mandatory = $true)][byte[]]$Magic,
        [string]$Label = 'binary'
    )
    if (-not (Test-Path -LiteralPath $Path)) {
        throw "Expected $Label file missing: $Path"
    }
    $bytes = [System.IO.File]::ReadAllBytes($Path)
    if ($bytes.Length -lt $Magic.Length) {
        throw "$Label file truncated ($($bytes.Length) bytes): $Path"
    }
    for ($i = 0; $i -lt $Magic.Length; $i++) {
        if ($bytes[$i] -ne $Magic[$i]) {
            throw "Invalid $Label magic header in $Path"
        }
    }
}

function Invoke-CliCapture {
    param(
        [Parameter(Mandatory = $true)][string]$Exe,
        [Parameter(Mandatory = $true)][string[]]$Arguments,
        [int]$TimeoutMs = 180000
    )
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $Exe
    $quoted = @()
    foreach ($a in $Arguments) {
        if ($a -eq '' -or $a -match '[\s"]') {
            $escaped = ($a -replace '(\\*)"', '$1$1\"') -replace '(\\+)$', '$1$1'
            $quoted += ('"' + $escaped + '"')
        }
        else {
            $quoted += $a
        }
    }
    $psi.Arguments = ($quoted -join ' ')
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.StandardOutputEncoding = [System.Text.Encoding]::UTF8
    $psi.StandardErrorEncoding = [System.Text.Encoding]::UTF8

    $proc = New-Object System.Diagnostics.Process
    $proc.StartInfo = $psi
    [void]$proc.Start()
    $stdoutTask = $proc.StandardOutput.ReadToEndAsync()
    $stderrTask = $proc.StandardError.ReadToEndAsync()
    $exited = $proc.WaitForExit($TimeoutMs)
    if (-not $exited) {
        try { $proc.Kill() } catch { }
        throw "Command timed out after ${TimeoutMs}ms: $Exe $($psi.Arguments)"
    }
    [void]$proc.WaitForExit()
    $stdout = $stdoutTask.GetAwaiter().GetResult()
    $stderr = $stderrTask.GetAwaiter().GetResult()
    return [PSCustomObject]@{
        ExitCode = $proc.ExitCode
        StdOut   = $stdout
        StdErr   = $stderr
    }
}

function Find-BundledExamples {
    param([Parameter(Mandatory = $true)][string]$ExamplesDir)
    $found = New-Object 'System.Collections.Generic.List[string]'
    if (-not (Test-Path -LiteralPath $ExamplesDir)) {
        return $found
    }

    # Top-level .vmotion.json projects
    $topFiles = Get-ChildItem -LiteralPath $ExamplesDir -File -Filter '*.vmotion.json' -ErrorAction SilentlyContinue | Sort-Object Name
    foreach ($f in $topFiles) {
        $found.Add($f.FullName)
    }

    # Subdirectory projects (priority: video.tsx -> *.vmotion.json -> *.vmmusic.json -> *.vm3d.json -> *.otio -> *.fcpxml)
    $subDirs = Get-ChildItem -LiteralPath $ExamplesDir -Directory -ErrorAction SilentlyContinue | Sort-Object Name
    foreach ($d in $subDirs) {
        $picked = $null
        $videoTsx = Join-Path -Path $d.FullName -ChildPath 'video.tsx'
        if (Test-Path -LiteralPath $videoTsx) {
            $picked = $videoTsx
        }
        else {
            foreach ($pat in @('*.vmotion.json', '*.vmmusic.json', '*.vm3d.json', '*.otio', '*.fcpxml')) {
                $match = Get-ChildItem -LiteralPath $d.FullName -File -Filter $pat -ErrorAction SilentlyContinue | Sort-Object Name | Select-Object -First 1
                if ($match) {
                    $picked = $match.FullName
                    break
                }
            }
        }
        if ($picked) {
            $found.Add($picked)
        }
    }
    return $found
}

function Test-McpStdioSmoke {
    param([Parameter(Mandatory = $true)][string]$CliExe)

    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $CliExe
    $psi.Arguments = 'mcp'
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    $psi.RedirectStandardInput = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.StandardOutputEncoding = [System.Text.Encoding]::UTF8
    $psi.StandardErrorEncoding = [System.Text.Encoding]::UTF8

    $proc = New-Object System.Diagnostics.Process
    $proc.StartInfo = $psi
    [void]$proc.Start()

    try {
        $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
        $writer = New-Object System.IO.StreamWriter($proc.StandardInput.BaseStream, $utf8NoBom)
        $writer.AutoFlush = $true

        # 1. initialize
        $initReq = '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"verify-release","version":"0.1.0-pre.1"}}}'
        $writer.WriteLine($initReq)
        $initLine = $proc.StandardOutput.ReadLine()
        if (-not $initLine) {
            throw "MCP initialize returned empty response. stderr: $($proc.StandardError.ReadToEnd())"
        }
        $initResp = $initLine | ConvertFrom-Json
        $initResult = Get-JsonProp -Obj $initResp -Name 'result'
        $serverInfo = Get-JsonProp -Obj $initResult -Name 'serverInfo'
        if ($null -eq $initResult -or $null -eq $serverInfo) {
            throw "MCP initialize missing result.serverInfo: $initLine"
        }

        # 2. tools/list (strict <= 15 tools & raw JSON-RPC response < 4,096 bytes)
        $listReq = '{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}'
        $writer.WriteLine($listReq)
        $listLine = $proc.StandardOutput.ReadLine()
        if (-not $listLine) {
            throw "MCP tools/list returned empty response."
        }
        $listResp = $listLine | ConvertFrom-Json
        $listResult = Get-JsonProp -Obj $listResp -Name 'result'
        $toolsVal = Get-JsonProp -Obj $listResult -Name 'tools'
        if ($null -eq $toolsVal) {
            throw "MCP tools/list missing result.tools: $listLine"
        }
        $tools = @($toolsVal)
        $toolsBytes = [System.Text.Encoding]::UTF8.GetByteCount($listLine)
        if ($tools.Count -lt 1 -or $tools.Count -gt 15) {
            throw "MCP tools/list count out of bounds: $($tools.Count) (expected 1..15)"
        }
        if ($toolsBytes -ge 4096) {
            throw "MCP tools/list raw response exceeds 4,096 byte compact budget: $toolsBytes bytes"
        }

        # 3. tools/call schema_reference (topic=overview, < 3,500 bytes, isError=false)
        $schemaReq = '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"schema_reference","arguments":{"topic":"overview"}}}'
        $writer.WriteLine($schemaReq)
        $schemaLine = $proc.StandardOutput.ReadLine()
        if (-not $schemaLine) {
            throw "MCP schema_reference returned empty response."
        }
        $schemaResp = $schemaLine | ConvertFrom-Json
        $schemaRpcErr = Get-JsonProp -Obj $schemaResp -Name 'error'
        if ($null -ne $schemaRpcErr) {
            throw "MCP schema_reference returned JSON-RPC error: $schemaLine"
        }
        $schemaResult = Get-JsonProp -Obj $schemaResp -Name 'result'
        if ($null -eq $schemaResult) {
            throw "MCP schema_reference missing result: $schemaLine"
        }
        $isToolErr = Get-JsonProp -Obj $schemaResult -Name 'isError'
        if ($true -eq $isToolErr) {
            throw "MCP schema_reference returned tool error: $schemaLine"
        }
        $contentArr = @(Get-JsonProp -Obj $schemaResult -Name 'content')
        if ($contentArr.Count -lt 1) {
            throw "MCP schema_reference returned empty content array: $schemaLine"
        }
        $schemaText = [string](Get-JsonProp -Obj $contentArr[0] -Name 'text')
        $schemaBytes = [System.Text.Encoding]::UTF8.GetByteCount($schemaText)
        if ($schemaBytes -eq 0 -or $schemaBytes -ge 3500) {
            throw "MCP schema_reference(topic=overview) size out of bounds: $schemaBytes bytes (expected 1..3499)"
        }

        $writer.Close()
        if (-not $proc.WaitForExit(5000)) {
            $proc.Kill()
            throw "MCP server did not exit cleanly within 5s after stdin EOF"
        }
        if ($proc.ExitCode -ne 0) {
            throw "MCP server exited with code $($proc.ExitCode)"
        }

        return [PSCustomObject]@{
            ServerName  = [string](Get-JsonProp -Obj $serverInfo -Name 'name')
            ToolCount   = $tools.Count
            ToolsBytes  = $toolsBytes
            SchemaBytes = $schemaBytes
        }
    }
    finally {
        if (-not $proc.HasExited) {
            try { $proc.Kill() } catch { }
        }
        $proc.Dispose()
    }
}

$v2Root = Split-Path -Path $PSScriptRoot -Parent
$releaseDir = Join-Path -Path $v2Root -ChildPath 'release'
$zipName = "vmotion-v$Version-win-x64.zip"
if (-not $ZipPath) {
    $ZipPath = Join-Path -Path $releaseDir -ChildPath $zipName
}
if (-not $ChecksumFile) {
    $ChecksumFile = Join-Path -Path $releaseDir -ChildPath 'SHA256SUMS.txt'
}

if (-not (Test-Path -LiteralPath $ZipPath)) {
    throw "Release zip not found: $ZipPath"
}
if (-not (Test-Path -LiteralPath $ChecksumFile)) {
    throw "Checksum file not found: $ChecksumFile"
}

$origPath = $env:PATH
$origFfmpegEnv = $env:VMOTION_FFMPEG
$origFfprobeEnv = $env:VMOTION_FFPROBE
$tempRoot = Join-Path -Path $env:TEMP -ChildPath ("vmotion release verify " + $PID)
$results = New-Object 'System.Collections.Generic.List[string]'

try {
    # Gate 1: SHA-256 verification
    Write-Gate "Gate 1: Verifying SHA256SUMS.txt"
    $actualHash = (Get-FileHash -LiteralPath $ZipPath -Algorithm SHA256).Hash.ToLowerInvariant()
    $sumLines = Get-Content -LiteralPath $ChecksumFile
    $expectedHash = $null
    $leafZip = Split-Path -Path $ZipPath -Leaf
    foreach ($line in $sumLines) {
        if ($line -match '^\s*([0-9a-fA-F]{64})\s+\*?(.+?)\s*$') {
            if ($Matches[2] -eq $leafZip) {
                $expectedHash = $Matches[1].ToLowerInvariant()
                break
            }
        }
    }
    if (-not $expectedHash) {
        throw "No SHA256 entry found for '$leafZip' in $ChecksumFile"
    }
    if ($actualHash -ne $expectedHash) {
        throw "SHA256 mismatch! expected=$expectedHash actual=$actualHash"
    }
    Write-Host "  PASS SHA256 = $actualHash" -ForegroundColor Green
    $results.Add("SHA256: PASS ($actualHash)")

    # Gate 2: Extract to isolated path with spaces
    Write-Gate "Gate 2: Extracting archive to isolated temp folder (with spaces)"
    if (Test-Path -LiteralPath $tempRoot) {
        Remove-Item -LiteralPath $tempRoot -Recurse -Force
    }
    New-Item -ItemType Directory -Path $tempRoot -Force | Out-Null

    $extractDir = Join-Path -Path $tempRoot -ChildPath 'extracted'
    $workOutDir = Join-Path -Path $tempRoot -ChildPath 'outputs'
    New-Item -ItemType Directory -Path $extractDir -Force | Out-Null
    New-Item -ItemType Directory -Path $workOutDir -Force | Out-Null

    Add-Type -AssemblyName 'System.IO.Compression.FileSystem'
    [System.IO.Compression.ZipFile]::ExtractToDirectory($ZipPath, $extractDir)

    $cliFile = Get-ChildItem -LiteralPath $extractDir -Recurse -Filter 'vmotion.exe' | Select-Object -First 1
    if (-not $cliFile) {
        throw "vmotion.exe not found inside extracted archive $extractDir"
    }
    $appRoot = $cliFile.Directory.FullName
    $cliExe = $cliFile.FullName
    $studioExe = Join-Path -Path $appRoot -ChildPath 'vmotion-studio.exe'
    $bundledFfprobe = Join-PathParts @($appRoot, 'bin', 'ffprobe.exe')
    $bundledFfmpeg = Join-PathParts @($appRoot, 'bin', 'ffmpeg.exe')

    if (-not (Test-Path -LiteralPath $studioExe)) {
        throw "vmotion-studio.exe missing from extracted archive at $appRoot"
    }
    Write-Host "  Extracted app root: $appRoot"

    # Gate 3: Strip external FFmpeg/FFprobe from PATH & env
    Write-Gate "Gate 3: Isolating PATH (stripping external FFmpeg/FFprobe)"
    $filteredPathEntries = New-Object 'System.Collections.Generic.List[string]'
    foreach ($entry in ($origPath -split ';')) {
        $cleanEntry = $entry.Trim().Trim('"')
        if (-not $cleanEntry) { continue }
        $hasExternalFf = (Test-PathSafe -Path (Join-Path -Path $cleanEntry -ChildPath 'ffmpeg.exe')) -or
                         (Test-PathSafe -Path (Join-Path -Path $cleanEntry -ChildPath 'ffprobe.exe'))
        if (-not $hasExternalFf) {
            $filteredPathEntries.Add($cleanEntry)
        }
    }
    $env:PATH = ($filteredPathEntries -join ';')
    Remove-Item -Path 'Env:VMOTION_FFMPEG' -ErrorAction SilentlyContinue
    Remove-Item -Path 'Env:VMOTION_FFPROBE' -ErrorAction SilentlyContinue

    if (Get-Command -Name 'ffmpeg' -ErrorAction SilentlyContinue) {
        throw "Failed to strip external ffmpeg from PATH!"
    }
    Write-Host "  PASS External ffmpeg stripped from PATH" -ForegroundColor Green

    # Gate 4: CLI --version & doctor
    Write-Gate "Gate 4: Verifying vmotion.exe --version and doctor"
    $verRes = Invoke-CliCapture -Exe $cliExe -Arguments @('--version')
    if ($verRes.ExitCode -ne 0) {
        throw "vmotion --version failed (exit $($verRes.ExitCode)): $($verRes.StdErr)"
    }
    if ($verRes.StdOut -notmatch [regex]::Escape($Version)) {
        throw "vmotion --version output '$($verRes.StdOut.Trim())' did not contain '$Version'"
    }
    Write-Host "  Version: $($verRes.StdOut.Trim())"

    $docRes = Invoke-CliCapture -Exe $cliExe -Arguments @('doctor')
    if ($docRes.ExitCode -ne 0) {
        throw "vmotion doctor failed (exit $($docRes.ExitCode)): $($docRes.StdErr)"
    }
    if (Test-Path -LiteralPath $bundledFfmpeg) {
        $normDoc = (($docRes.StdOut -replace '\\\\', '\') -replace '/', '\').ToLowerInvariant()
        $expectedBinDir = (Join-Path -Path $appRoot -ChildPath 'bin').ToLowerInvariant()
        if (($normDoc -notmatch 'ffmpeg') -or (-not $normDoc.Contains($expectedBinDir))) {
            throw "vmotion doctor did not resolve bundled ffmpeg under '$expectedBinDir': $($docRes.StdOut)"
        }
    }
    Write-Host "  PASS vmotion doctor succeeded under clean PATH" -ForegroundColor Green
    $results.Add("CLI --version & doctor: PASS")

    # Gate 5: Validate / Sample / Audit / Render bundled examples
    Write-Gate "Gate 5: Verifying bundled examples (validate, sample, audit, render, ffprobe)"
    $examplesDir = Join-Path -Path $appRoot -ChildPath 'examples'
    $examples = Find-BundledExamples -ExamplesDir $examplesDir
    if ($examples.Count -eq 0) {
        throw "No bundled examples found under $examplesDir"
    }

    $exIdx = 0
    foreach ($exPath in $examples) {
        $exIdx++
        $exName = [System.IO.Path]::GetFileNameWithoutExtension($exPath)
        $parentName = Split-Path -Path (Split-Path -Path $exPath -Parent) -Leaf
        if ($parentName -ne 'examples') {
            $exName = "$parentName-$exName"
        }
        $safeName = ($exName -replace '[^A-Za-z0-9_-]', '_')
        Write-Host "  [$exIdx/$($examples.Count)] $exPath"

        # 5a. validate
        $val = Invoke-CliCapture -Exe $cliExe -Arguments @('validate', $exPath)
        if ($val.ExitCode -ne 0) {
            throw "validate failed for $exPath (exit $($val.ExitCode)): $($val.StdOut) $($val.StdErr)"
        }

        # 5b. sample contact sheet
        $sheetPng = Join-Path -Path $workOutDir -ChildPath "$safeName-sheet.png"
        $smp = Invoke-CliCapture -Exe $cliExe -Arguments @('sample', $exPath, '--every-section', '--cols', '4', '-o', $sheetPng)
        if ($smp.ExitCode -ne 0) {
            throw "sample failed for $exPath (exit $($smp.ExitCode)): $($smp.StdOut) $($smp.StdErr)"
        }
        Assert-PngFile -Path $sheetPng

        # 5c. audit + determinism_max_diff == 0
        $aud = Invoke-CliCapture -Exe $cliExe -Arguments @('audit', $exPath)
        if ($aud.ExitCode -ne 0) {
            throw "audit failed for $exPath (exit $($aud.ExitCode)): $($aud.StdOut) $($aud.StdErr)"
        }
        $audJson = $aud.StdOut | ConvertFrom-Json
        $detDiff = Get-JsonProp -Obj $audJson -Name 'determinism_max_diff'
        if ($null -eq $detDiff) {
            throw "audit JSON missing determinism_max_diff for $exPath"
        }
        if ([int]$detDiff -ne 0) {
            throw "Non-zero determinism_max_diff ($detDiff) for $exPath"
        }

        # 5d. render short deterministic clip & verify via bundled ffprobe
        $mp4Out = Join-Path -Path $workOutDir -ChildPath "$safeName.mp4"
        $rnd = Invoke-CliCapture -Exe $cliExe -Arguments @('render', $exPath, '-o', $mp4Out, '--speed', 'fast', '--range', '0..2')
        if ($rnd.ExitCode -ne 0) {
            throw "render failed for $exPath (exit $($rnd.ExitCode)): $($rnd.StdOut) $($rnd.StdErr)"
        }
        if (-not (Test-Path -LiteralPath $mp4Out) -or ((Get-Item -LiteralPath $mp4Out).Length -lt 1024)) {
            throw "Rendered MP4 missing or too small: $mp4Out"
        }
        if (Test-Path -LiteralPath $bundledFfprobe) {
            $probe = Invoke-CliCapture -Exe $bundledFfprobe -Arguments @('-v', 'error', '-select_streams', 'v:0', '-show_entries', 'stream=codec_name,width,height', '-of', 'json', $mp4Out)
            if ($probe.ExitCode -ne 0) {
                throw "Bundled ffprobe failed on $mp4Out : $($probe.StdErr)"
            }
            $probeObj = $probe.StdOut | ConvertFrom-Json
            $streamsVal = Get-JsonProp -Obj $probeObj -Name 'streams'
            if (@($streamsVal).Count -lt 1) {
                throw "Bundled ffprobe found 0 video streams in $mp4Out"
            }
        }

        # 5e. Domain-specific lossless interchange smoke checks
        if ($exPath.ToLowerInvariant().EndsWith('.vm3d.json')) {
            $glbOut = Join-Path -Path $workOutDir -ChildPath "$safeName.glb"
            $exp = Invoke-CliCapture -Exe $cliExe -Arguments @('export', $exPath, '--format', 'glb', '-o', $glbOut)
            if ($exp.ExitCode -ne 0) {
                throw "GLB export failed for $exPath : $($exp.StdErr)"
            }
            Assert-MagicBytes -Path $glbOut -Magic ([byte[]]@(0x67, 0x6C, 0x54, 0x46)) -Label 'glTF 2.0 (.glb)'
        }
        elseif ($exPath.ToLowerInvariant().EndsWith('.vmmusic.json')) {
            $midOut = Join-Path -Path $workOutDir -ChildPath "$safeName.mid"
            $exp = Invoke-CliCapture -Exe $cliExe -Arguments @('export', $exPath, '--format', 'midi', '-o', $midOut)
            if ($exp.ExitCode -ne 0) {
                throw "MIDI export failed for $exPath : $($exp.StdErr)"
            }
            Assert-MagicBytes -Path $midOut -Magic ([byte[]]@(0x4D, 0x54, 0x68, 0x64)) -Label 'Standard MIDI (.mid)'
        }
    }
    Write-Host "  PASS All $($examples.Count) bundled example(s) passed validate/sample/audit(diff=0)/render/ffprobe" -ForegroundColor Green
    $results.Add("Examples ($($examples.Count)): PASS (determinism_max_diff == 0)")

    # Gate 6: External Stdio Compact MCP Smoke Check
    Write-Gate "Gate 6: External Stdio JSON-RPC 2.0 Compact MCP smoke check"
    $mcpInfo = Test-McpStdioSmoke -CliExe $cliExe
    Write-Host "  PASS MCP '$($mcpInfo.ServerName)': $($mcpInfo.ToolCount) tools ($($mcpInfo.ToolsBytes) bytes < 4096), schema_reference(overview)=$($mcpInfo.SchemaBytes) bytes" -ForegroundColor Green
    $results.Add("Compact MCP: PASS ($($mcpInfo.ToolCount) tools, $($mcpInfo.ToolsBytes) B)")

    # Gate 7: Hybrid Native Desktop Studio Smoke Test + Screenshot
    if (-not $SkipStudioSmoke) {
        Write-Gate "Gate 7: Native Studio smoke test & screenshot"
        $studioPng = Join-Path -Path $workOutDir -ChildPath 'studio-smoke.png'
        $st = Invoke-CliCapture -Exe $studioExe -Arguments @('--smoke-test', '--screenshot', $studioPng) -TimeoutMs 30000
        if ($st.ExitCode -ne 0) {
            throw "vmotion-studio --smoke-test failed (exit $($st.ExitCode)): $($st.StdOut) $($st.StdErr)"
        }
        Assert-PngFile -Path $studioPng -MinBytes 1024
        $pngSizeKb = [math]::Round(((Get-Item -LiteralPath $studioPng).Length / 1KB), 1)
        Write-Host "  PASS Studio smoke screenshot captured ($pngSizeKb KB): $studioPng" -ForegroundColor Green
        $results.Add("Studio Smoke: PASS ($pngSizeKb KB PNG)")
    }
    else {
        $results.Add("Studio Smoke: SKIPPED (-SkipStudioSmoke)")
    }

    Write-Host ""
    Write-Host "============================================================" -ForegroundColor Green
    Write-Host "ALL RELEASE VERIFICATION GATES PASSED ($zipName)" -ForegroundColor Green
    Write-Host "============================================================" -ForegroundColor Green
    foreach ($r in $results) {
        Write-Host "  * $r"
    }
}
finally {
    $env:PATH = $origPath
    if ($null -ne $origFfmpegEnv) {
        $env:VMOTION_FFMPEG = $origFfmpegEnv
    }
    if ($null -ne $origFfprobeEnv) {
        $env:VMOTION_FFPROBE = $origFfprobeEnv
    }
    if (-not $KeepTemp -and (Test-Path -LiteralPath $tempRoot)) {
        Remove-Item -LiteralPath $tempRoot -Recurse -Force -ErrorAction SilentlyContinue
    }
    elseif ($KeepTemp -and (Test-Path -LiteralPath $tempRoot)) {
        Write-Host "Kept temporary verification folder (-KeepTemp): $tempRoot" -ForegroundColor Yellow
    }
}
