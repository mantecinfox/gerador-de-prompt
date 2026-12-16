# Cria o database sgpx no PostgreSQL local, se ainda não existir.
# Lê DATABASE_URL de ..\.env (não imprime a senha).

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$envFile = Join-Path $root ".env"
if (-not (Test-Path $envFile)) {
    throw "Arquivo .env não encontrado em $root. Copie .env.example para .env e preencha DATABASE_URL."
}

Get-Content $envFile | ForEach-Object {
    $line = $_.Trim()
    if ($line.Length -eq 0 -or $line.StartsWith("#") -or -not $line.Contains("=")) { return }
    $parts = $line.Split("=", 2)
    [Environment]::SetEnvironmentVariable($parts[0].Trim(), $parts[1].Trim(), "Process")
}

$url = $env:DATABASE_URL
if (-not $url) { throw "DATABASE_URL vazio no .env" }

if ($url -notmatch '^postgres(?:ql)?://([^:]+):([^@]+)@([^:/]+):(\d+)/([^?]+)') {
    throw "DATABASE_URL fora do formato postgres://usuario:senha@host:porta/banco"
}

$user = $Matches[1]
$password = $Matches[2]
$hostName = $Matches[3]
$port = $Matches[4]
$db = $Matches[5]

$psql = "C:\Program Files\PostgreSQL\18\bin\psql.exe"
if (-not (Test-Path $psql)) {
    $cmd = Get-Command psql -ErrorAction SilentlyContinue
    if (-not $cmd) { throw "psql não encontrado. Instale o PostgreSQL 18 ou ajuste o caminho no script." }
    $psql = $cmd.Source
}

$env:PGPASSWORD = $password
$exists = & $psql -h $hostName -p $port -U $user -d postgres -tAc "SELECT 1 FROM pg_database WHERE datname = '$db'"
if ($LASTEXITCODE -ne 0) { throw "Não foi possível conectar ao PostgreSQL em ${hostName}:${port}." }
if ($exists.Trim() -ne "1") {
    & $psql -h $hostName -p $port -U $user -d postgres -v ON_ERROR_STOP=1 -c "CREATE DATABASE $db"
    if ($LASTEXITCODE -ne 0) { throw "Falha ao criar o database $db" }
    Write-Host "Database $db criado."
} else {
    Write-Host "Database $db já existe."
}
