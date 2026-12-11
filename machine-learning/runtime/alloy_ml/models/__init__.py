"""Model loaders and inference wrappers for alloy-ml."""

from alloy_ml.models.game_classifier import (
    GameClassifier,
    select_execution_providers,
)

__all__ = ["GameClassifier", "select_execution_providers"]
