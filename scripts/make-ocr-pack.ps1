param(
    [Parameter(Mandatory = $true)][string]$TesseractDir,
    [string]$Out = "flowly-ocr-vi.zip",
    [string]$TrainedDataDir
)

# Build a Flowly optional OCR pack (.zip) from a local Tesseract install for
# Windows. Flowly installs/removes this zip on its own; see docs/ocr-pack.md.

$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem

$root = (Resolve-Path -LiteralPath $TesseractDir).Path
$exe = Join-Path $root "tesseract.exe"
if (-not (Test-Path -LiteralPath $exe)) {
    throw "tesseract.exe not found in $root"
}
$tessdata = if ($TrainedDataDir) {
    (Resolve-Path -LiteralPath $TrainedDataDir).Path
} else {
    Join-Path $root "tessdata"
}
$vie = Join-Path $tessdata "vie.traineddata"
if (-not (Test-Path -LiteralPath $vie)) {
    throw "vie.traineddata not found in $tessdata"
}

$outPath = [System.IO.Path]::GetFullPath($Out)
$outDir = Split-Path -Parent $outPath
if ($outDir -and -not (Test-Path -LiteralPath $outDir)) {
    New-Item -ItemType Directory -Force -Path $outDir | Out-Null
}
if (Test-Path -LiteralPath $outPath) {
    Remove-Item -LiteralPath $outPath
}

function Add-ZipFile {
    param([string]$File, [string]$EntryName)
    [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
        $zip, $File, $EntryName, [System.IO.Compression.CompressionLevel]::Optimal
    ) | Out-Null
}

$zip = [System.IO.Compression.ZipFile]::Open($outPath, [System.IO.Compression.ZipArchiveMode]::Create)
try {
    Add-ZipFile -File $exe -EntryName "tesseract.exe"
    Get-ChildItem -LiteralPath $root -Filter "*.dll" -File | ForEach-Object {
        Add-ZipFile -File $_.FullName -EntryName $_.Name
    }
    foreach ($name in @("vie.traineddata", "eng.traineddata", "osd.traineddata")) {
        $file = Join-Path $tessdata $name
        if (Test-Path -LiteralPath $file) {
            Add-ZipFile -File $file -EntryName "tessdata/$name"
        }
    }
} finally {
    $zip.Dispose()
}

$length = (Get-Item -LiteralPath $outPath).Length
Write-Host ("Wrote {0} ({1:N0} bytes)" -f $outPath, $length)
