"""End-to-end tests for the alloy-ml FastAPI + ONNX Runtime service."""

from __future__ import annotations

import json
import math
import time
from io import BytesIO
from pathlib import Path

import numpy as np
import onnx
from fastapi.testclient import TestClient
from onnx import TensorProto, helper, numpy_helper
from PIL import Image

from alloy_ml.config import Settings
from alloy_ml.main import create_app


def _write_test_model_bundle(
    cache_root: Path,
    model_name: str = "alloy-game-v1",
    *,
    resize_mode: str = "direct",
    interpolation: str = "bicubic",
) -> Path:
    """Create a minimal valid ONNX opset 17 model bundle matching SPEC.md."""
    model_dir = cache_root / "game-classification" / model_name
    model_dir.mkdir(parents=True, exist_ok=True)

    # GlobalAveragePool -> Flatten -> linear classifier & 4-D embedding.
    w_logits = np.diag([6.0, 6.0, 6.0]).astype(np.float32)
    w_emb = np.array(
        [
            [1.0, 0.2, 0.0, 0.5],
            [0.0, 1.0, 0.2, 0.5],
            [0.2, 0.0, 1.0, 0.5],
        ],
        dtype=np.float32,
    )
    b_emb = np.array([0.1, 0.1, 0.1, 0.1], dtype=np.float32)

    pixel_values = helper.make_tensor_value_info(
        "pixel_values",
        TensorProto.FLOAT,
        ["batch", 3, 16, 16],
    )
    logits = helper.make_tensor_value_info(
        "logits",
        TensorProto.FLOAT,
        ["batch", 3],
    )
    embedding = helper.make_tensor_value_info(
        "embedding",
        TensorProto.FLOAT,
        ["batch", 4],
    )

    nodes = [
        helper.make_node("GlobalAveragePool", ["pixel_values"], ["pooled"]),
        helper.make_node("Flatten", ["pooled"], ["rgb_mean"], axis=1),
        helper.make_node("MatMul", ["rgb_mean", "w_logits"], ["logits"]),
        helper.make_node("MatMul", ["rgb_mean", "w_emb"], ["emb_proj"]),
        helper.make_node("Add", ["emb_proj", "b_emb"], ["emb_biased"]),
        helper.make_node(
            "LpNormalization",
            ["emb_biased"],
            ["embedding"],
            axis=1,
            p=2,
        ),
    ]

    graph = helper.make_graph(
        nodes,
        "alloy_game_test_model",
        [pixel_values],
        [logits, embedding],
        initializer=[
            numpy_helper.from_array(w_logits, name="w_logits"),
            numpy_helper.from_array(w_emb, name="w_emb"),
            numpy_helper.from_array(b_emb, name="b_emb"),
        ],
    )
    model = helper.make_model(
        graph,
        opset_imports=[helper.make_opsetid("", 17)],
        ir_version=9,
    )
    onnx.checker.check_model(model)
    onnx.save(model, str(model_dir / "model.onnx"))

    model_config = {
        "schema_version": 1,
        "model_name": model_name,
        "architecture": "test_rgb_linear",
        "input_size": [16, 16],
        "resize_mode": resize_mode,
        "interpolation": interpolation,
        "mean": [0.5, 0.5, 0.5],
        "std": [0.5, 0.5, 0.5],
        "temperature": 1.0,
        "confidence_threshold": 0.45,
        "ood_energy_threshold": -3.0,
        "num_classes": 3,
        "embedding_dim": 4,
        "trained_at": "2026-12-10T18:00:00Z",
        "metrics": {"val_top1": 1.0},
    }
    (model_dir / "model_config.json").write_text(
        json.dumps(model_config),
        encoding="utf-8",
    )

    labels = {
        "schema_version": 1,
        "labels": [
            {
                "index": 0,
                "slug": "counter-strike-2",
                "name": "Counter-Strike 2",
                "steam_appid": 730,
                "aliases": ["CS2"],
            },
            {
                "index": 1,
                "slug": "valorant",
                "name": "Valorant",
                "steam_appid": None,
                "aliases": ["VAL"],
            },
            {
                "index": 2,
                "slug": "elden-ring",
                "name": "Elden Ring",
                "steam_appid": 1245620,
                "aliases": [],
            },
        ],
    }
    (model_dir / "labels.json").write_text(
        json.dumps(labels),
        encoding="utf-8",
    )
    return model_dir


def _make_image_bytes(
    color: tuple[int, int, int],
    *,
    size: tuple[int, int] = (32, 24),
    fmt: str = "PNG",
) -> bytes:
    img = Image.new("RGB", size, color)
    buf = BytesIO()
    img.save(buf, format=fmt)
    return buf.getvalue()


