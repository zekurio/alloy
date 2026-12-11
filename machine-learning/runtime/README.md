# alloy-ml

ONNX Runtime inference microservice for Alloy's upload-time game classifier.

`alloy-ml` runs without PyTorch. It loads exported ONNX model bundles from a local cache directory (`<cache_folder>/game-classification/<model_name>/`), optionally downloads missing bundles lazily from Hugging Face Hub or an HTTP URL, and unloads idle sessions after a configurable TTL.

## Model bundle layout

Place exported model files under `<MACHINE_LEARNING_CACHE_FOLDER>/game-classification/<model_name>/`:

```text
cache/
  game-classification/
    alloy-game-v1/
      model.onnx
      model_config.json
      labels.json
```

When all three files exist locally, `alloy-ml` loads them offline without network calls.

## Configuration

| Variable                                  | Default         | Description                                                                     |
| ----------------------------------------- | --------------- | ------------------------------------------------------------------------------- |
| `MACHINE_LEARNING_HOST`                   | `0.0.0.0`       | Listen address                                                                  |
| `MACHINE_LEARNING_PORT`                   | `3003`          | Listen port                                                                     |
| `MACHINE_LEARNING_CACHE_FOLDER`           | `./cache`       | Root directory for cached model bundles                                         |
| `MACHINE_LEARNING_DEFAULT_MODEL`          | `alloy-game-v1` | Default model when `entries` omits `modelName`                                  |
| `MACHINE_LEARNING_MODEL_TTL`              | `300`           | Idle seconds before unloading a model (`0` disables auto-unload)                |
| `MACHINE_LEARNING_MODEL_TTL_POLL_S`       | `10`            | Interval in seconds between idle TTL checks                                     |
| `MACHINE_LEARNING_REQUEST_THREADS`        | `4`             | Worker threads for model loading and inference                                  |
| `MACHINE_LEARNING_MODEL_INTER_OP_THREADS` | `1`             | ONNX Runtime inter-op thread count                                              |
| `MACHINE_LEARNING_MODEL_INTRA_OP_THREADS` | `2`             | ONNX Runtime intra-op thread count                                              |
| `MACHINE_LEARNING_PRELOAD_MODEL`          | unset           | Optional model name loaded at startup                                           |
| `MACHINE_LEARNING_HF_REPO`                | unset           | Optional Hugging Face repo ID for lazy model downloads                          |
| `MACHINE_LEARNING_MODEL_URL`              | unset           | Optional base HTTP URL serving `model.onnx`, `model_config.json`, `labels.json` |
| `HF_HUB_OFFLINE`                          | `false`         | Refuse remote downloads and load from local cache only                          |

## Local development

```bash
cd machine-learning/runtime
uv sync
MACHINE_LEARNING_CACHE_FOLDER=../../data/ml/model-cache uv run alloy-ml
```

Run the test suite:

```bash
cd machine-learning/runtime
uv run pytest
```

## Docker

```bash
docker build -t alloy-ml machine-learning/runtime
docker run --rm -p 3003:3003 \
  -v "$(pwd)/data/ml/model-cache:/cache" \
  -e HF_HUB_OFFLINE=true \
  alloy-ml
```

## HTTP endpoints

- `GET /ping`: returns `200 OK` with plain text `pong`.
- `GET /info`: returns service version, default model, loaded models, available ONNX Runtime providers, and cache folder.
- `POST /predict`: accepts `multipart/form-data` with optional `entries` JSON and 1 to 8 JPEG, PNG, or WebP files in `image` or `images`. Returns game predictions, OOD energy score, and optional mean-pooled L2-normalized embedding.
