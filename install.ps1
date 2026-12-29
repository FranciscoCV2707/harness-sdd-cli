# Windows PowerShell 5.1 / PowerShell 7. Usuario actual, sin permisos de administrador.
& {
    $ErrorActionPreference = 'Stop'
    if (-not [Environment]::Is64BitOperatingSystem) { throw 'Se necesita Windows de 64 bits' }
    $version = $env:HARNESS_VERSION
    $base = 'https://github.com/FranciscoCV2707/harness-sdd-cli/releases'
    if (!$version -or $version -eq 'latest') { $url = "$base/latest/download" }
    elseif ($version -match '^v[0-9]+\.[0-9]+\.[0-9]+$') { $url = "$base/download/$version" }
    else { throw 'Version no valida' }
    $dest = $env:HARNESS_BIN_DIR
    if (!$dest) { $dest = Join-Path $env:LOCALAPPDATA 'HarnessSDD\bin' }
    if (![IO.Path]::IsPathRooted($dest)) { throw 'Usa una ruta absoluta' }
    $tmp = Join-Path $dest ([Guid]::NewGuid().ToString())
    [void][IO.Directory]::CreateDirectory($tmp)
    $asset = 'harness-windows-x86_64.exe'
    $bin = Join-Path $tmp $asset
    $exe = Join-Path $dest 'harness.exe'
    $backup = "$exe.old"
    try {
        foreach ($file in @($asset, "$asset.sha256")) {
            $target = Join-Path $tmp $file
            if ($env:HARNESS_OFFLINE_DIR) {
                Copy-Item -LiteralPath (Join-Path $env:HARNESS_OFFLINE_DIR $file) -Destination $target
            } else {
                Invoke-WebRequest -UseBasicParsing -Uri "$url/$file" -OutFile $target
            }
        }
        $hash = ((Get-Content -LiteralPath "$bin.sha256" -Raw) -split '\s+')[0]
        $sha = [Security.Cryptography.SHA256]::Create()
        $stream = [IO.File]::OpenRead($bin)
        try { $computed = [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-', '') }
        finally { $stream.Dispose()
                  $sha.Dispose() }
        if ($hash -ne $computed) { throw 'SHA-256 incorrecto' }
        & $bin --version
        if ($LASTEXITCODE -ne 0) { throw 'Fallo al comprobar el ejecutable' }
        if (Test-Path -LiteralPath $exe -PathType Container) { throw 'Destino incorrecto' }
        if (Test-Path -LiteralPath $exe) {
            if (Test-Path -LiteralPath $backup -PathType Leaf) { Remove-Item -LiteralPath $backup }
            Move-Item -LiteralPath $exe -Destination $backup
        }
        try { Move-Item -LiteralPath $bin -Destination $exe }
        catch {
            if (Test-Path -LiteralPath $backup -PathType Leaf) { Move-Item -LiteralPath $backup -Destination $exe }
            throw
        }
        if (!$env:HARNESS_SKIP_PATH) {
            $path = [Environment]::GetEnvironmentVariable('Path', 'User')
            if (($path -split ';') -notcontains $dest) {
                [Environment]::SetEnvironmentVariable('Path', "$dest;$path", 'User')
            }
            if (($env:Path -split ';') -notcontains $dest) { $env:Path = "$dest;$env:Path" }
        }
        Write-Host "Instalado en $exe"
    } finally {
        Remove-Item -LiteralPath $tmp -Recurse -Force
    }
}
