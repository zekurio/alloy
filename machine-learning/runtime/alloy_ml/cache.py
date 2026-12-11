"""On-disk model cache, lazy downloader, and TTL auto-unloader for alloy-ml."""

from __future__ import annotations

import asyncio
import logging
import re
import shutil
import tempfile
import time
from collections.abc import Sequence
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from pathlib import Path
from typing import Any

import httpx

from alloy_ml.config import Settings
from alloy_ml.errors import (
    InvalidModelNameError,
    ModelNotFoundError,
    ModelUnavailableError,
)
from alloy_ml.models.game_classifier import GameClassifier

logger = logging.getLogger("alloy_ml.cache")

TASK_NAME = "game-classification"
REQUIRED_MODEL_FILES: tuple[str, ...] = (
    "model.onnx",
    "model_config.json",
    "labels.json",
)
OPTIONAL_MODEL_FILES: tuple[str, ...] = ("model.onnx.data",)
MODEL_NAME_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$")


def validate_model_name(model_name: str) -> str:
    """Validate a model identifier before joining it to the cache directory."""
    stripped = model_name.strip()
    if not stripped or ".." in stripped or not MODEL_NAME_RE.match(stripped):
        raise InvalidModelNameError(f"Invalid model name '{model_name}'.")
    return stripped


@dataclass
class _CachedEntry:
    model: GameClassifier
    last_used: float
    in_use: int = 0


