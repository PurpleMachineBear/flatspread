# Third-party parts

Flatspread itself is under the [MIT license](LICENSE). It uses:

| Part | License | How it is used |
|---|---|---|
| [libjpeg-turbo](https://libjpeg-turbo.org) | IJG, BSD-3-Clause ([text](LICENSES/libjpeg-turbo.md)) | JPEG coding. Linked into the macOS app; the system's library on Linux |
| [libusb](https://libusb.info) | LGPL-2.1-or-later ([text](LICENSES/libusb-LGPL-2.1.txt)) | USB access. Linked into the macOS app; the system's library on Linux. `build.sh` rebuilds the app with any other version of it |
| [PP-OCRv5 server models](https://github.com/PaddlePaddle/PaddleOCR) | Apache-2.0 ([text](LICENSES/Apache-2.0.txt)) | Text detection and recognition, Copyright (c) 2016 PaddlePaddle Authors, all rights reserved. Not included: `tools/models.sh` downloads them from their makers and, on a Mac, converts them to Core ML with 16-bit numbers and a few large convolutions split in parts (`tools/ocr/convert.py`). `src/ocr/alphabet.txt` comes from the recognition model |
| [ONNX Runtime](https://onnxruntime.ai) | MIT | Runs the models on Linux. Not included; loaded if it is installed |
| [OpenVINO](https://docs.openvino.ai) | Apache-2.0 | Runs the same ONNX models on an Intel GPU on Linux. Not included; loaded if it is installed |

The texts in the demo pictures are in the public domain.
