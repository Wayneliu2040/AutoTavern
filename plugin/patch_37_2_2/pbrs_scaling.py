"""Turn-level Potential-Based Reward Shaping (PBRS) for Patch 37.2.2.

Mathematically immune to intra-turn action reward hacking (e.g. Play->Cancel,
Buy->Sell loops) because shaping delta `w * (gamma * Phi(s_t) - Phi(s_{t-1}))`
is emitted ONLY ONCE per turn (on `EndTurn`) based on the resulting warband state:
  - Early tempo & HP stability (T1..T4)
  - Midgame Tavern Tier progression (T4..T9)
  - Geometric stat scaling `log1p(total_atk + total_hp)` (T5+)
  - 21-Comp Core Synergy Potential (paired >= 2 distinct core pieces + multiplier bonus)
"""

from __future__ import annotations

from pathlib import Path
from typing import Any, Dict, Optional

import numpy as np
import taverngym

from plugin.base import RewardPlugin
from .action_control import ActionCatalog, get_action_catalog
from .role_encoder import (
    DEFAULT_CARD_ROLES_JSON,
    MULTIPLIER_ORDER,
    ROLE_KEYWORD_ORDER,
    CardRoleTables,
    build_card_role_tables,
)
from .shaping import (
    IDX_BOARD_LEN,
    IDX_HEALTH,
    IDX_LOBBY_RACES,
    IDX_TIER,
    IDX_TURN,
    M_ATK,
    M_HP,
    M_PRESENT,
    MINION_F,
    N_BOARD,
    N_RACES,
    OFF_BOARD,
)

IDX_ARMOR = 6  # pl.armor / 20.0 in AutoTavern obs.rs

# Exact obs_cards slices from AutoTavern `obs.rs` (total 124)
C_BOARD_START = 19
C_BOARD_END = 26
C_HAND_START = 26
C_HAND_END = 36


# Real 37.2.2 human median total warband stats (atk+hp) by turn for late-game scaling pressure.
# Index = turn (0..15+); calibrated from 7 live Patch 37.2.2 Power.log games (858 real boards).
_HUMAN_TARGET_STATS = np.array(
    [
        5.0,      # T0
        5.0,      # T1
        6.0,      # T2
        20.0,     # T3
        33.0,     # T4
        47.0,     # T5
        80.0,     # T6
        112.0,    # T7
        176.0,    # T8
        240.0,    # T9
        804.0,    # T10
        1150.0,   # T11
        1658.0,   # T12
        6840.0,   # T13
        8298.0,   # T14
        26350.0,  # T15+
    ],
    dtype=np.float32,
)