def test_ping_and_info(tmp_path: Path) -> None:
    _write_test_model_bundle(tmp_path)
    settings = Settings(
        machine_learning_cache_folder=tmp_path,
        machine_learning_model_ttl=0,
    )
    app = create_app(settings)

    with TestClient(app) as client:
        ping = client.get("/ping")
        assert ping.status_code == 200
        assert ping.text == "pong"

        info = client.get("/info")
        assert info.status_code == 200
        payload = info.json()
        assert payload["status"] == "ok"
        assert payload["version"] == "0.1.0"
        assert payload["defaultModel"] == "alloy-game-v1"
        assert payload["loadedModels"] == []
        assert "CPUExecutionProvider" in payload["availableProviders"]
        assert payload["cacheFolder"] == str(tmp_path)


def test_predict_single_image_and_letterbox(tmp_path: Path) -> None:
    _write_test_model_bundle(tmp_path, "alloy-game-v1", resize_mode="direct")
    _write_test_model_bundle(
        tmp_path,
        "alloy-game-letterbox",
        resize_mode="letterbox",
        interpolation="bilinear",
    )
    settings = Settings(
        machine_learning_cache_folder=tmp_path,
        machine_learning_model_ttl=0,
    )
    app = create_app(settings)

    red_png = _make_image_bytes((255, 0, 0), fmt="PNG")
    green_jpeg = _make_image_bytes((0, 255, 0), size=(64, 16), fmt="JPEG")

    with TestClient(app) as client:
        res = client.post(
            "/predict",
            files={"image": ("frame.png", red_png, "image/png")},
        )
        assert res.status_code == 200
        result = res.json()["game-classification"]
        assert result["modelName"] == "alloy-game-v1"
        assert result["framesProcessed"] == 1
        assert result["isOutOfDistribution"] is False
        assert "embedding" not in result
        assert result["predictions"][0]["slug"] == "counter-strike-2"
        assert result["predictions"][0]["name"] == "Counter-Strike 2"
        assert result["predictions"][0]["steamAppId"] == 730
        assert result["predictions"][0]["aliases"] == ["CS2"]
        assert result["predictions"][0]["score"] > 0.99

        entries = json.dumps(
            {
                "game-classification": {
                    "detection": {
                        "modelName": "alloy-game-letterbox",
                        "options": {"topK": 2, "minScore": 0.0},
                    }
                }
            }
        )
        res_lb = client.post(
            "/predict",
            data={"entries": entries},
            files={"image": ("wide.jpg", green_jpeg, "image/jpeg")},
        )
        assert res_lb.status_code == 200
        lb_result = res_lb.json()["game-classification"]
        assert lb_result["modelName"] == "alloy-game-letterbox"
        assert lb_result["predictions"][0]["slug"] == "valorant"
        assert lb_result["predictions"][0]["steamAppId"] is None
        assert len(lb_result["predictions"]) == 2


def test_predict_multi_frame_batch(tmp_path: Path) -> None:
    _write_test_model_bundle(tmp_path)
    settings = Settings(
        machine_learning_cache_folder=tmp_path,
        machine_learning_model_ttl=0,
    )
    app = create_app(settings)

    red_dominant = _make_image_bytes((255, 0, 180), fmt="JPEG")
    blue_dominant = _make_image_bytes((180, 0, 255), fmt="WEBP")

    entries = json.dumps(
        {
            "game-classification": {
                "detection": {
                    "modelName": "alloy-game-v1",
                    "options": {"topK": 2, "minScore": 0.01},
                }
            }
        }
    )

    with TestClient(app) as client:
        res = client.post(
            "/predict",
            data={"entries": entries},
            files=[
                ("images", ("f1.jpg", red_dominant, "image/jpeg")),
                ("images", ("f2.jpg", red_dominant, "image/jpeg")),
                ("images", ("f3.webp", blue_dominant, "image/webp")),
            ],
        )
        assert res.status_code == 200
        result = res.json()["game-classification"]
        assert result["framesProcessed"] == 3
        assert result["isOutOfDistribution"] is False
        assert len(result["predictions"]) == 2
        assert result["predictions"][0]["slug"] == "counter-strike-2"
        assert result["predictions"][1]["slug"] == "elden-ring"
        assert result["predictions"][0]["score"] > result["predictions"][1]["score"]


def test_predict_missing_model_without_remote_source_returns_404(
    tmp_path: Path,
) -> None:
    settings = Settings(
        machine_learning_cache_folder=tmp_path,
        machine_learning_model_ttl=0,
        hf_hub_offline=False,
    )
    app = create_app(settings)
    valid_png = _make_image_bytes((255, 0, 0), fmt="PNG")

    with TestClient(app) as client:
        res = client.post(
            "/predict",
            files={"image": ("f.png", valid_png, "image/png")},
        )
        assert res.status_code == 404


def test_predict_ood_detection(tmp_path: Path) -> None:
    _write_test_model_bundle(tmp_path)
    settings = Settings(
        machine_learning_cache_folder=tmp_path,
        machine_learning_model_ttl=0,
    )
    app = create_app(settings)

    # Neutral gray normalizes near 0, giving near-zero logits and high energy.
    gray = _make_image_bytes((128, 128, 128), fmt="PNG")

    with TestClient(app) as client:
        res = client.post(
            "/predict",
            files={"image": ("gray.png", gray, "image/png")},
        )
        assert res.status_code == 200
        result = res.json()["game-classification"]
        assert result["isOutOfDistribution"] is True
        assert result["oodScore"] > -3.0


