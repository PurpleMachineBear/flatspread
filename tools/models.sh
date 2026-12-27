#!/bin/sh
# Fetches the text recognition models of PaddleOCR from their makers into models/. Without them
# there are no searchable PDFs and no check of page numbers. On a Mac they are then converted to Core ML, which takes less
# than a minute; the converter (coremltools) goes to a temporary folder and is removed afterwards.
set -eu
cd "$(dirname "$0")/.."
mkdir -p models
fetch() { # URL, file, SHA-256
  if [ ! -f "$2" ]; then
    echo "$2"
    curl -fL --progress-bar -o "$2.part" "$1"
    if command -v sha256sum > /dev/null; then S=$(sha256sum "$2.part"); else S=$(shasum -a 256 "$2.part"); fi
    [ "${S%% *}" = "$3" ] || { rm "$2.part"; echo "$2 is not the expected file" >&2; exit 1; }
    mv "$2.part" "$2"
  fi
}
MAC=false
[ "$(uname)" != Darwin ] || MAC=true
if $MAC && [ -d models/det.mlmodelc ] && [ -d models/rec.mlmodelc ]; then
  echo "models/ is complete"
  exit 0
fi
P=https://huggingface.co/PaddlePaddle
D=$P/PP-OCRv5_server_det_onnx/resolve/dcf248c4dcc064c6d030db241255f9e8fbc6733a
R=$P/PP-OCRv5_server_rec_onnx/resolve/b70df217f4fd99d14f970bad092cebe7d74cc4d1
fetch $D/inference.onnx models/det.onnx 10803475a591f7dc623e24670fb5752ec94d39a1f8cf069aac1b6f0ce19cfc85
fetch $R/inference.onnx models/rec.onnx d9dc333c9c7b042c6dffb8e33d72b6f65c9c1d463d0a3c2f78174fea55e94752
if $MAC; then
  fetch $R/inference.yml models/rec.yml 2c719dba044c4e2228aef8ff92f5f575394d75d24c16de096a33b7cfd902f66d
  T=$(mktemp -d)
  trap 'rm -rf "$T"' EXIT
  # The Python that comes with Apple's command line tools; coremltools is not there for every other.
  /usr/bin/python3 -m venv "$T/env"
  "$T/env/bin/pip" install --quiet --disable-pip-version-check coremltools==9.0
  echo "converting"
  "$T/env/bin/python3" tools/ocr/convert.py
  rm models/det.onnx models/rec.onnx models/rec.yml
fi
echo "models/ is complete"
