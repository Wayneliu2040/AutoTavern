"""Minimal plugin protocols for decoupled AutoTavern RL training & evaluation."""

from __future__ import annotations

from abc import ABC, abstractmethod
from typing import Any, Dict, Optional

import numpy as np


class ActionMaskPlugin(ABC):
    """Transforms legal action masks and tracks per-turn action state."""

    @abstractmethod
    def apply_mask(
        self,
        obs_features: np.ndarray,
        raw_action_mask: np.ndarray,
        ready: np.ndarray,
    ) -> np.ndarray:
        """Return effective boolean mask `[n_slots, n_actions]`."""

    @abstractmethod
    def record_step(
        self,
        actions: np.ndarray,
        ready: np.ndarray,
        dones: np.ndarray,
    ) -> None:
        """Update internal counters after stepping the environment."""


class RewardPlugin(ABC):
    """Computes additive step/terminal reward adjustments without mutating core PPO."""

    name: str = "reward_plugin"

    def is_enabled(self) -> bool:
        return True

    @abstractmethod
    def transform_rewards(
        self,
        *,
        obs_features: np.ndarray,
        obs_cards: Optional[np.ndarray] = None,
        actions: np.ndarray,
        ready: np.ndarray,
        rewards: np.ndarray,
        dones: np.ndarray,
        places: np.ndarray,
        global_step: int,
    ) -> np.ndarray:
        """Return modified `float32[n_slots]` rewards (must not mutate caller's array in-place unexpectedly)."""

    def state_summary(self, global_step: int) -> Dict[str, Any]:
        """Optional lightweight telemetry dict written to status.json."""
        return {}


class EvalPlugin(ABC):
    """External evaluator hook invoked during periodic and end-of-run evaluation."""

    name: str = "eval_plugin"

    @abstractmethod
    def evaluate(
        self,
        model: Any,
        *,
        device: Any,
        global_step: int,
        extra_meta: Optional[Dict[str, Any]] = None,
    ) -> Dict[str, Any]:
        """Run evaluation and return JSON-serializable metrics dict."""
