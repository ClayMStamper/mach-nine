# Builds target\installer\MachNine-Setup.exe and tries it out in a folder of its own.
# Needs Rust and nothing else: the C# compiler is part of Windows.
$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..')
$flags = $env:RUSTFLAGS
try {
  $version = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "(\d+\.\d+\.\d+)"').Groups[1].Value
  if (-not $version) { throw 'No version in Cargo.toml' }
  $out = Join-Path $PWD 'target\installer'
  # The C runtime goes in: a PC without Visual Studio may not have it.
  $env:RUSTFLAGS = '-C target-feature=+crt-static'
  cargo build --release --locked --bins --target-dir $out
  if ($LASTEXITCODE) { throw 'The programs could not be built' }

  Set-Content "$out\version.cs" "[assembly: System.Reflection.AssemblyVersion(`"$version.0`")]"
  $csc = "$env:SystemRoot\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
  $common = '/nologo', '/target:winexe', '/platform:x64', '/optimize+', '/codepage:65001', '/warnaserror+',
    '/r:System.IO.Compression.dll', '/r:System.IO.Compression.FileSystem.dll', '/r:Microsoft.CSharp.dll',
    '/win32icon:assets\mach9.ico'
  & $csc @common /define:REMOVE "/out:$out\Uninstall.exe" installer\Setup.cs "$out\version.cs"
  if ($LASTEXITCODE) { throw 'The uninstaller could not be built' }

  Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
  [IO.File]::Delete("$out\payload.zip")
  $zip = [IO.Compression.ZipFile]::Open("$out\payload.zip", 'Create')
  try {
    foreach ($file in @(
        @("$out\release\mach9.exe", 'mach9.exe'), @("$out\release\mach9-app.exe", 'mach9-app.exe'),
        @("$out\Uninstall.exe", 'Uninstall.exe'), @("$PWD\LICENSE", 'LICENSE.txt'),
        @("$PWD\skills\mach-nine\SKILL.md", 'skills/mach-nine/SKILL.md'))) {
      [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $file[0], $file[1], 'Optimal')
    }
  } finally { $zip.Dispose() }
  & $csc @common "/resource:$out\payload.zip,payload" "/out:$out\MachNine-Setup.exe" installer\Setup.cs "$out\version.cs"
  if ($LASTEXITCODE) { throw 'The installer could not be built' }

  $try = Start-Process "$out\MachNine-Setup.exe" '--try' -PassThru -Wait -RedirectStandardError "$out\try.log"
  if ($try.ExitCode) { throw "The installer does not work: $(Get-Content "$out\try.log" -Raw)" }
  Get-Item "$out\MachNine-Setup.exe" | Select-Object FullName, Length
} finally {
  $env:RUSTFLAGS = $flags
  Pop-Location
}