class ModelCache:
    """Manages lazy model downloads, threadpool inference, and idle TTL unloading."""

    def __init__(self, settings: Settings) -> None:
        self._settings = settings
        self._entries: dict[str, _CachedEntry] = {}
        self._locks: dict[str, asyncio.Lock] = {}
        self._executor = ThreadPoolExecutor(
            max_workers=settings.machine_learning_request_threads,
            thread_name_prefix="alloy-ml-worker",
        )
        self._stop_event: asyncio.Event | None = None
        self._sweeper_task: asyncio.Task[None] | None = None

    @property
    def cache_folder(self) -> Path:
        return self._settings.machine_learning_cache_folder

    def model_dir(self, model_name: str) -> Path:
        safe_name = validate_model_name(model_name)
        return self.cache_folder / TASK_NAME / safe_name

    def loaded_models(self) -> list[str]:
        return sorted(self._entries.keys())

    async def start(self) -> None:
        """Start the background TTL sweeper loop when TTL auto-unload is enabled."""
        if self._settings.machine_learning_model_ttl <= 0:
            return
        if self._sweeper_task is not None and not self._sweeper_task.done():
            return
        self._stop_event = asyncio.Event()
        self._sweeper_task = asyncio.create_task(
            self._ttl_sweeper_loop(),
            name="alloy-ml-ttl-sweeper",
        )

    async def stop(self) -> None:
        """Stop the TTL sweeper, unload every loaded model, and close the worker pool."""
        if self._stop_event is not None:
            self._stop_event.set()
        if self._sweeper_task is not None:
            try:
                await self._sweeper_task
            except asyncio.CancelledError:
                pass
            self._sweeper_task = None

        for model_name in list(self._entries.keys()):
            await self.unload(model_name)

        self._executor.shutdown(wait=True, cancel_futures=False)

    async def preload(self, model_name: str) -> None:
        """Warm a model into memory immediately."""
        safe_name = validate_model_name(model_name)
        await self._acquire_entry(safe_name)
        await self._release_entry(safe_name)

    async def unload(self, model_name: str) -> bool:
        """Unload one model if it is present and idle."""
        lock = self._lock_for(model_name)
        async with lock:
            entry = self._entries.get(model_name)
            if entry is None or entry.in_use > 0:
                return False
            self._entries.pop(model_name, None)
            entry.model.close()
            logger.info("Unloaded idle model '%s'", model_name)
            return True

    async def predict(
        self,
        model_name: str,
        frames: Sequence[bytes],
        *,
        top_k: int,
        min_score: float,
        return_embedding: bool,
    ) -> dict[str, Any]:
        """Load the model if needed and run batched inference on the worker threadpool."""
        safe_name = validate_model_name(model_name)
        entry = await self._acquire_entry(safe_name)
        try:
            loop = asyncio.get_running_loop()
            return await loop.run_in_executor(
                self._executor,
                lambda: entry.model.predict(
                    frames,
                    model_name=safe_name,
                    top_k=top_k,
                    min_score=min_score,
                    return_embedding=return_embedding,
                ),
            )
        finally:
            await self._release_entry(safe_name)

    def _lock_for(self, model_name: str) -> asyncio.Lock:
        lock = self._locks.get(model_name)
        if lock is None:
            lock = asyncio.Lock()
            self._locks[model_name] = lock
        return lock

    async def _acquire_entry(self, model_name: str) -> _CachedEntry:
        lock = self._lock_for(model_name)
        async with lock:
            entry = self._entries.get(model_name)
            if entry is not None:
                entry.in_use += 1
                entry.last_used = time.monotonic()
                return entry

            model_path = await self._ensure_model_files(model_name)
            loop = asyncio.get_running_loop()
            classifier = await loop.run_in_executor(
                self._executor,
                lambda: GameClassifier(
                    model_path,
                    inter_op_threads=self._settings.machine_learning_model_inter_op_threads,
                    intra_op_threads=self._settings.machine_learning_model_intra_op_threads,
                ),
            )
            entry = _CachedEntry(
                model=classifier,
                last_used=time.monotonic(),
                in_use=1,
            )
            self._entries[model_name] = entry
            logger.info(
                "Loaded model '%s' from %s with providers %s",
                model_name,
                model_path,
                classifier.providers,
            )
            return entry

    async def _release_entry(self, model_name: str) -> None:
        lock = self._lock_for(model_name)
        async with lock:
            entry = self._entries.get(model_name)
            if entry is not None:
                entry.in_use = max(0, entry.in_use - 1)
                entry.last_used = time.monotonic()

    async def _ttl_sweeper_loop(self) -> None:
        assert self._stop_event is not None
        poll_s = self._settings.machine_learning_model_ttl_poll_s
        ttl_s = self._settings.machine_learning_model_ttl
        while not self._stop_event.is_set():
            try:
                await asyncio.wait_for(self._stop_event.wait(), timeout=poll_s)
                break
            except TimeoutError:
                pass

            now = time.monotonic()
            candidates = [
                name
                for name, entry in list(self._entries.items())
                if entry.in_use == 0 and (now - entry.last_used) >= ttl_s
            ]
            for name in candidates:
                lock = self._lock_for(name)
                async with lock:
                    entry = self._entries.get(name)
                    if (
                        entry is not None
                        and entry.in_use == 0
                        and (time.monotonic() - entry.last_used) >= ttl_s
                    ):
                        self._entries.pop(name, None)
                        entry.model.close()
                        logger.info("Unloaded idle model '%s' after TTL", name)

    def _has_local_files(self, path: Path) -> bool:
        return all((path / filename).is_file() for filename in REQUIRED_MODEL_FILES)

    async def _ensure_model_files(self, model_name: str) -> Path:
        target_dir = self.model_dir(model_name)
        if self._has_local_files(target_dir):
            return target_dir

        if self._settings.hf_hub_offline:
            raise ModelUnavailableError(
                f"Model '{model_name}' is not present in {target_dir} and HF_HUB_OFFLINE is enabled."
            )

        if self._settings.machine_learning_hf_repo:
            await self._download_from_hf(
                self._settings.machine_learning_hf_repo,
                model_name,
                target_dir,
            )
            return target_dir

        if self._settings.machine_learning_model_url:
            await self._download_from_url(
                self._settings.machine_learning_model_url,
                target_dir,
            )
            return target_dir

        raise ModelNotFoundError(
            f"Model '{model_name}' was not found at {target_dir}, and neither "
            "MACHINE_LEARNING_HF_REPO nor MACHINE_LEARNING_MODEL_URL is set."
        )

    async def _download_from_hf(
        self,
        repo_id: str,
        model_name: str,
        target_dir: Path,
    ) -> None:
        from huggingface_hub import hf_hub_download
        from huggingface_hub.errors import EntryNotFoundError, HfHubHTTPError

        target_dir.parent.mkdir(parents=True, exist_ok=True)
        staging_dir = Path(
            tempfile.mkdtemp(prefix=f".{model_name}-", dir=target_dir.parent)
        )

        def _fetch() -> None:
            candidate_prefixes = ("", f"{TASK_NAME}/{model_name}/", f"{model_name}/")
            resolved_prefix: str | None = None
            for prefix in candidate_prefixes:
                try:
                    downloaded = hf_hub_download(
                        repo_id=repo_id,
                        filename=f"{prefix}model_config.json",
                        local_dir=str(staging_dir),
                    )
                    src = Path(downloaded)
                    dest = staging_dir / "model_config.json"
                    if src.resolve() != dest.resolve():
                        shutil.copy2(src, dest)
                    resolved_prefix = prefix
                    break
                except EntryNotFoundError:
                    continue

            if resolved_prefix is None:
                raise ModelNotFoundError(
                    f"Model '{model_name}' not found in Hugging Face repo '{repo_id}'."
                )

            for filename in REQUIRED_MODEL_FILES:
                if filename == "model_config.json":
                    continue
                downloaded = hf_hub_download(
                    repo_id=repo_id,
                    filename=f"{resolved_prefix}{filename}",
                    local_dir=str(staging_dir),
                )
                src = Path(downloaded)
                dest = staging_dir / filename
                if src.resolve() != dest.resolve():
                    shutil.copy2(src, dest)

            for filename in OPTIONAL_MODEL_FILES:
                try:
                    downloaded = hf_hub_download(
                        repo_id=repo_id,
                        filename=f"{resolved_prefix}{filename}",
                        local_dir=str(staging_dir),
                    )
                    src = Path(downloaded)
                    dest = staging_dir / filename
                    if src.resolve() != dest.resolve():
                        shutil.copy2(src, dest)
                except EntryNotFoundError:
                    continue

        try:
            await asyncio.to_thread(_fetch)
            self._commit_staging_files(staging_dir, target_dir)
        except ModelNotFoundError:
            raise
        except (HfHubHTTPError, OSError) as exc:
            raise ModelUnavailableError(
                f"Failed to download model '{model_name}' from Hugging Face repo '{repo_id}': {exc}"
            ) from exc
        finally:
            shutil.rmtree(staging_dir, ignore_errors=True)

    async def _download_from_url(self, base_url: str, target_dir: Path) -> None:
        base = base_url.rstrip("/")
        target_dir.parent.mkdir(parents=True, exist_ok=True)
        staging_dir = Path(
            tempfile.mkdtemp(prefix=f".{target_dir.name}-", dir=target_dir.parent)
        )
        timeout = httpx.Timeout(connect=10.0, read=120.0, write=30.0, pool=10.0)
        try:
            async with httpx.AsyncClient(
                follow_redirects=True, timeout=timeout
            ) as client:
                for filename in REQUIRED_MODEL_FILES:
                    url = f"{base}/{filename}"
                    await self._stream_download(client, url, staging_dir / filename)
                for filename in OPTIONAL_MODEL_FILES:
                    url = f"{base}/{filename}"
                    try:
                        await self._stream_download(
                            client, url, staging_dir / filename, optional=True
                        )
                    except FileNotFoundError:
                        continue
            self._commit_staging_files(staging_dir, target_dir)
        except ModelNotFoundError:
            raise
        except (httpx.HTTPError, OSError) as exc:
            raise ModelUnavailableError(
                f"Failed to download model files from '{base}': {exc}"
            ) from exc
        finally:
            shutil.rmtree(staging_dir, ignore_errors=True)

    async def _stream_download(
        self,
        client: httpx.AsyncClient,
        url: str,
        dest: Path,
        *,
        optional: bool = False,
    ) -> None:
        async with client.stream("GET", url) as response:
            if response.status_code == 404:
                if optional:
                    raise FileNotFoundError(url)
                raise ModelNotFoundError(f"Model file not found at {url}")
            response.raise_for_status()
            with dest.open("wb") as handle:
                async for chunk in response.aiter_bytes():
                    handle.write(chunk)

    def _commit_staging_files(self, staging_dir: Path, target_dir: Path) -> None:
        target_dir.mkdir(parents=True, exist_ok=True)
        for filename in (*REQUIRED_MODEL_FILES, *OPTIONAL_MODEL_FILES):
            src = staging_dir / filename
            if src.is_file():
                shutil.move(str(src), str(target_dir / filename))
