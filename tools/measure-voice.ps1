# Windows. Use -Prepare once to fetch pinned recognition models into .local/speech.
# All later runs are offline. SAPI writes only to disposable files, never a speaker.
[CmdletBinding()]
param(
    [switch]$Prepare,
    [switch]$AllowModelMirror,
    [switch]$Regenerate,
    [switch]$DebugBuild
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$savedPath, $savedHome, $savedFxc = $env:PATH, $env:CARGO_HOME, $env:GPUI_FXC_PATH
$savedMirror = $env:VIDERON_ALLOW_MODEL_MIRROR
$savedPrepare, $savedTest = $env:VIDERON_PREPARE_SYNTHETIC_SPEECH, $env:VIDERON_TEST_SYNTHETIC_SPEECH

function New-SpeechFixture([string]$Path, [string]$Name, [string]$Text) {
    if (!$Regenerate -and (Test-Path -LiteralPath $Path -PathType Leaf)) { return }
    $voice = New-Object -ComObject SAPI.SpVoice
    $voices = $voice.GetVoices()
    $selected = $null
    for ($i = 0; $i -lt $voices.Count; $i++) {
        $token = $voices.Item($i)
        if ($token.GetDescription() -like "*$Name*") {
            $selected = $token
            break
        }
    }
    if (!$selected) { throw "Windows SAPI voice '$Name' missing. Install the voice or provide $Path." }
    $voice.Voice = $selected
    $voice.Rate = -1
    $file = New-Object -ComObject SAPI.SpFileStream
    $file.Format.Type = 18 # SAFT16kHz16BitMono
    $temp = "$Path.$([guid]::NewGuid()).wav"
    try {
        $file.Open($temp, 3, $false)
        try {
            $voice.AudioOutputStream = $file
            [void]$voice.Speak($Text, 0)
        } finally {
            $file.Close()
        }
        Move-Item -LiteralPath $temp -Destination $Path -Force
    } finally {
        if (Test-Path -LiteralPath $temp) { Remove-Item -LiteralPath $temp }
    }
}

function Invoke-SpeechFixture([string]$TestName) {
    $profileArgs = @(if (!$DebugBuild) { '--release' })
    cargo test --offline --locked --lib @profileArgs '--' "voice::real_test::$TestName" --exact --ignored --nocapture --test-threads=1
    if ($LASTEXITCODE) { throw "Speech test failed ($TestName)." }
}

Push-Location -LiteralPath $root
try {
    if (Test-Path -LiteralPath '.local\rust\bin\cargo.exe') {
        $env:PATH = "$root\.local\rust\bin;$savedPath"
        $env:CARGO_HOME = "$root\.local\cargo"
    }
    if (!$env:GPUI_FXC_PATH -and (Test-Path -LiteralPath '.local\gpui-shader.exe')) {
        $env:GPUI_FXC_PATH = "$root\.local\gpui-shader.exe"
    }
    $dir = (New-Item -ItemType Directory -Force -Path "$root\.local\speech").FullName
    New-SpeechFixture "$dir\ru.wav" 'Irina' 'Один два три четыре пять. Сегодня хорошая погода. Завтра нужно купить молоко и хлеб.'
    New-SpeechFixture "$dir\en.wav" 'David' 'One two three four five. Today is a very good day. We need to buy milk and bread tomorrow.'
    if ($Prepare) {
        $env:VIDERON_PREPARE_SYNTHETIC_SPEECH = $dir
        # Only the explicit switch permits a second source for Vosk model data.
        $env:VIDERON_ALLOW_MODEL_MIRROR = if ($AllowModelMirror) { '1' } else { $null }
        Invoke-SpeechFixture 'prepare_speech_fixture'
    }
    $env:VIDERON_TEST_SYNTHETIC_SPEECH = $dir
    Invoke-SpeechFixture 'decode_speech_fixture'
} finally {
    $env:VIDERON_ALLOW_MODEL_MIRROR = $savedMirror
    $env:VIDERON_PREPARE_SYNTHETIC_SPEECH = $savedPrepare
    $env:VIDERON_TEST_SYNTHETIC_SPEECH = $savedTest
    $env:PATH, $env:CARGO_HOME, $env:GPUI_FXC_PATH = $savedPath, $savedHome, $savedFxc
    Pop-Location
}
