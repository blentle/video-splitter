"""Local inference adapter. The desktop client owns scheduling and files."""
import json
import os
import sys
from pathlib import Path

os.environ.setdefault("OMP_NUM_THREADS", "2")


def music(model, source, destination):
    import numpy as np
    import soundfile as sf
    if os.environ.get("VIDEO_SPLITTER_MODEL_CACHE"):
        os.environ.setdefault("BANDIT_INFER_WEIGHTS", os.environ["VIDEO_SPLITTER_MODEL_CACHE"])
    import subprocess

    target = 48000 if model == "bandit" else 44100
    payload = subprocess.check_output([
        "ffmpeg", "-v", "error", "-nostdin", "-i", source,
        "-map", "0:a:0", "-ar", str(target), "-ac", "2",
        "-c:a", "pcm_f32le", "-f", "f32le", "pipe:1",
    ])
    samples = np.frombuffer(payload, dtype="<f4").reshape(-1, 2).copy()
    if not len(samples):
        raise ValueError("音频为空")
    if model in ("mdx", "roformer"):
        from audio_separator.separator import Separator

        filename = {
            "mdx": "UVR-MDX-NET-Inst_HQ_3.onnx",
            "roformer": "model_bs_roformer_ep_317_sdr_12.9755.ckpt",
        }[model]
        directory = str(Path(destination).parent)
        cache = Path(os.environ.get("VIDEO_SPLITTER_MODEL_CACHE", Path.home() / "Library/Caches/Video Splitter")) / "uvr"
        cache.mkdir(parents=True, exist_ok=True)
        separator = Separator(model_file_dir=str(cache), output_dir=directory, output_format="WAV", output_single_stem="Instrumental", use_soundfile=True)
        separator.load_model(filename)
        stereo = str(Path(directory) / "model-input.wav")
        sf.write(stereo, samples, target)
        files = separator.separate(stereo, custom_output_names={"Instrumental": "instrumental"})
        if len(files) != 1:
            raise ValueError("UVR 没有产生唯一的伴奏文件")
        os.replace(Path(directory) / Path(files[0]).name, destination)
        print("progress=100", flush=True)
        return
    if model == "demucs":
        import torch
        from demucs.apply import apply_model
        from demucs.pretrained import get_model

        torch.set_num_threads(2)
        network = get_model("htdemucs").eval()
        wave = torch.from_numpy(np.ascontiguousarray(samples.T))
        reference = wave.mean(0)
        scale = reference.std().clamp_min(1e-8)
        stems = apply_model(network, ((wave - reference.mean()) / scale)[None], device="cpu", shifts=0)[0]
        output = (stems[[i for i, name in enumerate(network.sources) if name != "vocals"]].sum(0) * scale + reference.mean()).numpy().T
    elif model == "spleeter":
        from spleeter.separator import Separator

        cache = Path.home() / "Library/Caches/Video Splitter/spleeter"
        cache.mkdir(parents=True, exist_ok=True)
        os.environ.setdefault("MODEL_PATH", str(cache))
        output = Separator("spleeter:2stems", multiprocess=False).separate(samples)["accompaniment"]
    elif model == "bandit":
        from bandit_infer import BanditSession

        import torch
        from bandit_infer._v2.inference import StandardTensorChunkedInferenceHandler

        torch.set_num_threads(2)
        with BanditSession("v2-multi", device="cpu") as session:
            session.load()
            backend = session._runtime
            device = torch.device("mps" if torch.backends.mps.is_available() else "cpu")
            if device.type == "mps":
                backend.model.float().to(device)
                backend.device = device
            backend.handler = StandardTensorChunkedInferenceHandler(8.0, 4.0, 1, target).to(device).eval()
            output = np.empty_like(samples)
            fade = target
            block = 20 * target
            for start in range(0, len(samples), block):
                left = max(0, start - fade)
                right = min(len(samples), start + block)
                part = session.infer(np.ascontiguousarray(samples[left:right].T), sample_rate=target)["music"].T
                if left < start:
                    alpha = np.linspace(0, 1, start - left, dtype=np.float32)[:, None]
                    output[left:start] = output[left:start] * (1 - alpha) + part[:start - left] * alpha
                output[start:right] = part[start - left:]
                print(f"progress={100 * right / len(samples):.1f}", flush=True)
    else:
        raise ValueError(f"未知模型：{model}")
    sf.write(destination, output, target)
    print("progress=100", flush=True)


def transcribe(source, destination, model, source_language=""):
    from faster_whisper import WhisperModel

    segments, info = WhisperModel(model or "small", device="cpu", compute_type="int8").transcribe(source, language=source_language or None)
    result = {"original": []}
    for segment in segments:
        result["original"].append({
            "start": round(segment.start * 1000),
            "end": round(segment.end * 1000),
            "text": segment.text,
        })
        if info.duration > 0:
            print(f"progress={min(90, 90 * segment.end / info.duration):.1f}", flush=True)
    if info.language == "en" and result["original"]:
        try:
            from argostranslate.translate import get_installed_languages

            languages = {language.code: language for language in get_installed_languages()}
            translation = languages["en"].get_translation(languages["zh"])
            if translation is None:
                raise ValueError("缺少 Argos Translate 英译中语言包")
            result["zh"] = []
            punctuation = {".": "。", "?": "？", "!": "！"}
            for segment in result["original"]:
                text = translation.translate(segment["text"]).strip()
                source_mark = segment["text"].strip()[-1:]
                if text and text[-1] not in "。？！.!?" and source_mark in punctuation:
                    text += punctuation[source_mark]
                result["zh"].append(dict(segment, text=text))
        except Exception as error:
            result["translation_error"] = f"原文已转写，英译中失败：{error}"
    Path(destination).write_text(json.dumps(result, ensure_ascii=False), encoding="utf-8")
    print("progress=100", flush=True)


if __name__ == "__main__":
    action, *parameters = sys.argv[1:]
    try:
        {"music": music, "transcribe": transcribe}[action](*parameters)
    except Exception as error:
        print(error, file=sys.stderr)
        raise SystemExit(1)
