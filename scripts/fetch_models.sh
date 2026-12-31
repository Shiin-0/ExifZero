#!/usr/bin/env bash
set -euo pipefail

DEST_DIR="${1:-models}"
mkdir -p "$DEST_DIR"

verify_sha256() {
  local file="$1"
  local expected="$2"
  local actual
  if command -v sha256sum >/dev/null 2>&1; then
    actual="$(sha256sum "$file" | awk '{print $1}')"
  elif command -v shasum >/dev/null 2>&1; then
    actual="$(shasum -a 256 "$file" | awk '{print $1}')"
  else
    echo "sha256sum or shasum is required" >&2
    exit 1
  fi
  if [ "$actual" != "$expected" ]; then
    echo "SHA-256 mismatch for $file: expected $expected, got $actual" >&2
    rm -f "$file"
    exit 1
  fi
}

fetch_model() {
  local name="$1"
  local url="$2"
  local expected_sha="$3"
  local target="$DEST_DIR/$name"

  if [ -f "$target" ]; then
    if verify_sha256 "$target" "$expected_sha" 2>/dev/null; then
      echo "OK (cached): $target"
      return 0
    fi
    echo "Re-downloading $name (checksum changed)..."
    rm -f "$target"
  fi

  echo "Downloading $name..."
  curl -fSL --retry 3 "$url" -o "$target"
  verify_sha256 "$target" "$expected_sha"
  echo "OK (verified): $target"
}

fetch_model \
  "4x-ClearRealityV1-fp32-opset17.onnx" \
  "https://huggingface.co/huggingworld/onnx-image-models/resolve/main/4x-ClearRealityV1-fp32-opset17.onnx" \
  "bbce9d5a653281cfae07788d620bd4ec45712709bdf6349a06a893159efd97ce"

fetch_model \
  "realesr-general-wdn-x4v3.onnx" \
  "https://huggingface.co/huggingworld/onnx-image-models/resolve/main/realesr-general-wdn-x4v3.onnx" \
  "5073c57599850fe59320473ab5e07a91ac7de3af916ef44d5eef2218c7d0b33a"

fetch_model \
  "zero_dce.onnx" \
  "https://huggingface.co/bihanikeshav/selects-onnx/resolve/main/zero_dce.onnx" \
  "5b96462def36968170e361ea5ba1c6c76c9253918f1229801ec745d4d8d5476e"

fetch_model \
  "zero_dce.onnx.data" \
  "https://huggingface.co/bihanikeshav/selects-onnx/resolve/main/zero_dce.onnx.data" \
  "233ae41c3915dd57bfcd782c0cc57402b1fc553d53b44d06612fa60d920a7306"

echo "All 3 embedded AI models ready in $DEST_DIR/"
