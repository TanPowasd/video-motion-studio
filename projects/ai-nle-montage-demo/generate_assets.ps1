<#
.SYNOPSIS
    Generates lightweight, deterministic stylized source clips (< 1 MB total) for ai-nle-montage-demo.
.DESCRIPTION
    Windows PowerShell 5.1 compatible generator using FFmpeg lavfi filters:
    - assets/clip_a.mp4      : 1280x720 30fps 4.0s cool sapphire-teal kinetic architectural plate
    - assets/clip_b.mp4      : 1280x720 30fps 4.0s warm amber-crimson kinetic studio plate
    - assets/greenscreen.mp4 : 1280x720 30fps 3.6s studio #00D800 green screen with animated emblem
    - assets/bed_a.ogg       : 48kHz stereo 4.0s cool synth bed (Symphonia-native Vorbis)
    - assets/bed_b.ogg       : 48kHz stereo 4.0s warm synth swell for J-Cut audio pre-lap
#>
[CmdletBinding()]
param(
    [switch]$Force
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$assetsDir = Join-Path -Path $PSScriptRoot -ChildPath 'assets'
if (-not (Test-Path -LiteralPath $assetsDir)) {
    New-Item -ItemType Directory -Path $assetsDir -Force | Out-Null
}

function Invoke-Ffmpeg {
    param([string[]]$ArgsList)
    & ffmpeg -hide_banner -loglevel error -y @ArgsList
    if ($LASTEXITCODE -ne 0) {
        throw "ffmpeg failed with exit code $LASTEXITCODE"
    }
}

$clipA = Join-Path $assetsDir 'clip_a.mp4'
$clipB = Join-Path $assetsDir 'clip_b.mp4'
$green = Join-Path $assetsDir 'greenscreen.mp4'
$bedA  = Join-Path $assetsDir 'bed_a.ogg'
$bedB  = Join-Path $assetsDir 'bed_b.ogg'

if ($Force -or -not (Test-Path -LiteralPath $clipA)) {
    Write-Host "Generating clip_a.mp4 (cool architectural sapphire/teal motion plate)..."
    # Render smoothly at 640x360 with rich per-pixel lighting then upscale crisply to 1280x720
    $vfA = "geq=r='clip(18+46*sin((X+Y*0.65)*0.012-T*2.2)+36*exp(-pow((Y-180+sin(T*1.6)*65)/58,2)),0,255)':g='clip(46+78*sin((X*0.85-Y*0.4)*0.011+T*1.9)+95*exp(-pow((Y-180+sin(T*1.6)*65)/54,2)),0,255)':b='clip(88+92*cos((X*0.7+Y*0.5)*0.010-T*1.5)+120*exp(-pow((Y-180+sin(T*1.6)*65)/66,2)),0,255)',scale=1280:720:flags=bicubic,drawgrid=w=80:h=80:t=1:c=0x7DD3FC@0.22,drawbox=x=64:y=56:w=1152:h=608:color=0x38BDF8@0.35:t=2,drawbox=x='mod(floor(t*360),1060)+64':y=108:w=120:h=8:color=0xE0F2FE@0.85:t=fill,drawbox=x='1100-mod(floor(t*280),980)':y=598:w=110:h=8:color=0x22D3EE@0.85:t=fill,format=yuv420p"
    Invoke-Ffmpeg @(
        '-f', 'lavfi', '-i', 'color=c=black:s=640x360:r=30:d=3.6',
        '-vf', $vfA,
        '-c:v', 'libx264', '-preset', 'slow', '-crf', '29', '-g', '30', '-pix_fmt', 'yuv420p', '-movflags', '+faststart', '-an',
        $clipA
    )
}

if ($Force -or -not (Test-Path -LiteralPath $clipB)) {
    Write-Host "Generating clip_b.mp4 (warm amber-crimson kinetic studio plate)..."
    $vfB = "geq=r='clip(78+105*sin((X*0.75-Y*0.6)*0.012+T*2.5)+96*exp(-pow((X-320-sin(T*1.8)*140)/95,2)),0,255)':g='clip(34+58*cos((X*0.5+Y*0.8)*0.011-T*2.0)+72*exp(-pow((X-320-sin(T*1.8)*140)/85,2)),0,255)':b='clip(44+44*sin((X*0.6+Y*0.5)*0.013+T*1.6),0,255)',scale=1280:720:flags=bicubic,drawgrid=w=80:h=80:t=1:c=0xFDE68A@0.20,drawbox=x=64:y=56:w=1152:h=608:color=0xFB7185@0.42:t=2,drawbox=x='64+mod(floor(t*420),1040)':y=96:w=96:h=528:color=0xFEF3C7@0.12:t=fill,drawbox=x='1080-mod(floor(t*320),960)':y=604:w=140:h=8:color=0xF59E0B@0.90:t=fill,format=yuv420p"
    Invoke-Ffmpeg @(
        '-f', 'lavfi', '-i', 'color=c=black:s=640x360:r=30:d=3.6',
        '-vf', $vfB,
        '-c:v', 'libx264', '-preset', 'slow', '-crf', '29', '-g', '30', '-pix_fmt', 'yuv420p', '-movflags', '+faststart', '-an',
        $clipB
    )
}

if ($Force -or -not (Test-Path -LiteralPath $green)) {
    Write-Host "Generating greenscreen.mp4 (studio #00D800 green screen with animated cyber-emblem)..."
    # Crisp non-green subject (obsidian #121622 + titanium #F1F5F9 + crimson #E11D48 + amber #F59E0B) on pure #00D800 green
    $vfG = "drawbox=x='440+floor(sin(t*3.14159)*42)':y='180+floor(cos(t*2.4)*18)':w=400:h=360:color=0x121622:t=fill,drawbox=x='440+floor(sin(t*3.14159)*42)':y='180+floor(cos(t*2.4)*18)':w=400:h=360:color=0xF8FAFC:t=8,drawbox=x='472+floor(sin(t*3.14159)*42)':y='212+floor(cos(t*2.4)*18)':w=336:h=296:color=0xE11D48:t=5,drawbox=x='520+floor(sin(t*3.14159)*42)':y='264+floor(cos(t*2.4)*18)':w=240:h=130:color=0xE11D48:t=fill,drawbox=x='546+floor(sin(t*3.14159)*42)':y='290+floor(cos(t*2.4)*18)':w=188:h=78:color=0xF8FAFC:t=fill,drawbox=x='576+floor(sin(t*3.14159)*42)':y='314+floor(cos(t*2.4)*18)':w=128:h=30:color=0x121622:t=fill,drawbox=x='496+floor(sin(t*3.14159)*42)':y='426+floor(cos(t*2.4)*18)':w='80+floor(abs(sin(t*4.5))*208)':h=22:color=0xF59E0B:t=fill,drawbox=x='496+floor(sin(t*3.14159)*42)':y='464+floor(cos(t*2.4)*18)':w=288:h=10:color=0xCBD5E1:t=fill,format=yuv420p"
    Invoke-Ffmpeg @(
        '-f', 'lavfi', '-i', 'color=c=0x00D800:s=1280x720:r=30:d=3.6',
        '-vf', $vfG,
        '-c:v', 'libx264', '-preset', 'slow', '-crf', '22', '-g', '30', '-pix_fmt', 'yuv420p', '-movflags', '+faststart', '-an',
        $green
    )
}

if ($Force -or -not (Test-Path -LiteralPath $bedA)) {
    Write-Host "Generating bed_a.ogg (cool minor-9th synth bed)..."
    # Deterministic A-minor-9th warm pulsing harmonic bed (220Hz, 261.63Hz, 329.63Hz, 493.88Hz)
    $exprA = "0.24*(0.55+0.45*sin(2*PI*2*t))*(sin(2*PI*110*t)+0.65*sin(2*PI*220*t)+0.45*sin(2*PI*261.63*t)+0.35*sin(2*PI*329.63*t)+0.22*sin(2*PI*493.88*t))|0.24*(0.55+0.45*cos(2*PI*2*t))*(sin(2*PI*110*t)+0.65*sin(2*PI*220.4*t)+0.45*sin(2*PI*261.9*t)+0.35*sin(2*PI*330.1*t)+0.22*sin(2*PI*494.4*t))"
    Invoke-Ffmpeg @(
        '-f', 'lavfi', '-i', "aevalsrc=$exprA`:s=48000:d=4.0",
        '-c:a', 'libvorbis', '-q:a', '3',
        $bedA
    )
}

if ($Force -or -not (Test-Path -LiteralPath $bedB)) {
    Write-Host "Generating bed_b.ogg (warm major-7th J-Cut synth swell)..."
    # Deterministic F-major-7th warm uplifting bed (174.61Hz, 220Hz, 261.63Hz, 329.63Hz, 440Hz)
    $exprB = "0.24*(0.60+0.40*sin(2*PI*4*t))*(sin(2*PI*87.31*t)+0.60*sin(2*PI*174.61*t)+0.50*sin(2*PI*261.63*t)+0.42*sin(2*PI*329.63*t)+0.28*sin(2*PI*440*t))|0.24*(0.60+0.40*cos(2*PI*4*t))*(sin(2*PI*87.31*t)+0.60*sin(2*PI*175.0*t)+0.50*sin(2*PI*262.1*t)+0.42*sin(2*PI*330.2*t)+0.28*sin(2*PI*440.6*t))"
    Invoke-Ffmpeg @(
        '-f', 'lavfi', '-i', "aevalsrc=$exprB`:s=48000:d=4.0",
        '-c:a', 'libvorbis', '-q:a', '3',
        $bedB
    )
}

$files = Get-ChildItem -LiteralPath $assetsDir -File | Sort-Object Name
$totalKb = [math]::Round((($files | Measure-Object Length -Sum).Sum / 1KB), 1)
Write-Host "Generated assets in $assetsDir (total: $totalKb KB):"
foreach ($f in $files) {
    Write-Host ("  - {0,-18} {1,7:N1} KB" -f $f.Name, ($f.Length / 1KB))
}
