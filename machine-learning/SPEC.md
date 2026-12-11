# Alloy Game Classifier Architecture & Interface Specification

This document defines the shared contracts between the three subsystems of Alloy's upload-time game classifier:

1. **Part 1 (`machine-learning/dataset/`)** — Gameplay screenshot scraping, quality filtering, perceptual deduplication, grouped stratified splitting, and Colab bundle packaging.
2. **Part 2 (`machine-learning/training/`)** — Vision classifier training on Google Colab GPUs, temperature & OOD calibration, held-out evaluation, and ONNX export.
3. **Part 3 (`machine-learning/runtime/` + `server/` + `web/`)** — `alloy-ml` inference microservice (modeled on `immich-ml`) and Alloy server/web upload integration.

All large generated data (scraped images, tar bundles, checkpoints, local model cache) MUST live under `data/ml/`, which is excluded by both `.gitignore` and `nix/source.nix`.

---

## 1. Directory Layout

```text
machine-learning/
  SPEC.md                      # This shared contract
  dataset/                     # Part 1: scraping & dataset preparation (uv project)
  training/                    # Part 2: PyTorch/timm training + Colab runner (uv project)
  runtime/                     # Part 3a: alloy-ml FastAPI + ONNX Runtime service (uv project + Dockerfile)

data/ml/                       # Gitignored local working artifacts
  dataset/
    catalog.json
    manifest.jsonl
    stats.json
    images/<slug>/<id>.jpg
    ood_images/<slug>/<id>.jpg
    splits/
      train.jsonl
      val.jsonl
      test.jsonl
      ood.jsonl
  dataset_bundle.tar           # Compact tar archive uploaded to Google Colab
  artifacts/                   # Training logs, checkpoints, evaluation reports
  model-cache/
    game-classification/
      alloy-game-v1/
        model.onnx
        model_config.json
        labels.json
```

---

## 2. Dataset Contract (Part 1 -> Part 2)

### `catalog.json`

```json
{
  "version": 1,
  "created_at": "2026-12-10T17:00:00Z",
  "classes": [
    {
      "index": 0,
      "slug": "counter-strike-2",
      "name": "Counter-Strike 2",
      "steam_appid": 730,
      "aliases": ["CS2", "Counter-Strike: Global Offensive"],
      "source_counts": {
        "steam_community": 240,
        "steam_store": 19
      }
    }
  ],
  "ood_games": [
    {
      "slug": "hades",
      "name": "Hades",
      "steam_appid": 1145360,
      "count": 40
    }
  ]
}
```

