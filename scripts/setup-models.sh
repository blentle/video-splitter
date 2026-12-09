#!/bin/bash
set -euo pipefail

runtime_root="${VIDEO_SPLITTER_RUNTIME_DIR:-$HOME/Library/Application Support/Video Splitter/runtime}"
architecture=$(uname -m)
command -v uv >/dev/null || { echo '请先安装 uv 和 Python 3.11。' >&2; exit 1; }

prepare() {
    local name=$1
    shift
    local environment="$runtime_root/$name"
    if [[ ! -x "$environment/bin/python" ]]; then
        uv venv --python 3.11 "$environment"
    fi
    uv pip install --python "$environment/bin/python" "$@"
}

if [[ $# -eq 0 ]]; then set -- music uvr spleeter speech; fi
for runtime in "$@"; do
    case "$runtime" in
        music)
            packages=(soundfile scipy 'numpy<2' demucs 'bandit-infer @ git+https://github.com/openmirlab/bandit-infer.git')
            if [[ "$architecture" == x86_64 ]]; then
                packages+=('torch==2.2.2' 'torchaudio==2.2.2')
            fi
            prepare music "${packages[@]}"
            ;;
        uvr)
            if [[ "$architecture" == x86_64 ]]; then
                prepare uvr 'numpy<2' 'torch==2.2.2' 'torchvision==0.17.2' 'audio-separator[cpu]==0.31.2'
            else
                prepare uvr 'audio-separator[cpu]==0.49.1'
            fi
            ;;
        spleeter)
            if [[ "$architecture" == arm64 ]]; then
                prepare spleeter 'tensorflow-macos==2.12.0' 'numpy<1.24' 'pandas<2' 'httpx[http2]==0.19.0' 'typer==0.3.2' 'norbert==0.2.1' ffmpeg-python soundfile scipy
                uv pip install --python "$runtime_root/spleeter/bin/python" --no-deps spleeter==2.4.2
            else
                prepare spleeter spleeter==2.4.2 soundfile scipy
            fi
            ;;
        speech)
            prepare speech faster-whisper argostranslate
            "$runtime_root/speech/bin/python" - <<'PY'
from argostranslate import package
if not any(p.from_code == "en" and p.to_code == "zh" for p in package.get_installed_packages()):
    package.update_package_index()
    model = next(p for p in package.get_available_packages() if p.from_code == "en" and p.to_code == "zh")
    package.install_from_path(model.download())
PY
            ;;
        *) echo "未知运行环境 $runtime" >&2; exit 1;;
    esac
done
