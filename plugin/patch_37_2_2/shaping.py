"""Optional, decaying Python-side reward shaping for breaking Tier-1 stagnation & guiding synergies.

Disabled by default (`pace_coef == 0.0` and `archetype_coef == 0.0`), guaranteeing 100%
backward compatibility when off. Uses ONLY verified `obs["features"]` indices from
`AutoTavern/crates/taverngym/src/obs.rs` with bounds checks and zero-fallback safety.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any, Dict, Optional

import numpy as np
import taverngym

from .action_control import ActionCatalog, get_action_catalog

# Dynamically derive observation offsets from `taverngym.layout()` so plugin stays ABI-portable
_LAYOUT = dict(taverngym.layout())
_GLOBAL_TOTAL_F: int = (
    int(_LAYOUT["GLOBAL_F"])
    + int(_LAYOUT["N_QUESTS"]) * int(_LAYOUT["QUEST_F"])
    + int(_LAYOUT["PENDING_KINDS"])
)
MINION_F: int = int(_LAYOUT["MINION_F"])
ITEM_F: int = int(_LAYOUT["ITEM_F"])
N_BOARD: int = int(_LAYOUT["N_BOARD"])
N_HAND: int = int(_LAYOUT["N_HAND"])
N_SHOP: int = int(_LAYOUT["N_SHOP"])
OFF_BOARD: int = _GLOBAL_TOTAL_F
OFF_HAND: int = OFF_BOARD + N_BOARD * MINION_F
OFF_SHOP: int = OFF_HAND + N_HAND * ITEM_F

# Verified global float indices in `obs.rs` (0-based from `g.turn / 20.0`)
IDX_TURN = 0           # g.turn / 20.0
IDX_HEALTH = 5         # pl.health / 40.0
IDX_GOLD = 7           # pl.gold / 10.0
IDX_TIER = 10          # pl.tier / 6.0
IDX_GEM_ATK = 31       # pl.stats.gem_atk / 5.0
IDX_GEM_HP = 32        # pl.stats.gem_hp / 5.0
IDX_BOARD_LEN = 33     # pl.board.len() / 7.0
IDX_TAVERN_ATK = 38    # pl.stats.tavern_atk / 10.0
IDX_TAVERN_HP = 39     # pl.stats.tavern_hp / 10.0
IDX_LOBBY_RACES = 42   # 11 bits: 42..53
N_RACES = 11

# Verified race bit indices matching `types.rs::Races::NAMES`
RACE_BEAST = 0
RACE_DEMON = 1
RACE_DRAGON = 2
RACE_ELEMENTAL = 3
RACE_MECH = 4
RACE_MURLOC = 5
RACE_PIRATE = 6
RACE_QUILBOAR = 7
RACE_UNDEAD = 8
RACE_ABERRATION = 9
RACE_NAGA = 10

# Verified MINION_F internal offsets (`obs.rs:62-92`)
M_PRESENT = 0
M_ATK = 1              # atk / 10.0
M_HP = 2               # hp / 10.0
M_TIER = 4             # tier / 6.0
M_GOLDEN = 5
M_KW_START = 8         # 13 keyword bits: 8..21
M_KW_END = 21
M_RACE_START = 21      # 11 race bits: 21..32
M_RACE_END = 32

# Key keyword offsets inside `M_KW_START..M_KW_END`
KW_DIVINE_SHIELD = M_KW_START + 1
KW_REBORN = M_KW_START + 5
KW_MAGNETIC = M_KW_START + 8
KW_DEATHRATTLE = M_KW_START + 10

# ITEM_F internal offsets (`obs.rs:94-110`)
I_PRESENT = 0
I_IS_MINION = 1
I_BODY = 9

# Sensible initial turn priors (smoothly adapted via EMA from live training rollouts)
MAX_TRACKED_TURN = 30
_INIT_REF_TIER = np.array(
    [1.0, 1.0, 1.8, 2.0, 2.6, 3.0, 3.5, 4.0, 4.4, 4.8, 5.0, 5.3, 5.5]
    + [5.5] * (MAX_TRACKED_TURN - 12),
    dtype=np.float32,
)
_INIT_REF_POWER = np.array(
    [2.0, 3.0, 7.0, 13.0, 21.0, 32.0, 46.0, 65.0, 90.0, 120.0, 155.0, 195.0, 240.0]
    + [280.0] * (MAX_TRACKED_TURN - 12),
    dtype=np.float32,
)

# Spell-friendly tribes (reward buying tavern spells when committed)
_SPELL_FRIENDLY_RACES = {RACE_MURLOC, RACE_NAGA, RACE_PIRATE, RACE_ELEMENTAL}


@dataclass
class ShapingConfig:
    """Configuration for optional pace (turn x power/tier) and archetype synergy shaping."""

    pace_coef: float = 0.0
    pace_decay_steps: int = 5_000_000
    archetype_coef: float = 0.0
    archetype_decay_steps: int = 5_000_000
    midgame_turn: int = 6
    ema_alpha: float = 0.02

    def is_enabled(self) -> bool:
        return (self.pace_coef != 0.0) or (self.archetype_coef != 0.0)

    def current_pace_coef(self, global_step: int) -> float:
        if self.pace_coef == 0.0:
            return 0.0
        if self.pace_decay_steps <= 0:
            return float(self.pace_coef)
        frac = max(0.0, 1.0 - float(global_step) / float(self.pace_decay_steps))
        return float(self.pace_coef) * frac

    def current_archetype_coef(self, global_step: int) -> float:
        if self.archetype_coef == 0.0:
            return 0.0
        if self.archetype_decay_steps <= 0:
            return float(self.archetype_coef)
        frac = max(0.0, 1.0 - float(global_step) / float(self.archetype_decay_steps))
        return float(self.archetype_coef) * frac

    def to_dict(self) -> Dict[str, Any]:
        return {
            "pace_coef": self.pace_coef,
            "pace_decay_steps": self.pace_decay_steps,
            "archetype_coef": self.archetype_coef,
            "archetype_decay_steps": self.archetype_decay_steps,
            "midgame_turn": self.midgame_turn,
        }


class StrategyShaper:
    """Vectorized dynamic pace + race/archetype reward shaper."""

    def __init__(self, cfg: ShapingConfig, catalog: Optional[ActionCatalog] = None) -> None:
        self.cfg = cfg
        self.catalog = catalog or get_action_catalog()
        self.ref_tier_by_turn = _INIT_REF_TIER.copy()
        self.ref_power_by_turn = _INIT_REF_POWER.copy()

        # Precompute fast action-category masks & slot index maps
        n_act = self.catalog.n_actions
        self._is_buy = self.catalog.category_masks.get("Buy", np.zeros(n_act, dtype=np.bool_))
        self._is_sell = self.catalog.category_masks.get("Sell", np.zeros(n_act, dtype=np.bool_))
        self._is_upgrade = self.catalog.category_masks.get("Upgrade", np.zeros(n_act, dtype=np.bool_))
        self._is_refresh = self.catalog.category_masks.get("Refresh", np.zeros(n_act, dtype=np.bool_))
        self._is_play = self.catalog.category_masks.get("Play", np.zeros(n_act, dtype=np.bool_))
        self._is_magnetize = self.catalog.category_masks.get("Magnetize", np.zeros(n_act, dtype=np.bool_))
        self._is_cancel = self.catalog.category_masks.get("Cancel", np.zeros(n_act, dtype=np.bool_))

        buy_idxs = self.catalog.category_indices.get("Buy", [])
        sell_idxs = self.catalog.category_indices.get("Sell", [])
        self._buy_base = int(buy_idxs[0]) if buy_idxs else 8
        self._sell_base = int(sell_idxs[0]) if sell_idxs else 16

    def _compute_board_power(self, obs_features: np.ndarray) -> np.ndarray:
        """Estimate board combat power proxy `[n_slots]` from board minion stats & keywords."""
        n = obs_features.shape[0]
        if obs_features.shape[1] < OFF_BOARD + N_BOARD * MINION_F:
            return np.zeros(n, dtype=np.float32)
        board = obs_features[:, OFF_BOARD : OFF_BOARD + N_BOARD * MINION_F].reshape(n, N_BOARD, MINION_F)
        present = board[:, :, M_PRESENT] > 0.5
        atk = np.maximum(0.0, board[:, :, M_ATK] * 10.0)
        hp = np.maximum(0.0, board[:, :, M_HP] * 10.0)
        golden = board[:, :, M_GOLDEN] * 2.0
        kw_cnt = board[:, :, M_KW_START:M_KW_END].sum(axis=-1) * 1.5
        power = np.where(present, atk + hp + golden + kw_cnt, 0.0).sum(axis=1)
        return power.astype(np.float32)

    def _update_turn_references(
        self,
        turns: np.ndarray,
        tiers: np.ndarray,
        powers: np.ndarray,
        ready: np.ndarray,
    ) -> None:
        """EMA-update per-turn reference tier and board power from active slots."""
        if not np.any(ready):
            return
        alpha = self.cfg.ema_alpha
        r_turns = np.clip(turns[ready], 1, MAX_TRACKED_TURN)
        r_tiers = tiers[ready]
        r_powers = powers[ready]
        for t in np.unique(r_turns):
            m = r_turns == t
            t_idx = int(t)
            mean_tier = float(np.mean(r_tiers[m]))
            mean_pow = float(np.mean(r_powers[m]))
            if mean_tier > 0.0:
                self.ref_tier_by_turn[t_idx] = (1.0 - alpha) * self.ref_tier_by_turn[t_idx] + alpha * mean_tier
            self.ref_power_by_turn[t_idx] = (1.0 - alpha) * self.ref_power_by_turn[t_idx] + alpha * mean_pow

    def compute_step_shaping(
        self,
        obs_features: np.ndarray,
        actions: np.ndarray,
        ready: np.ndarray,
        global_step: int,
    ) -> np.ndarray:
        """Return per-slot shaping delta `float32[n_slots]` (all zeros when disabled or decayed)."""
        n = obs_features.shape[0]
        out = np.zeros(n, dtype=np.float32)
        if not self.cfg.is_enabled() or not np.any(ready):
            return out

        pace_w = self.cfg.current_pace_coef(global_step)
        arch_w = self.cfg.current_archetype_coef(global_step)
        if pace_w == 0.0 and arch_w == 0.0:
            return out

        feat_dim = obs_features.shape[1]
        if feat_dim <= IDX_TIER:
            return out

        turns = np.rint(obs_features[:, IDX_TURN] * 20.0).astype(np.int32)
        tiers = np.rint(obs_features[:, IDX_TIER] * 6.0).astype(np.float32)
        board_len = (
            np.rint(obs_features[:, IDX_BOARD_LEN] * 7.0).astype(np.int32)
            if feat_dim > IDX_BOARD_LEN
            else np.zeros(n, dtype=np.int32)
        )
        powers = self._compute_board_power(obs_features)

        if pace_w != 0.0:
            self._update_turn_references(turns, tiers, powers, ready)
            pace_delta = self._compute_pace_delta(obs_features, actions, ready, turns, tiers, board_len, powers)
            out += pace_w * pace_delta

        if arch_w != 0.0 and feat_dim >= OFF_SHOP + N_SHOP * ITEM_F:
            arch_delta = self._compute_archetype_delta(obs_features, actions, ready)
            out += arch_w * arch_delta

        return out

    def _compute_pace_delta(
        self,
        obs_features: np.ndarray,
        actions: np.ndarray,
        ready: np.ndarray,
        turns: np.ndarray,
        tiers: np.ndarray,
        board_len: np.ndarray,
        powers: np.ndarray,
    ) -> np.ndarray:
        n = obs_features.shape[0]
        delta = np.zeros(n, dtype=np.float32)
        feat_dim = obs_features.shape[1]
        has_shop = feat_dim >= OFF_SHOP + N_SHOP * ITEM_F

        for i in np.flatnonzero(ready):
            t = int(turns[i])
            if t < 1:
                continue  # skip HeroSelect (turn 0)
            t_idx = min(t, MAX_TRACKED_TURN)
            cur_tier = float(tiers[i])
            ref_tier = float(self.ref_tier_by_turn[t_idx])
            ref_pow = max(1.0, float(self.ref_power_by_turn[t_idx]))
            pow_ratio = float(powers[i]) / ref_pow
            tier_gap = ref_tier - cur_tier

            act = int(actions[i])
            is_buy = bool(self._is_buy[act])
            is_sell = bool(self._is_sell[act])
            is_upg = bool(self._is_upgrade[act])
            is_ref = bool(self._is_refresh[act])
            is_cancel = bool(self._is_cancel[act])

            shop_tier = 0.0
            if is_buy and has_shop:
                s_idx = act - self._buy_base
                if 0 <= s_idx < N_SHOP:
                    base = OFF_SHOP + s_idx * ITEM_F
                    if obs_features[i, base + I_PRESENT] > 0.5 and obs_features[i, base + I_IS_MINION] > 0.5:
                        shop_tier = float(obs_features[i, base + I_BODY + M_TIER] * 6.0)

            score = 0.0
            if is_cancel:
                # Strictly penalize Cancel to prevent Play -> Cancel / HeroPower -> Cancel reward hacking
                delta[i] = -0.50
                continue

            is_weak = (t <= 4 and board_len[i] < min(t, 4)) or (pow_ratio < 0.85)
            is_tier_lag = (t >= self.cfg.midgame_turn) and (tier_gap >= 0.5 or cur_tier <= 2.0)
            is_power_surplus = (t >= 3) and (pow_ratio >= 1.15) and (cur_tier < 5.0)

            if is_weak:
                # Only reward irreversible Buy (never Play, which can be cancelled for free!)
                if is_buy:
                    score += 0.35
                elif is_sell:
                    score -= 0.30
                elif is_ref:
                    score -= 0.15

            if is_tier_lag:
                if is_upg:
                    score += 0.80
                elif is_ref:
                    score -= 0.35
                elif is_buy and shop_tier > 0.0 and shop_tier <= 2.0 and cur_tier <= 2.0:
                    score -= 0.15

            if is_power_surplus and not is_weak:
                if is_upg:
                    score += 0.55
                elif is_buy and shop_tier > 0.0 and (shop_tier <= max(1.0, cur_tier - 1.0) or cur_tier <= 2.0):
                    score -= 0.15

            delta[i] = float(np.clip(score, -1.0, 1.0))
        return delta

    def _compute_archetype_delta(
        self,
        obs_features: np.ndarray,
        actions: np.ndarray,
        ready: np.ndarray,
    ) -> np.ndarray:
        n = obs_features.shape[0]
        delta = np.zeros(n, dtype=np.float32)

        lobby_races = obs_features[:, IDX_LOBBY_RACES : IDX_LOBBY_RACES + N_RACES] > 0.5  # [N, 11]
        board = obs_features[:, OFF_BOARD : OFF_BOARD + N_BOARD * MINION_F].reshape(n, N_BOARD, MINION_F)
        hand = obs_features[:, OFF_HAND : OFF_HAND + N_HAND * ITEM_F].reshape(n, N_HAND, ITEM_F)

        for i in np.flatnonzero(ready):
            active_lobby = lobby_races[i]  # bool[11]
            if not np.any(active_lobby):
                continue

            # Count active-lobby races across board + hand minions
            b_pres = board[i, :, M_PRESENT] > 0.5
            b_races = (board[i, :, M_RACE_START:M_RACE_END] > 0.5) & b_pres[:, None]
            h_pres = (hand[i, :, I_PRESENT] > 0.5) & (hand[i, :, I_IS_MINION] > 0.5)
            h_races = (hand[i, :, I_BODY + M_RACE_START : I_BODY + M_RACE_END] > 0.5) & h_pres[:, None]

            race_counts = (b_races.sum(axis=0) + h_races.sum(axis=0)) * active_lobby.astype(np.int32)
            top_race = int(np.argmax(race_counts))
            top_count = int(race_counts[top_race])
            distinct_races = int(np.sum(race_counts > 0))
            is_tribal = top_count >= 2
            is_menagerie = (distinct_races >= 3) and (top_count <= 2)

            act = int(actions[i])
            score = 0.0

            if self._is_magnetize[act]:
                if active_lobby[RACE_MECH]:
                    score += 0.35

            elif self._is_buy[act]:
                s_idx = act - self._buy_base
                if 0 <= s_idx < N_SHOP:
                    s_base = OFF_SHOP + s_idx * ITEM_F
                    s_pres = obs_features[i, s_base + I_PRESENT] > 0.5
                    s_is_minion = obs_features[i, s_base + I_IS_MINION] > 0.5
                    if s_pres and s_is_minion:
                        s_races = (obs_features[i, s_base + I_BODY + M_RACE_START : s_base + I_BODY + M_RACE_END] > 0.5) & active_lobby
                        if is_tribal:
                            if s_races[top_race]:
                                score += 0.40
                                # Race-specific synergy bonus using verified obs features
                                tavern_buffed = (obs_features[i, IDX_TAVERN_ATK] + obs_features[i, IDX_TAVERN_HP]) > 0.05
                                gem_buffed = (obs_features[i, IDX_GEM_ATK] + obs_features[i, IDX_GEM_HP]) > 0.05
                                has_dr_reborn = (
                                    obs_features[i, s_base + I_BODY + KW_DEATHRATTLE] > 0.5
                                    or obs_features[i, s_base + I_BODY + KW_REBORN] > 0.5
                                )
                                has_mech_kw = (
                                    obs_features[i, s_base + I_BODY + KW_MAGNETIC] > 0.5
                                    or obs_features[i, s_base + I_BODY + KW_DIVINE_SHIELD] > 0.5
                                )
                                if top_race in (RACE_ELEMENTAL, RACE_DEMON) and tavern_buffed:
                                    score += 0.15
                                elif top_race == RACE_QUILBOAR and gem_buffed:
                                    score += 0.15
                                elif top_race in (RACE_UNDEAD, RACE_BEAST) and has_dr_reborn:
                                    score += 0.15
                                elif top_race == RACE_MECH and has_mech_kw:
                                    score += 0.15
                            elif top_count >= 3 and np.any(s_races):
                                # Off-tribe minion while strongly committed to top_race
                                score -= 0.20
                        elif is_menagerie and np.any(s_races):
                            # Reward adding a new active tribe to menagerie board
                            adds_new_tribe = np.any(s_races & (race_counts == 0))
                            if adds_new_tribe:
                                score += 0.35
                    elif s_pres and (not s_is_minion):
                        # Tavern spell purchase: bonus for spell-friendly committed tribes
                        if is_tribal and top_race in _SPELL_FRIENDLY_RACES:
                            score += 0.20

            elif self._is_sell[act] and is_tribal:
                b_idx = act - self._sell_base
                if 0 <= b_idx < N_BOARD and b_pres[b_idx]:
                    if b_races[b_idx, top_race] and active_lobby[top_race]:
                        # Selling a core-tribe unit (extra penalty if golden)
                        is_gold = board[i, b_idx, M_GOLDEN] > 0.5
                        score -= 0.40 if is_gold else 0.25
                    elif top_count >= 3 and not b_races[b_idx, top_race]:
                        # Selling off-tribe filler while committed
                        score += 0.10

            delta[i] = float(np.clip(score, -1.0, 1.0))
        return delta

    def state_summary(self, global_step: int) -> Dict[str, Any]:
        return {
            "pace_coef_cur": round(self.cfg.current_pace_coef(global_step), 6),
            "archetype_coef_cur": round(self.cfg.current_archetype_coef(global_step), 6),
            "ref_tier_t6": round(float(self.ref_tier_by_turn[6]), 2),
            "ref_tier_t9": round(float(self.ref_tier_by_turn[9]), 2),
            "ref_power_t6": round(float(self.ref_power_by_turn[6]), 1),
        }