- `index` is contiguous `0 .. num_classes - 1`.
- `slug` is lowercase ASCII `[a-z0-9-]+`, unique across `classes` and `ood_games`.
- `name` is the canonical game title (matching SteamGridDB / Steam canonical naming so Alloy's catalogue name lookup and SteamGridDB search resolve it cleanly).
- `steam_appid` is an integer or `null` for non-Steam titles.

### `manifest.jsonl` and `splits/{train,val,test,ood}.jsonl`

Each line is a JSON object:

```json
{
  "id": "a1b2c3d4e5f67890",
  "rel_path": "images/counter-strike-2/a1b2c3d4e5f67890.jpg",
  "slug": "counter-strike-2",
  "name": "Counter-Strike 2",
  "class_index": 0,
  "steam_appid": 730,
  "source": "steam_community",
  "group_id": "author_76561198000000000",
  "width": 512,
  "height": 288,
  "phash": "0123456789abcdef",
  "split": "train"
}
```

- For `ood.jsonl`, `class_index` is `-1`, `split` is `"ood"`, and `rel_path` starts with `ood_images/`.
- All saved images are RGB JPEGs (quality ~90, longest side <= 512 px, shortest side >= 160 px, aspect ratio within `[0.8, 3.2]`).
- Exact SHA-256 and perceptual-hash near-duplicates (dHash/pHash Hamming distance <= 6) are removed globally across all splits before splitting.
- Train/val/test split is stratified per class (approx 80/10/10) and grouped by `group_id` so bursts from the same author/upload do not cross splits.
- `data/ml/dataset_bundle.tar` archives the contents of `data/ml/dataset/` relative to `data/ml/dataset/` (i.e. `catalog.json`, `manifest.jsonl`, `stats.json`, `splits/*.jsonl`, `images/...`, `ood_images/...`) so extracting it into `/content/dataset/` on Colab yields the exact same layout.

---

## 3. Model Bundle Contract (Part 2 -> Part 3)

Modeled after `immich-ml`'s `<cache_folder>/<task>/<model_name>/` convention:

Path: `<MACHINE_LEARNING_CACHE_FOLDER>/game-classification/<model_name>/`
Default `model_name`: `alloy-game-v1`.

### Files in `<model_name>/`

1. **`model.onnx`**
   - Self-contained ONNX model (opset 17 or 18, no dangling external tensor paths unless stored in the same directory).
   - Input tensor:
     - Name: `pixel_values`
     - Type: `float32`
     - Shape: `[batch, 3, height, width]` (RGB channels, normalized as `(pixel / 255.0 - mean) / std`).
   - Output tensors:
     - `logits`: `float32`, shape `[batch, num_classes]` (raw pre-softmax logits).
     - `embedding`: `float32`, shape `[batch, embedding_dim]` (L2-normalized feature vector).

2. **`model_config.json`**

   ```json
   {
     "schema_version": 1,
     "model_name": "alloy-game-v1",
     "architecture": "convnext_small.fb_in22k_ft_in1k",
     "input_size": [224, 224],
     "resize_mode": "direct",
     "interpolation": "bicubic",
     "mean": [0.485, 0.456, 0.406],
     "std": [0.229, 0.224, 0.225],
     "temperature": 1.0,
     "confidence_threshold": 0.35,
     "ood_energy_threshold": -5.0,
     "num_classes": 64,
     "embedding_dim": 768,
     "trained_at": "2026-12-10T18:00:00Z",
     "metrics": {
       "val_top1": 0.9,
       "test_top1": 0.89,
       "test_top5": 0.97,
       "test_macro_f1": 0.88,
       "ood_auroc": 0.93
     }
   }
   ```
   - `resize_mode`:
     - `"direct"`: resize full image directly to `(width, height)` preserving all 4 corners (HUD, minimap, killfeed).
     - `"letterbox"`: aspect-preserving resize to fit within `(width, height)` and pad symmetrically with black (`(0, 0, 0)`).
   - Inference preprocessing in `alloy-ml` MUST follow `input_size`, `resize_mode`, `interpolation`, `mean`, and `std` from `model_config.json` identically to training/validation.
   - Multi-frame aggregation: given `N` frames from one clip, run batch inference `[N, 3, H, W]`, average `logits` across the `N` frames (`mean_logits = logits.mean(axis=0)`), compute `energy = -T * logsumexp(mean_logits / T)` (where `T = temperature`), compute `probs = softmax(mean_logits / T)`, and mark `isOutOfDistribution = (top1_prob < confidence_threshold) or (energy > ood_energy_threshold)`.

3. **`labels.json`**
   ```json
   {
     "schema_version": 1,
     "labels": [
       {
         "index": 0,
         "slug": "counter-strike-2",
         "name": "Counter-Strike 2",
         "steam_appid": 730,
         "aliases": ["CS2"]
       }
     ]
   }
   ```

---

## 4. `alloy-ml` HTTP API Contract (Part 3a <-> Part 3b)

Default listen address: `0.0.0.0:3003`.

### `GET /ping`

Returns `200 OK` with `text/plain` body `"pong"`.

### `GET /info`

Returns `200 OK` JSON:

```json
{
  "status": "ok",
  "version": "0.1.0",
  "defaultModel": "alloy-game-v1",
  "loadedModels": ["alloy-game-v1"],
  "availableProviders": ["CPUExecutionProvider"],
  "cacheFolder": "/cache"
}
```

### `POST /predict`

Content-Type: `multipart/form-data`.

Form fields:

- `entries` (optional JSON string, modeled on `immich-ml`):
  ```json
  {
    "game-classification": {
      "detection": {
        "modelName": "alloy-game-v1",
        "options": {
          "topK": 5,
          "minScore": 0.1,
          "returnEmbedding": false
        }
      }
    }
  }
  ```
  When omitted, defaults to `game-classification.detection` with `MACHINE_LEARNING_DEFAULT_MODEL`, `topK=5`, `minScore=0.05`, `returnEmbedding=false`.
- `image` or `images`: 1 to 8 uploaded image files (JPEG, PNG, or WebP).

Response `200 OK` JSON:

```json
{
  "game-classification": {
    "modelName": "alloy-game-v1",
    "framesProcessed": 4,
    "isOutOfDistribution": false,
    "oodScore": -7.42,
    "predictions": [
      {
        "slug": "counter-strike-2",
        "name": "Counter-Strike 2",
        "steamAppId": 730,
        "score": 0.942,
        "aliases": ["CS2"]
      }
    ]
  }
}
```

If `returnEmbedding: true`, includes `"embedding": [float, ...]` (mean-pooled L2-normalized embedding across frames).

---

## 5. Alloy Server & Web Integration Contract (Part 3b)

### Environment Variables

- `ALLOY_ML_URL` (optional URL, e.g. `http://127.0.0.1:3003`). Unset disables game identification cleanly.
- `ALLOY_ML_TIMEOUT_MS` (integer, default `10000`, range `1000..60000`).
- `ALLOY_ML_MODEL` (string, default `alloy-game-v1`).

The API contract is `api/openapi.yaml`; the operations below are named by their `operationId`.

### `GET /api/v1/instance` (`getInstance`)

`InstanceInfo` reports whether a classifier is configured:

```ts
export type InstanceInfo = {
  version: string
  uploadLimits: UploadLimits
  gameIdentificationEnabled: boolean
}
```

`gameIdentificationEnabled` is `true` when `ALLOY_ML_URL` is set. It says nothing about `alloy-ml` being reachable.

### `POST /api/v1/games/identify` (`identifyGame`)

- Requires an authenticated session, rate-limited to 20 requests per minute per user.
- Accepts `multipart/form-data` with 1 to 5 image files under field name `frames` (each <= 2 MiB and <= 4,194,304 pixels, total body <= 10 MiB, JPEG/PNG/WebP).
- Returns `503 game_identification_disabled` if `ALLOY_ML_URL` is not configured, `503 upstream_unavailable` if `alloy-ml` is unreachable, times out, or answers 5xx, and `502 upstream_error` for any other status or an unusable body.
- Forwards frames to `alloy-ml`'s `POST /predict`.
- Resolves each predicted game name and its aliases against the catalogue rows Alloy already has (`game`), and if there is none, searches SteamGridDB read-only to attach a matching `CatalogGameSearchResult` (`catalogMatch`) without persisting unpicked rows. The client passes `catalogMatch.id` to `resolveGame` when the user picks that suggestion.
- When `alloy-ml` marks the frames out of distribution, `isOutOfDistribution` is `true` and `items` is empty.
- Response JSON (`IdentifyGameResponse`):

  ```ts
  export type GameIdentifySuggestion = {
    name: string
    slug: string
    confidence: number
    steamAppId: number | null
    game: GameRef | null
    catalogMatch: CatalogGameSearchResult | null
  }

  export type IdentifyGameResponse = {
    modelName: string
    isOutOfDistribution: boolean
    items: GameIdentifySuggestion[]
  }
  ```
