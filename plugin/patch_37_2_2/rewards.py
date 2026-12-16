"""Patch 37.2.2 pluggable reward modules (decoupled from core `trainer/train.py`)."""

from __future__ import annotations

from typing import Any, Dict, Optional

import numpy as np

from plugin.base import RewardPlugin
from .action_control import ActionCatalog, get_action_catalog
from .shaping import ShapingConfig, StrategyShaper

# Zero-sum top-heavy terminal placement reward curve (sum across 1..8 == 0.00).
# Compresses 4th-place coasting (+0.05) while boosting 1st-place win incentive (+1.50).
WIN_BOOST_PLACEMENT_REWARDS: Dict[int, float] = {
    1: 1.50,
    2: 0.75,
    3: 0.30,
    4: 0.05,
    5: -0.25,
    6: -0.55,
    7: -0.80,
    8: -1.00,
}


def remap_terminal_rewards(
    rewards: np.ndarray,
    dones: np.ndarray,
    places: np.ndarray,
    reward_mode: str,
) -> np.ndarray:
    """Optionally remap terminal placement rewards (e.g. zero-sum top-heavy `win_boost`)."""
    if reward_mode != "win_boost" or not np.any(dones):
        return rewards
    out = rewards.copy()
    for i in np.where(dones)[0]:
        p = int(places[i])
        if p in WIN_BOOST_PLACEMENT_REWARDS:
            out[i] = WIN_BOOST_PLACEMENT_REWARDS[p]
    return out


class WinBoostRewardPlugin(RewardPlugin):
    """Remaps terminal placement rewards to top-heavy zero-sum `win_boost` curve."""

    name = "win_boost"

    def __init__(self, mode: str = "win_boost", table: Optional[Dict[int, float]] = None) -> None:
        self.mode = str(mode)
        self.table: Dict[int, float] = (
            {int(k): float(v) for k, v in table.items()}
            if table is not None
            else dict(WIN_BOOST_PLACEMENT_REWARDS)
        )

    def is_enabled(self) -> bool:
        return self.mode == "win_boost"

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
        if not self.is_enabled() or not np.any(dones):
            return rewards
        out = rewards.copy()
        for i in np.where(dones)[0]:
            p = int(places[i])
            if p in self.table:
                out[i] = self.table[p]
        return out

    def state_summary(self, global_step: int) -> Dict[str, Any]:
        return {"reward_mode": self.mode}


class MovePenaltyRewardPlugin(RewardPlugin):
    """Applies a small per-step penalty when executing `Move` actions."""

    name = "move_penalty"

    def __init__(self, penalty: float = 0.0, catalog: Optional[ActionCatalog] = None) -> None:
        self.penalty = float(penalty)
        self.catalog = catalog or get_action_catalog()

    def is_enabled(self) -> bool:
        return self.penalty != 0.0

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
        if not self.is_enabled():
            return rewards
        move_hit = ready & self.catalog.is_move(actions)
        if not np.any(move_hit):
            return rewards
        out = rewards.copy()
        out[move_hit] += self.penalty
        return out

    def state_summary(self, global_step: int) -> Dict[str, Any]:
        return {"move_penalty": self.penalty}


class PaceArchetypeShapingPlugin(RewardPlugin):
    """Wraps 37.2.2 decaying pace + race-archetype shaping as a pluggable RewardPlugin."""

    name = "pace_archetype_shaping"

    def __init__(
        self,
        *,
        pace_coef: float = 0.0,
        pace_decay_steps: int = 5_000_000,
        archetype_coef: float = 0.0,
        archetype_decay_steps: int = 5_000_000,
        midgame_turn: int = 6,
        catalog: Optional[ActionCatalog] = None,
    ) -> None:
        self.cfg = ShapingConfig(
            pace_coef=float(pace_coef),
            pace_decay_steps=int(pace_decay_steps),
            archetype_coef=float(archetype_coef),
            archetype_decay_steps=int(archetype_decay_steps),
            midgame_turn=int(midgame_turn),
        )
        self.shaper = StrategyShaper(self.cfg, catalog=catalog)
        self.last_delta_sum: float = 0.0

    def is_enabled(self) -> bool:
        return self.cfg.is_enabled()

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
        if not self.is_enabled():
            self.last_delta_sum = 0.0
            return rewards
        delta = self.shaper.compute_step_shaping(obs_features, actions, ready, global_step)
        self.last_delta_sum = float(delta[ready].sum()) if np.any(ready) else 0.0
        if not np.any(delta != 0.0):
            return rewards
        out = rewards.copy()
        out += delta
        return out

    def state_summary(self, global_step: int) -> Dict[str, Any]:
        return self.shaper.state_summary(global_step)
