#!/usr/bin/env bash
# Separator adapter for the real model (Demucs htdemucs_6s via audio-separator, on the GPU).
#
# Contract of the calliope-stems server (plan section 2.8):
#   audio-separator.sh <input.flac> <out_dir> <model>
# It must write <out_dir>/<stem>.flac (vocals, drums, bass, guitar, piano, other) and exit 0.
# stdout may carry `progress <0..1>` lines (this adapter prints none); everything else is logged.
#
# Environment:
#   STEMS_HOME    folder with .venv/bin/audio-separator and models/  (default ~/edge-ai/stems)
#   BASALT        Basalt base URL, to free VRAM first          (default http://127.0.0.1:8090)
#   BASALT_MODEL  the Basalt model to unload                   (default qwen4)
#   OLLAMA        Ollama base URL, to free VRAM first          (default http://127.0.0.1:11434)
#
# Based on the separation part of ~/edge-ai/stems/backing (without the mixing).
set -euo pipefail

if [[ $# -ne 3 ]]; then
  echo "usage: audio-separator.sh <input.flac> <out_dir> <model>" >&2
  exit 64
fi
in=$1 out=$2 model=$3

STEMS_HOME=${STEMS_HOME:-$HOME/edge-ai/stems}
BASALT=${BASALT:-http://127.0.0.1:8090}
BASALT_MODEL=${BASALT_MODEL:-qwen4}
OLLAMA=${OLLAMA:-http://127.0.0.1:11434}
NEED_VRAM_MIB=2500 # Demucs peaks ~1.6 GiB; unload the LLMs only if less is free
BASALT_BUSY_TRIES=30 # 2 s apart: how long to wait for a Basalt reply in progress

# The model name ends up in a file name: allow only plain names.
if [[ ! $model =~ ^[A-Za-z0-9_.-]+$ || $model == .* ]]; then
  echo "audio-separator.sh: invalid model name" >&2
  exit 64
fi
[[ -f $in ]] || { echo "audio-separator.sh: input not found: $in" >&2; exit 2; }
[[ -x $STEMS_HOME/.venv/bin/audio-separator ]] || {
  echo "audio-separator.sh: $STEMS_HOME/.venv/bin/audio-separator not found (set STEMS_HOME)" >&2
  exit 2
}
mkdir -p -- "$out"

free_vram() { nvidia-smi --query-gpu=memory.free --format=csv,noheader,nounits | head -1; }

# Basalt refuses to unload (409) while it answers a request: wait for it a little.
unload_basalt() {
  local try code
  for (( try = 1; try <= BASALT_BUSY_TRIES; try++ )); do
    code=$(curl -s -m 60 -o /dev/null -w '%{http_code}' -X POST "$BASALT/v1/unload" \
      -H 'Content-Type: application/json' -d "{\"model\":\"$BASALT_MODEL\"}") || return 0 # not running
    case $code in
      200) echo "unloaded $BASALT_MODEL (Basalt)"; return 0 ;;
      409 | 503) sleep 2 ;; # busy | starting
      *) echo "Basalt did not unload $BASALT_MODEL (HTTP $code)"; return 0 ;;
    esac
  done
  echo "Basalt is still busy; $BASALT_MODEL stays loaded"
}

make_room_on_gpu() {
  local free
  free=$(free_vram 2>/dev/null) || return 0 # no nvidia-smi: nothing to free
  [[ $free =~ ^[0-9]+$ ]] || return 0
  (( free >= NEED_VRAM_MIB )) && return 0
  echo "only ${free} MiB VRAM free; asking Basalt and Ollama to unload their models"
  unload_basalt
  curl -fs "$OLLAMA/api/ps" |
    python3 -c 'import json,sys; [print(m["name"]) for m in json.load(sys.stdin)["models"]]' |
    while read -r m; do
      curl -fs "$OLLAMA/api/generate" -d "{\"model\":\"$m\",\"keep_alive\":0}" >/dev/null && echo "unloaded $m"
    done || true
  sleep 2
  echo "$(free_vram) MiB VRAM free"
}

make_room_on_gpu

"$STEMS_HOME/.venv/bin/audio-separator" "$in" \
  -m "$model.yaml" \
  --model_file_dir "$STEMS_HOME/models" \
  --output_dir "$out" \
  --output_format FLAC \
  --custom_output_names '{"Vocals":"vocals","Drums":"drums","Bass":"bass","Guitar":"guitar","Piano":"piano","Other":"other"}' \
  --log_level warning
