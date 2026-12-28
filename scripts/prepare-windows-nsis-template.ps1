<#
Prepares the pinned Tauri NSIS template with the oats WiX-to-NSIS migration fix.

Tauri 2.13.1 checks $INSTDIR after successfully uninstalling a legacy WiX/MSI
package. When a separate NSIS installation also exists, $INSTDIR points at that
installation and the migration is falsely reported as an uninstall failure.
The patched check only verifies the old executable path for NSIS-to-NSIS
replacement; WiX/MSI migration relies on the uninstaller exit code.

That check lives in pages\reinstall.nsh, which installer.nsi includes. The
bundler always writes its own embedded copy of that file next to the rendered
template, so it cannot be overridden on disk. The patched page is inlined into
the custom template in place of the !include instead. The page becomes part of
a Handlebars template that way, so it must not contain "{{".
#>
param(
  [Parameter(Mandatory = $true)]
  [string]$OutputPath,
  # Local copies of the pinned upstream files, used instead of downloading.
  [string]$SourcePath,
  [string]$ReinstallPageSourcePath
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$expectedCliVersion = "2.13.1"
$sourceBaseUrl = "https://raw.githubusercontent.com/tauri-apps/tauri/tauri-cli-v$expectedCliVersion/crates/tauri-bundler/src/bundle/windows/nsis"
$templateSha256 = "E313B8AF98F5359F0008AEFF78138E3B29E905537D79A30F4C709EACCECF4C10"
$reinstallPageSha256 = "4657FE726A424158444F9C4E85E235F8B714F77F1B8AF78A02AEC6B74733D87E"
$cliPackagePath = Join-Path $PSScriptRoot "..\node_modules\@tauri-apps\cli\package.json"
$cliVersion = (Get-Content -LiteralPath $cliPackagePath -Raw | ConvertFrom-Json).version
if ($cliVersion -ne $expectedCliVersion) {
  throw "The pinned NSIS template targets Tauri CLI $expectedCliVersion, but $cliVersion is installed. Review and update this patch before building."
}

$output = [System.IO.Path]::GetFullPath($OutputPath)
$tempRoot = [System.IO.Path]::GetFullPath([System.IO.Path]::GetTempPath()).TrimEnd("\") + "\"
if (-not $output.StartsWith($tempRoot, [System.StringComparison]::OrdinalIgnoreCase)) {
  throw "The generated NSIS template must stay under the temporary directory."
}

$download = "$output.download"

function Get-PinnedSource {
  param(
    [Parameter(Mandatory = $true)]
    [string]$RelativeUrl,
    [Parameter(Mandatory = $true)]
    [string]$Sha256,
    [string]$LocalPath
  )

  if ($LocalPath) {
    $source = (Resolve-Path -LiteralPath $LocalPath).Path
    Copy-Item -LiteralPath $source -Destination $download -Force
  } else {
    Invoke-WebRequest -Uri "$sourceBaseUrl/$RelativeUrl" -OutFile $download
  }

  $actualHash = (Get-FileHash -LiteralPath $download -Algorithm SHA256).Hash
  if ($actualHash -ne $Sha256) {
    throw "Pinned Tauri NSIS source hash mismatch for ${RelativeUrl}: expected $Sha256, got $actualHash."
  }
  return [System.IO.File]::ReadAllText($download)
}

function Set-SingleBlock {
  param(
    [Parameter(Mandatory = $true)]
    [string]$Text,
    [Parameter(Mandatory = $true)]
    [string]$Old,
    [Parameter(Mandatory = $true)]
    [string]$New,
    [Parameter(Mandatory = $true)]
    [string]$Description
  )

  $count = ([regex]::Matches($Text, [regex]::Escape($Old))).Count
  if ($count -ne 1) {
    throw "Expected exactly one Tauri $Description, found $count."
  }
  return $Text.Replace($Old, $New)
}

try {
  $template = Get-PinnedSource `
    -RelativeUrl "installer.nsi" `
    -Sha256 $templateSha256 `
    -LocalPath $SourcePath
  $reinstallPage = Get-PinnedSource `
    -RelativeUrl "includes/pages/reinstall.nsh" `
    -Sha256 $reinstallPageSha256 `
    -LocalPath $ReinstallPageSourcePath

  $oldCheck = @'
    ${If} $UninstallExitCode <> 0
    ${OrIf} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
'@
  $oldCheck = $oldCheck.Replace("`r`n", "`n")
  $newCheck = @'
    ; A successful WiX/MSI uninstall is proven by its exit code. Only an NSIS
    ; replacement has an old executable path that this installer can verify.
    ${If} $WixUninstallKey == ""
    ${AndIf} ${FileExists} "$PreviousInstallDir\${MAINBINARYNAME}.exe"
      StrCpy $UninstallExitCode 2
    ${EndIf}
    ${If} $UninstallExitCode <> 0
'@
  $newCheck = $newCheck.Replace("`r`n", "`n")

  $patchedPage = Set-SingleBlock `
    -Text $reinstallPage `
    -Old $oldCheck `
    -New $newCheck `
    -Description "uninstall verification block"
  $patched = Set-SingleBlock `
    -Text $template `
    -Old '!include "pages\reinstall.nsh"' `
    -New $patchedPage `
    -Description "reinstall page include"

  [System.IO.File]::WriteAllText(
    $output,
    $patched,
    [System.Text.UTF8Encoding]::new($false)
  )
  Write-Output $output
} finally {
  Remove-Item -LiteralPath $download -Force -ErrorAction SilentlyContinue
}
