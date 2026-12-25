# Unpack the Windows download, start the app, check that its window really draws and save a
# picture of it. The Windows twin of smoke-test.py.
# Usage: packaging\smoke-test.ps1 <zip> <output folder> [<drivers folder>]
# GitLab's Windows machine is a Server Core with no graphics card and no opengl32.dll, so the
# drivers folder brings a software one (Mesa), for this test only. It draws with OpenGL: the test
# runs without a desktop, where Windows refuses the window copy that Mesa's Vulkan needs. The app
# itself starts with Vulkan or DirectX 12, so try a release on a real PC as well.
param([string]$Zip, [string]$Out, [string]$Drivers)
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$dir = Join-Path $env:TEMP "bang-on-smoke"
Expand-Archive $Zip $dir -Force
$exe = Join-Path $dir "Bang On Pro.exe"
$port = 9886
if ($Drivers) {
  Copy-Item (Join-Path $Drivers "*.dll") $dir
  $env:WGPU_BACKEND = "gl"
}
$v = (Get-Item $exe).VersionInfo
Write-Output "$($v.ProductName) $($v.ProductVersion) - $($v.FileDescription)"
$bytes = New-Object byte[] 32
[Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($bytes)
$token = -join ($bytes | ForEach-Object { $_.ToString("x2") })
$env:FILMCRAFT_CONTROL_TOKEN = $token
$data = Join-Path $dir "data"
$app = Start-Process $exe -PassThru -ArgumentList "--empty", "--data-dir", "`"$data`"", "--control", $port `
  -RedirectStandardError "$Out\windows.log" -RedirectStandardOutput "$Out\windows.out.log"
$null = $app.Handle   # keeps ExitCode readable after the app ends

function Call($method, $params) {
  $c = New-Object Net.Sockets.TcpClient("127.0.0.1", $port)
  try {
    $c.ReceiveTimeout = 70000
    $s = $c.GetStream()
    $line = (@{ id = 1; token = $token; method = $method; params = $params } | ConvertTo-Json -Compress) + "`n"
    $b = [Text.Encoding]::UTF8.GetBytes($line)
    $s.Write($b, 0, $b.Length)
    $reply = (New-Object IO.StreamReader($s)).ReadLine() | ConvertFrom-Json
    if (-not $reply.ok) { throw "${method}: $($reply.error)" }
  } finally { $c.Close() }
}

$problem = $null
try {
  $deadline = (Get-Date).AddSeconds(150)
  while ($true) {
    if ($app.HasExited) { throw "the app stopped by itself, exit code $($app.ExitCode)" }
    try { Call "ui.inspect" @{}; break } catch {
      if ((Get-Date) -gt $deadline) { throw "the app never answered: $_" }
      Start-Sleep 1
    }
  }
  Start-Sleep 5
  $picture = Join-Path $Out "windows.png"
  Call "ui.screenshot" @{ path = $picture }
  Start-Sleep 5
  if ($app.HasExited) { throw "the app stopped after opening, exit code $($app.ExitCode)" }
  $size = (Get-Item $picture).Length
  if ($size -lt 10000) { throw "the window looks empty: the picture is only $size bytes" }
  Write-Output "OK: the window opened and drew itself ($size byte picture)"
} catch { $problem = $_ } finally {
  if (-not $app.HasExited) { $app.Kill(); $app.WaitForExit() }
  Get-Content "$Out\windows.log", "$Out\windows.out.log" -Tail 40
}
if ($problem) { Write-Output "FAILED: $problem"; exit 1 }
