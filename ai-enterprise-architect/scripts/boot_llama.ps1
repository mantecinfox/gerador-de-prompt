# ============================================================================
# boot_llama.ps1 — Equivalente Windows PowerShell para subir o llama-server
# ============================================================================
$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
$EnvFile = Join-Path $Root ".env"

if (Test-Path $EnvFile) {
    Get-Content $EnvFile | ForEach-Object {
        $line = $_.Trim()
        if ($line -and -not $line.StartsWith("#") -and $line.Contains("=")) {
            $parts = $line.Split("=", 2)
            [Environment]::SetEnvironmentVariable($parts[0].Trim(), $parts[1].Trim(), "Process")
        }
    }
}

$HostAddr = if ($env:LLAMA_HOST) { $env:LLAMA_HOST } else { "127.0.0.1" }
$Port     = if ($env:LLAMA_PORT) { $env:LLAMA_PORT } else { "8081" }
$Model    = if ($env:LLAMA_MODEL_PATH) { $env:LLAMA_MODEL_PATH } else { ".\models\qwen3.5-9b-instruct-q4_k_m.gguf" }
$Ctx      = if ($env:LLAMA_CTX_SIZE) { $env:LLAMA_CTX_SIZE } else { "16384" }
$Batch    = if ($env:LLAMA_BATCH_SIZE) { $env:LLAMA_BATCH_SIZE } else { "512" }
$UBatch   = if ($env:LLAMA_UBATCH_SIZE) { $env:LLAMA_UBATCH_SIZE } else { "256" }
$Slots    = if ($env:LLAMA_PARALLEL_SLOTS) { $env:LLAMA_PARALLEL_SLOTS } else { "2" }

Write-Host "[AI-Enterprise-Architect] Subindo llama-server em http://${HostAddr}:${Port}/v1"
& llama-server `
    --host $HostAddr `
    --port $Port `
    --model $Model `
    --ctx-size $Ctx `
    --batch-size $Batch `
    --ubatch-size $UBatch `
    --parallel $Slots `
    --cache-type-k q8_0 `
    --cache-type-v q8_0 `
    --jinja `
    --metrics `
    --slots `
    --flash-attn
