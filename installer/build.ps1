param(
  [Parameter(Mandatory)] [string] $Binary,
  [string] $OutputDirectory = (Join-Path $PSScriptRoot '../target/distribution')
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

$version = '6.7.3'
$tools = Join-Path $PSScriptRoot '../target/tools'
$compilerDirectory = Join-Path $tools "inno-setup-$version"
$compiler = Join-Path $compilerDirectory 'ISCC.exe'
New-Item -ItemType Directory -Path $tools, $OutputDirectory -Force | Out-Null
if (!(Test-Path -LiteralPath $compiler)) {
  $distribution = Join-Path $tools "innosetup-$version.exe"
  if (!(Test-Path -LiteralPath $distribution)) {
    Invoke-WebRequest -Uri 'https://github.com/jrsoftware/issrc/releases/download/is-6_7_3/innosetup-6.7.3.exe' -OutFile $distribution
  }
  $expected = '9c73c3bae7ed48d44112a0f48e66742c00090bdb5bef71d9d3c056c66e97b732'
  if ((Get-FileHash -LiteralPath $distribution).Hash -ne $expected) {
    throw 'The Inno Setup package digest does not match'
  }
  $installation = Start-Process -FilePath $distribution -ArgumentList '/PORTABLE=1', '/CURRENTUSER', '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', "/DIR=`"$compilerDirectory`"" -WindowStyle Hidden -Wait -PassThru
  if ($installation.ExitCode -ne 0 -or !(Test-Path -LiteralPath $compiler)) {
    throw 'Could not extract the Inno Setup compiler'
  }
}

$binaryPath = (Resolve-Path -LiteralPath $Binary).Path
$outputPath = (Resolve-Path -LiteralPath $OutputDirectory).Path
$versionLog = [System.IO.Path]::GetTempFileName()
try {
  $process = Start-Process -FilePath $binaryPath -ArgumentList '--version' -WindowStyle Hidden -Wait -PassThru -RedirectStandardOutput $versionLog
  $appVersion = (Get-Content -LiteralPath $versionLog -Raw).Trim()
  if ($process.ExitCode -ne 0 -or $appVersion -notmatch '^\d+\.\d+\.\d+$') {
    throw 'Could not read a release version from the executable'
  }
} finally {
  Remove-Item -LiteralPath $versionLog
}

$defines = @("/DCinephileVersion=$appVersion", "/DCinephileBinary=$binaryPath")
$loader = Join-Path (Split-Path -Parent $binaryPath) 'WebView2Loader.dll'
if (Test-Path -LiteralPath $loader) {
  $defines += "/DWebViewLoader=$loader"
}
& $compiler "/O$outputPath" @defines (Join-Path $PSScriptRoot 'cinephile.iss')
