"""Developer helper only. Extract pinned Windows runtime and model assets from wheels.

python -m pip download --dest target --no-deps --python-version 3.12 --abi cp312 --platform win_amd64 --only-binary=:all: rapidocr-onnxruntime==1.4.4 onnxruntime==1.24.4
python unpack.py
"""
from hashlib import sha256
from pathlib import Path
from zipfile import ZipFile

HERE = Path(__file__).resolve().parent
OUT = HERE.parent / "resources" / "ocr"
OUT.mkdir(parents=True, exist_ok=True)


def unpack(name, digest, files):
    wheel = HERE / "target" / name
    if sha256(wheel.read_bytes()).hexdigest() != digest:
        raise RuntimeError(f"Unexpected SHA-256 for {wheel.name}")
    with ZipFile(wheel) as archive:
        for src, dst in files.items():
            (OUT / dst).write_bytes(archive.read(src))


unpack("onnxruntime-1.24.4-cp312-cp312-win_amd64.whl",
       "535b29475ca42b593c45fbb2152fbf1cdf3f287315bf650e6a724a0a1d065cdb",
       {"onnxruntime/LICENSE": "LICENSE-ORT.txt",
        "onnxruntime/ThirdPartyNotices.txt": "ThirdPartyNotices-ORT.txt",
        "onnxruntime/capi/onnxruntime.dll": "onnxruntime.dll",
        "onnxruntime/capi/onnxruntime_providers_shared.dll": "onnxruntime_providers_shared.dll"})
unpack("rapidocr_onnxruntime-1.4.4-py3-none-any.whl",
       "971d7d5f223a7a808662229df1ef69893809d8457d834e6373d3854bc1782cbf",
       {"rapidocr_onnxruntime/models/ch_PP-OCRv4_det_infer.onnx": "det.onnx",
        "rapidocr_onnxruntime/models/ch_PP-OCRv4_rec_infer.onnx": "rec.onnx",
        "rapidocr_onnxruntime/models/ch_ppocr_mobile_v2.0_cls_infer.onnx": "cls.onnx"})