class TurnPBRSRewardPlugin(RewardPlugin):
    """Turn-end PBRS combining 3-phase economy->scaling curve, 21-comp synergy, and human-calibrated pressure."""

    name = "turn_pbrs_scaling"

    def __init__(
        self,
        *,
        coef: float = 0.08,
        decay_steps: int = 15_000_000,
        gamma: float = 0.998,
        cancel_penalty: float = 0.001,
        early_weight: float = 0.35,
        econ_weight: float = 0.0,
        tier_weight: float = 0.45,
        log_stats_weight: float = 0.45,
        comp_synergy_weight: float = 0.55,
        pressure_weight: float = 0.0,
        hp_safe_low: float = 12.0,
        hp_safe_high: float = 22.0,
        low_hp_tier_scale: float = 0.25,
        filter_by_lobby_races: bool = True,
        roles_json: Optional[str] = None,
        catalog: Optional[ActionCatalog] = None,
    ) -> None:
        self.coef = float(coef)
        self.decay_steps = int(decay_steps)
        self.gamma = float(gamma)
        self.cancel_penalty = float(cancel_penalty)
        self.early_weight = float(early_weight)
        self.econ_weight = float(econ_weight)
        self.tier_weight = float(tier_weight)
        self.log_stats_weight = float(log_stats_weight)
        self.comp_synergy_weight = float(comp_synergy_weight)
        self.pressure_weight = float(pressure_weight)
        self.hp_safe_low = float(hp_safe_low)
        self.hp_safe_high = float(max(hp_safe_high, hp_safe_low + 1.0))
        self.low_hp_tier_scale = float(np.clip(low_hp_tier_scale, 0.0, 1.0))
        self.filter_by_lobby_races = bool(filter_by_lobby_races)

        self.catalog = catalog or get_action_catalog()
        self._end_turn_id = int(self.catalog.end_turn_id)
        self._is_cancel = self.catalog.category_masks.get(
            "Cancel", np.zeros(self.catalog.n_actions, dtype=np.bool_)
        )
        r_path = Path(roles_json) if roles_json else DEFAULT_CARD_ROLES_JSON
        self.tables: CardRoleTables = build_card_role_tables(r_path)
        self._n_cards = int(taverngym.N_CARDS)
        econ_col = len(MULTIPLIER_ORDER) + ROLE_KEYWORD_ORDER.index("economy_engine")
        self._is_economy: np.ndarray = (
            self.tables.matrix[:, econ_col] > 0.5
            if self.tables.matrix.shape[1] > econ_col
            else np.zeros(self._n_cards, dtype=np.bool_)
        )

        # Lazily initialized per-slot state (adapts automatically to any n_slots)
        self._prev_phi: Optional[np.ndarray] = None
        self._has_prev: Optional[np.ndarray] = None
        self.last_delta_sum: float = 0.0
        self._ema_phi: float = 0.0
        self._ema_comp_score: float = 0.0

    def is_enabled(self) -> bool:
        return self.coef != 0.0

    def current_coef(self, global_step: int) -> float:
        if self.coef == 0.0:
            return 0.0
        if self.decay_steps <= 0:
            return self.coef
        frac = max(0.0, 1.0 - float(global_step) / float(self.decay_steps))
        return self.coef * frac

    def _ensure_buffers(self, n_slots: int) -> None:
        if self._prev_phi is None or len(self._prev_phi) != n_slots:
            self._prev_phi = np.zeros(n_slots, dtype=np.float32)
            self._has_prev = np.zeros(n_slots, dtype=np.bool_)

    def compute_potential(
        self,
        obs_features: np.ndarray,
        obs_cards: Optional[np.ndarray],
        indices: np.ndarray,
    ) -> tuple[np.ndarray, np.ndarray]:
        """Compute state potential Phi(s) and comp synergy score for selected slot indices."""
        m = len(indices)
        phi = np.zeros(m, dtype=np.float32)
        comp_scores = np.zeros(m, dtype=np.float32)
        if m == 0:
            return phi, comp_scores

        feats = obs_features[indices]
        turns = np.rint(feats[:, IDX_TURN] * 20.0).astype(np.int32)
        tiers = np.clip(np.rint(feats[:, IDX_TIER] * 6.0), 1.0, 6.0).astype(np.float32)
        health_norm = np.clip(feats[:, IDX_HEALTH], 0.0, 1.5).astype(np.float32)
        armor_norm = np.clip(feats[:, IDX_ARMOR], 0.0, 2.0).astype(np.float32)
        eff_hp = health_norm * 40.0 + armor_norm * 20.0
        board_len = np.clip(np.rint(feats[:, IDX_BOARD_LEN] * 7.0), 0.0, 7.0).astype(np.float32)

        # Total board atk + hp (un-normalized from obs.rs /10.0)
        board = feats[:, OFF_BOARD : OFF_BOARD + N_BOARD * MINION_F].reshape(m, N_BOARD, MINION_F)
        present = board[:, :, M_PRESENT] > 0.5
        atk = np.maximum(0.0, board[:, :, M_ATK] * 10.0)
        hp = np.maximum(0.0, board[:, :, M_HP] * 10.0)
        total_stats = np.where(present, atk + hp, 0.0).sum(axis=1)

        # 1) Early tempo & HP stability (strongest T1..T5, stays as healthy floor)
        target_fill = np.maximum(1.0, np.minimum(turns.astype(np.float32), 5.0))
        fill_ratio = np.minimum(1.0, board_len / target_fill)
        early_pot = 0.65 * fill_ratio + 0.35 * np.minimum(1.0, eff_hp / 40.0)

        # 2) Tavern tier progression with HP Safety Gate for greedy Tier 5/6 leveling:
        #    T1..T4 base progression is un-gated; T5..T6 bonus is damped when eff_hp is low
        #    so low-HP agents stabilize on T4 instead of greed-leveling and dying.
        base_tier_pot = np.minimum(tiers - 1.0, 3.0) / 5.0
        high_tier_extra = np.maximum(0.0, tiers - 4.0) / 5.0
        hp_frac = np.clip((eff_hp - self.hp_safe_low) / (self.hp_safe_high - self.hp_safe_low), 0.0, 1.0)
        hp_gate = self.low_hp_tier_scale + (1.0 - self.low_hp_tier_scale) * hp_frac
        tier_pot = base_tier_pot + high_tier_extra * hp_gate

        # 3) Geometric stat scaling: log1p(stats) rewards exponential growth (20 -> 100 -> 500 -> 2000)
        log_stats_pot = np.log1p(total_stats) / 6.5

        # 3b) Optional Reality-Calibrated Late-Game Pressure (Stage 3):
        #     Compares Turn 6+ board stats against real human median curve so the agent feels
        #     explicit pressure to break out of Tier 2/3 midgame plateaus into Tier 4-6 scaling.
        if self.pressure_weight != 0.0:
            t_idx = np.clip(turns, 0, len(_HUMAN_TARGET_STATS) - 1)
            target_s = _HUMAN_TARGET_STATS[t_idx]
            pace_ratio = np.clip(np.log1p(total_stats) / np.maximum(1.0, np.log1p(target_s)), 0.0, 1.4)
            # Ramp pressure smoothly from T6 (0.25x) to T9+ (1.0x)
            late_ramp = np.clip((turns.astype(np.float32) - 5.0) / 4.0, 0.0, 1.0)
            pressure_pot = late_ramp * pace_ratio
        else:
            pressure_pot = np.zeros(m, dtype=np.float32)

        # 4) 21-Comp Core Synergy + Early-Mid Economy Engine Potential (Phase-Scheduled!)
        econ_pot = np.zeros(m, dtype=np.float32)
        if obs_cards is not None and obs_cards.shape[1] >= C_HAND_END:
            cards_sub = obs_cards[indices]
            comp_mem = self.tables.comp_membership       # [N_CARDS, N_COMPS]
            comp_req = self.tables.comp_required_races   # [N_COMPS, 11]
            comp_w = self.tables.comp_weights            # [N_COMPS]
            is_mult = self.tables.is_multiplier          # [N_CARDS]
            is_econ = self._is_economy                   # [N_CARDS]
            n_cards = self._n_cards
            lobby_races = (
                feats[:, IDX_LOBBY_RACES : IDX_LOBBY_RACES + N_RACES] > 0.5
                if feats.shape[1] >= IDX_LOBBY_RACES + N_RACES
                else np.zeros((m, N_RACES), dtype=np.bool_)
            )

            for j in range(m):
                b_ids = cards_sub[j, C_BOARD_START:C_BOARD_END]
                h_ids = cards_sub[j, C_HAND_START:C_HAND_END]
                # Deduplicate card IDs per zone so buying duplicates doesn't fake distinct synergy
                b_uniq = np.unique(b_ids[(b_ids > 0) & (b_ids < n_cards)])
                h_uniq = np.unique(h_ids[(h_ids > 0) & (h_ids < n_cards)])
                if len(b_uniq) == 0 and len(h_uniq) == 0:
                    continue

                # Phase 1 (T2..T7): reward holding economy engines on board (decays smoothly to 0 by T9)
                if self.econ_weight != 0.0 and len(b_uniq) > 0:
                    t_j = int(turns[j])
                    if 2 <= t_j <= 8:
                        phase_w = 1.0 if t_j <= 6 else (0.6 if t_j == 7 else 0.25)
                        econ_cnt = float(np.sum(is_econ[b_uniq]))
                        econ_pot[j] = phase_w * min(1.0, econ_cnt / 2.0)

                counts = np.zeros(len(comp_w), dtype=np.float32)
                if len(b_uniq) > 0:
                    counts += comp_mem[b_uniq].sum(axis=0)
                if len(h_uniq) > 0:
                    # Hand pieces count 0.4x (rewards holding combo pieces before pivoting)
                    counts += 0.4 * comp_mem[h_uniq].sum(axis=0)
                # Filter comps to those achievable in the current 5-tribe lobby
                if self.filter_by_lobby_races and np.any(lobby_races[j]):
                    # Comp c is valid iff every required race bit of c is present in lobby_races[j]
                    missing_req = comp_req & (~lobby_races[j][None, :])
                    valid_mask = (~np.any(missing_req, axis=1)).astype(np.float32)
                else:
                    valid_mask = np.ones(len(comp_w), dtype=np.float32)
                # Subtract 1.0 so an isolated 1-off core card yields 0 bonus!
                paired = np.maximum(0.0, counts - 1.0)
                best_c = float(np.max(paired * comp_w * valid_mask)) if len(paired) > 0 else 0.0
                # Multiplier bonus only activates when paired with at least 2 core pieces
                has_mult_on_board = bool(len(b_uniq) > 0 and np.any(is_mult[b_uniq]))
                if has_mult_on_board and best_c >= 0.5:
                    best_c += 0.35
                comp_scores[j] = min(2.5, best_c)

        phi = (
            self.early_weight * early_pot
            + self.econ_weight * econ_pot
            + self.tier_weight * tier_pot
            + self.log_stats_weight * log_stats_pot
            + self.comp_synergy_weight * comp_scores
            + self.pressure_weight * pressure_pot
        ).astype(np.float32)
        return phi, comp_scores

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
        n_slots = obs_features.shape[0]
        self._ensure_buffers(n_slots)
        assert self._prev_phi is not None and self._has_prev is not None

        w = self.current_coef(global_step)
        out = rewards
        delta = np.zeros(n_slots, dtype=np.float32)

        # 1) Emit PBRS delta ONLY on EndTurn while w > 0 (strictly once per recruit turn)
        if w != 0.0:
            end_mask = ready & (actions == self._end_turn_id)
            end_idx = np.flatnonzero(end_mask)
            if len(end_idx) > 0:
                phi_new, comp_sc = self.compute_potential(obs_features, obs_cards, end_idx)
                for j, slot in enumerate(end_idx):
                    if self._has_prev[slot]:
                        diff = self.gamma * float(phi_new[j]) - float(self._prev_phi[slot])
                        delta[slot] = w * float(np.clip(diff, -1.5, 1.5))
                    self._prev_phi[slot] = phi_new[j]
                    self._has_prev[slot] = True
                self._ema_phi = 0.95 * self._ema_phi + 0.05 * float(np.mean(phi_new))
                self._ema_comp_score = 0.95 * self._ema_comp_score + 0.05 * float(np.mean(comp_sc))

        # 2) Constant belt-and-suspenders guard against Cancel spam (persists even after PBRS w decays to 0)
        if self.cancel_penalty > 0.0:
            cancel_mask = ready & self._is_cancel[actions]
            if np.any(cancel_mask):
                delta[cancel_mask] -= self.cancel_penalty

        # 3) Reset slot potential on episode end
        if np.any(dones):
            self._has_prev[dones] = False
            self._prev_phi[dones] = 0.0

        self.last_delta_sum = float(delta[ready].sum()) if np.any(ready) else 0.0
        if np.any(delta != 0.0):
            out = rewards.copy()
            out += delta
        return out

    def state_summary(self, global_step: int) -> Dict[str, Any]:
        return {
            "pbrs_coef_cur": round(self.current_coef(global_step), 6),
            "ema_phi": round(self._ema_phi, 4),
            "ema_comp_synergy": round(self._ema_comp_score, 4),
        }
