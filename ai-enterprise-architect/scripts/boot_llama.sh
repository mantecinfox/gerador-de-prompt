#!/usr/bin/env bash
# ============================================================================
# boot_llama.sh — Inicializa o llama-server otimizado para Enterprise Architect
# Suporta Jinja templates, KV-cache quantizado, slots e gramáticas GBNF/JSON Schema
# ============================================================================
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if [[ -f "${ROOT_DIR}/.env" ]]; then
  set -a
  # shellcheck disable=SC1091
  source "${ROOT_DIR}/.env"
  set +a
fi

HOST="${LLAMA_HOST:-127.0.0.1}"
PORT="${LLAMA_PORT:-8081}"
MODEL="${LLAMA_MODEL_PATH:-./models/qwen3.5-9b-instruct-q4_k_m.gguf}"
CTX="${LLAMA_CTX_SIZE:-16384}"
BATCH="${LLAMA_BATCH_SIZE:-512}"
UBATCH="${LLAMA_UBATCH_SIZE:-256}"
SLOTS="${LLAMA_PARALLEL_SLOTS:-2}"

EXTRA_FLAGS=()
if [[ "${LLAMA_FLASH_ATTN:-1}" == "1" ]]; then
  EXTRA_FLAGS+=(--flash-attn)
fi

echo "[AI-Enterprise-Architect] Iniciando llama-server em http://${HOST}:${PORT}/v1"
echo "[AI-Enterprise-Architect] Modelo: ${MODEL} | Contexto: ${CTX} | Slots: ${SLOTS}"

exec llama-server \
  --host "${HOST}" \
  --port "${PORT}" \
  --model "${MODEL}" \
  --ctx-size "${CTX}" \
  --batch-size "${BATCH}" \
  --ubatch-size "${UBATCH}" \
  --parallel "${SLOTS}" \
  --cache-type-k q8_0 \
  --cache-type-v q8_0 \
  --jinja \
  --metrics \
  --slots \
  "${EXTRA_FLAGS[@]}"
