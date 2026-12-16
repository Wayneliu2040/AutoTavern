"""Unified Python-side action masking, per-turn Move/Freeze caps, and action telemetry.

Shared by `trainer/train.py` and `trainer/eval_gate.py` so training rollouts and
external 1v7 evaluations enforce identical action constraints without modifying
or recompiling the Rust `taverngym` engine.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Dict, List, Optional

import numpy as np
import taverngym

from plugin.base import ActionMaskPlugin

TRACKED_CATEGORIES: List[str] = [
    "Move",
    "Freeze",
    "Buy",
    "Upgrade",
    "Sell",
    "Refresh",
    "Play",
    "EndTurn",
]


class ActionCatalog:
    """Dynamically classifies flat action IDs via `taverngym.action_name(aid)`."""

    def __init__(self) -> None:
        self.n_actions: int = int(taverngym.N_ACTIONS)
        self.names: List[str] = [str(taverngym.action_name(i)) for i in range(self.n_actions)]
        self.category_indices: Dict[str, List[int]] = {}
        for i, name in enumerate(self.names):
            cat = name.split("(", 1)[0].split(" ", 1)[0]
            self.category_indices.setdefault(cat, []).append(i)

        self.category_masks: Dict[str, np.ndarray] = {}
        for cat, idxs in self.category_indices.items():
            m = np.zeros(self.n_actions, dtype=np.bool_)
            m[idxs] = True
            self.category_masks[cat] = m

        self.move_mask: np.ndarray = self.category_masks.get("Move", np.zeros(self.n_actions, dtype=np.bool_))
        self.freeze_mask: np.ndarray = self.category_masks.get("Freeze", np.zeros(self.n_actions, dtype=np.bool_))
        self.end_turn_mask: np.ndarray = self.category_masks.get("EndTurn", np.zeros(self.n_actions, dtype=np.bool_))
        end_idxs = self.category_indices.get("EndTurn", [0])
        self.end_turn_id: int = int(end_idxs[0])

        # Vectorized mapping: action_id -> index in TRACKED_CATEGORIES (or -1 if other)
        self.action_to_tracked = np.full(self.n_actions, -1, dtype=np.int32)
        for ci, cat in enumerate(TRACKED_CATEGORIES):
            for aid in self.category_indices.get(cat, []):
                self.action_to_tracked[aid] = ci

    def is_move(self, actions: np.ndarray) -> np.ndarray:
        return self.move_mask[actions]

    def is_freeze(self, actions: np.ndarray) -> np.ndarray:
        return self.freeze_mask[actions]

    def is_end_turn(self, actions: np.ndarray) -> np.ndarray:
        return self.end_turn_mask[actions]


_CATALOG_SINGLETON: Optional[ActionCatalog] = None


def get_action_catalog() -> ActionCatalog:
    global _CATALOG_SINGLETON
    if _CATALOG_SINGLETON is None:
        _CATALOG_SINGLETON = ActionCatalog()
    return _CATALOG_SINGLETON


class TurnActionMaskController(ActionMaskPlugin):
    """Enforces per-turn Move and Freeze caps across vectorized environment slots.

    - `max_moves_per_turn`: -1 = unlimited, 0 = disabled, >0 = max Move actions per turn.
    - `max_freezes_per_turn`: -1 = unlimited, 0 = disabled, >0 = max Freeze actions per turn.
    - Automatically resets per-slot counters when:
      1) `EndTurn` is executed,
      2) `done` is True, or
      3) `obs["features"][:, 0]` (encoded as `g.turn / 20.0`) changes (e.g., forced turn
         transition after hitting `turn_action_caps`).
    - Fallback safety: if masking would leave a ready slot with an all-False mask while the
      raw mask had legal actions, the original raw mask is restored to prevent NaN sampling.
    """

    def __init__(
        self,
        n_slots: int,
        *,
        max_moves_per_turn: int = 1,
        max_freezes_per_turn: int = 1,
        catalog: Optional[ActionCatalog] = None,
    ) -> None:
        self.n_slots = int(n_slots)
        self.max_moves_per_turn = int(max_moves_per_turn)
        self.max_freezes_per_turn = int(max_freezes_per_turn)
        self.catalog = catalog or get_action_catalog()
        self.moves_used = np.zeros(self.n_slots, dtype=np.int32)
        self.freezes_used = np.zeros(self.n_slots, dtype=np.int32)
        self.last_turn = np.full(self.n_slots, -1, dtype=np.int32)
        self.fallback_count: int = 0

    def reset_slots(self, mask: np.ndarray) -> None:
        if np.any(mask):
            self.moves_used[mask] = 0
            self.freezes_used[mask] = 0
            self.last_turn[mask] = -1

    def apply_mask(
        self,
        obs_features: np.ndarray,
        raw_action_mask: np.ndarray,
        ready: np.ndarray,
    ) -> np.ndarray:
        """Return effective boolean action mask `[n_slots, N_ACTIONS]`."""
        # `obs.rs:169`: features[:, 0] == g.turn as f32 / 20.0
        cur_turn = np.rint(obs_features[:, 0] * 20.0).astype(np.int32)
        turn_changed = ready & (self.last_turn != cur_turn)
        if np.any(turn_changed):
            self.moves_used[turn_changed] = 0
            self.freezes_used[turn_changed] = 0
            self.last_turn[turn_changed] = cur_turn[turn_changed]

        masked = raw_action_mask.copy()
        if self.max_moves_per_turn >= 0:
            block_move = ready & (self.moves_used >= self.max_moves_per_turn)
            if np.any(block_move):
                masked[block_move] &= ~self.catalog.move_mask

        if self.max_freezes_per_turn >= 0:
            block_freeze = ready & (self.freezes_used >= self.max_freezes_per_turn)
            if np.any(block_freeze):
                masked[block_freeze] &= ~self.catalog.freeze_mask

        # Fallback guard: never allow a ready slot with legal raw actions to become all-False
        bad = ready & raw_action_mask.any(axis=1) & (~masked.any(axis=1))
        if np.any(bad):
            masked[bad] = raw_action_mask[bad]
            self.fallback_count += int(bad.sum())

        return masked

    def record_step(
        self,
        actions: np.ndarray,
        ready: np.ndarray,
        dones: np.ndarray,
    ) -> None:
        """Update per-turn counters after `env.step(actions)`."""
        acted_move = ready & self.catalog.is_move(actions)
        if np.any(acted_move):
            self.moves_used[acted_move] += 1

        acted_freeze = ready & self.catalog.is_freeze(actions)
        if np.any(acted_freeze):
            self.freezes_used[acted_freeze] += 1

        ended_turn = ready & self.catalog.is_end_turn(actions)
        if np.any(ended_turn):
            self.moves_used[ended_turn] = 0
            self.freezes_used[ended_turn] = 0

        if np.any(dones):
            self.moves_used[dones] = 0
            self.freezes_used[dones] = 0
            self.last_turn[dones] = -1


@dataclass
class ActionStatsTracker:
    """Counts executed actions by category across ready steps."""

    catalog: ActionCatalog
    total_steps: int = 0
    counts_arr: Optional[np.ndarray] = None

    def __post_init__(self) -> None:
        if self.counts_arr is None:
            self.counts_arr = np.zeros(len(TRACKED_CATEGORIES), dtype=np.int64)

    def reset(self) -> None:
        self.total_steps = 0
        assert self.counts_arr is not None
        self.counts_arr.fill(0)

    def update(self, actions: np.ndarray, ready: np.ndarray) -> None:
        assert self.counts_arr is not None
        if not np.any(ready):
            return
        acted = actions[ready]
        self.total_steps += int(acted.shape[0])
        cat_ids = self.catalog.action_to_tracked[acted]
        valid = cat_ids >= 0
        if np.any(valid):
            np.add.at(self.counts_arr, cat_ids[valid], 1)

    def counts_by_category(self) -> Dict[str, int]:
        assert self.counts_arr is not None
        return {cat: int(self.counts_arr[i]) for i, cat in enumerate(TRACKED_CATEGORIES)}

    def fracs_by_category(self) -> Dict[str, float]:
        denom = max(1, self.total_steps)
        return {cat: round(cnt / denom, 4) for cat, cnt in self.counts_by_category().items()}

    def flat_fracs(self) -> Dict[str, float]:
        denom = max(1, self.total_steps)
        c = self.counts_by_category()
        return {
            "move_frac": round(c["Move"] / denom, 4),
            "freeze_frac": round(c["Freeze"] / denom, 4),
            "buy_frac": round(c["Buy"] / denom, 4),
            "upgrade_frac": round(c["Upgrade"] / denom, 4),
            "sell_frac": round(c["Sell"] / denom, 4),
            "refresh_frac": round(c["Refresh"] / denom, 4),
            "play_frac": round(c["Play"] / denom, 4),
            "end_frac": round(c["EndTurn"] / denom, 4),
        }
