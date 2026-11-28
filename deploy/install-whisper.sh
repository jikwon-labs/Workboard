#!/bin/bash
# Let workboard-server write down huddle recordings for meeting notes: installs
# whisper.cpp (Homebrew whisper.cpp), downloads its speech model and a voice
# activity model, and writes whisper.json in the server's data folder. The
# server reads it whenever a huddle is recorded, so it needs no restart.
#
#   deploy/install-whisper.sh
#
# WHISPER_MODEL=<name> for another model (default large-v3-turbo: about
# 1.6 GB, good Korean, about a tenth of the meeting's length to write down on
# an Apple silicon Mac). Recording also needs the workspace's AI (its owner's
# key in Settings > AI) and voice huddles (livekit.json).
set -euo pipefail
export PATH="/opt/homebrew/bin:/usr/local/bin:$PATH"

HOME_DIR="${WORKBOARD_SERVER_HOME:-$HOME/Library/Application Support/WorkboardServer}"
MODELS="$HOME_DIR/whisper-models"
NAME="${WHISPER_MODEL:-large-v3-turbo}"
MODEL="$MODELS/ggml-$NAME.bin"
VAD="$MODELS/ggml-silero-v5.1.2.bin"
MODEL_URL="https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-$NAME.bin"
VAD_URL="https://huggingface.co/ggml-org/whisper-vad/resolve/main/ggml-silero-v5.1.2.bin"

fail() {
  echo "install-whisper: $*" >&2
  exit 1
}

command -v brew >/dev/null || fail "Homebrew not found (https://brew.sh)"
if ! command -v whisper-cli >/dev/null; then
  echo "installing whisper.cpp (Homebrew)"
  brew install whisper.cpp
fi
CLI="$(command -v whisper-cli)" || fail "whisper-cli not found after installing whisper.cpp"

mkdir -p "$MODELS"
fetch() {
  local url="$1" to="$2"
  if [ -s "$to" ]; then
    echo "already there: $to"
    return
  fi
  echo "downloading $url"
  curl -fL --retry 3 -o "$to.part" "$url" || fail "couldn't download $url"
  mv "$to.part" "$to"
}
fetch "$MODEL_URL" "$MODEL"

# voice activity detection keeps whisper from making up words in silence;
# only with a whisper-cli that has it
VAD_JSON=""
if "$CLI" --help 2>&1 | grep -q -- "--vad"; then
  fetch "$VAD_URL" "$VAD"
  VAD_JSON="$VAD"
else
  echo "this whisper-cli has no --vad; going without voice activity detection"
fi

# a short check that it runs: one second of silence
CHECK="$(mktemp -d)"
trap 'rm -rf "$CHECK"' EXIT
python3 - "$CHECK/silence.wav" <<'PY'
import struct, sys
n = 16000
with open(sys.argv[1], "wb") as f:
    f.write(b"RIFF" + struct.pack("<I", 36 + 2 * n) + b"WAVEfmt " + struct.pack("<IHHIIHH", 16, 1, 1, 16000, 32000, 2, 16))
    f.write(b"data" + struct.pack("<I", 2 * n) + b"\0\0" * n)
PY
"$CLI" -m "$MODEL" -f "$CHECK/silence.wav" -l ko -oj -of "$CHECK/out" -np >/dev/null 2>&1 ||
  fail "whisper-cli didn't run with $MODEL"
[ -s "$CHECK/out.json" ] || fail "whisper-cli wrote nothing"

python3 - "$HOME_DIR/whisper.json" "$CLI" "$MODEL" "$VAD_JSON" <<'PY'
import json, sys
path, cli, model, vad = sys.argv[1:5]
cfg = {"command": cli, "model": model}
if vad:
    cfg["vad_model"] = vad
with open(path, "w") as f:
    json.dump(cfg, f, indent=2)
    f.write("\n")
PY
echo "meeting notes on: $HOME_DIR/whisper.json ($NAME)"
