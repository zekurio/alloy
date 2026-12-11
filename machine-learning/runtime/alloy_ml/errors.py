"""Domain error types raised by alloy-ml internals."""

from __future__ import annotations


class InvalidModelNameError(ValueError):
    """Raised when a requested model name contains unsafe path characters."""


class InvalidImageError(ValueError):
    """Raised when an uploaded image cannot be decoded or uses an unsupported format."""


class ModelNotFoundError(LookupError):
    """Raised when a model is absent from the local cache and no remote source is configured."""


class ModelUnavailableError(RuntimeError):
    """Raised when a model cannot be loaded because offline mode or a remote download failed."""