def test_predict_return_embedding(tmp_path: Path) -> None:
    _write_test_model_bundle(tmp_path)
    settings = Settings(
        machine_learning_cache_folder=tmp_path,
        machine_learning_model_ttl=0,
    )
    app = create_app(settings)

    red = _make_image_bytes((255, 0, 0), fmt="PNG")
    green = _make_image_bytes((0, 255, 0), fmt="PNG")
    entries = json.dumps(
        {
            "game-classification": {
                "detection": {
                    "options": {"returnEmbedding": True},
                }
            }
        }
    )

    with TestClient(app) as client:
        res = client.post(
            "/predict",
            data={"entries": entries},
            files=[
                ("images", ("f1.png", red, "image/png")),
                ("images", ("f2.png", green, "image/png")),
            ],
        )
        assert res.status_code == 200
        result = res.json()["game-classification"]
        assert "embedding" in result
        embedding = result["embedding"]
        assert len(embedding) == 4
        norm = math.sqrt(sum(v * v for v in embedding))
        assert math.isclose(norm, 1.0, rel_tol=1e-4)


def test_predict_rejects_invalid_inputs_and_offline_missing_model(
    tmp_path: Path,
) -> None:
    _write_test_model_bundle(tmp_path)
    settings = Settings(
        machine_learning_cache_folder=tmp_path,
        machine_learning_model_ttl=0,
        hf_hub_offline=True,
    )
    app = create_app(settings)

    valid_png = _make_image_bytes((255, 0, 0), fmt="PNG")

    with TestClient(app) as client:
        # Invalid image bytes -> 400
        bad = client.post(
            "/predict",
            files={"image": ("broken.jpg", b"not-an-image", "image/jpeg")},
        )
        assert bad.status_code == 400

        # No image -> 400
        empty = client.post("/predict")
        assert empty.status_code == 400

        # More than 8 frames -> 400
        too_many = client.post(
            "/predict",
            files=[
                ("images", (f"f{i}.png", valid_png, "image/png")) for i in range(9)
            ],
        )
        assert too_many.status_code == 400

        # Invalid entries JSON -> 422
        bad_entries = client.post(
            "/predict",
            data={"entries": "{not-json"},
            files={"image": ("f.png", valid_png, "image/png")},
        )
        assert bad_entries.status_code == 422

        # Path traversal model name -> 400
        traversal = client.post(
            "/predict",
            data={
                "entries": json.dumps(
                    {
                        "game-classification": {
                            "detection": {"modelName": "../escape"}
                        }
                    }
                )
            },
            files={"image": ("f.png", valid_png, "image/png")},
        )
        assert traversal.status_code == 400

        # Missing model under HF_HUB_OFFLINE=true -> 503
        offline_missing = client.post(
            "/predict",
            data={
                "entries": json.dumps(
                    {
                        "game-classification": {
                            "detection": {"modelName": "missing-model"}
                        }
                    }
                )
            },
            files={"image": ("f.png", valid_png, "image/png")},
        )
        assert offline_missing.status_code == 503


def test_ttl_auto_unload_and_reload(tmp_path: Path) -> None:
    _write_test_model_bundle(tmp_path)
    settings = Settings(
        machine_learning_cache_folder=tmp_path,
        machine_learning_model_ttl=0.2,
        machine_learning_model_ttl_poll_s=0.05,
    )
    app = create_app(settings)
    red = _make_image_bytes((255, 0, 0), fmt="PNG")

    with TestClient(app) as client:
        first = client.post(
            "/predict",
            files={"image": ("f.png", red, "image/png")},
        )
        assert first.status_code == 200
        assert client.get("/info").json()["loadedModels"] == ["alloy-game-v1"]

        # Wait for the TTL sweeper to unload the idle model.
        deadline = time.monotonic() + 2.0
        while time.monotonic() < deadline:
            if client.get("/info").json()["loadedModels"] == []:
                break
            time.sleep(0.05)
        assert client.get("/info").json()["loadedModels"] == []

        # A subsequent request transparently reloads the model from cache.
        second = client.post(
            "/predict",
            files={"image": ("f.png", red, "image/png")},
        )
        assert second.status_code == 200
        assert (
            second.json()["game-classification"]["predictions"][0]["slug"]
            == "counter-strike-2"
        )
        assert client.get("/info").json()["loadedModels"] == ["alloy-game-v1"]


def test_preload_model_on_startup(tmp_path: Path) -> None:
    _write_test_model_bundle(tmp_path)
    settings = Settings(
        machine_learning_cache_folder=tmp_path,
        machine_learning_model_ttl=0,
        machine_learning_preload_model="alloy-game-v1",
    )
    app = create_app(settings)

    with TestClient(app) as client:
        assert client.get("/info").json()["loadedModels"] == ["alloy-game-v1"]
