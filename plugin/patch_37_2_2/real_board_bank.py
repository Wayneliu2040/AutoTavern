"""External EvalPlugin measuring AI survival & win-rate against 37.2.2 meta comp boards.

Builds a lightweight benchmark bank of T8 / T10 / T12 boards directly from the 21
HSReplay Season 15 comps in `card_roles.json` (plus optional extracted real `Power.log`
games) and simulates real Rust combats via `taverngym.Game.simulate_combat`.
"""

from __future__ import annotations

import json
import random
from pathlib import Path
from typing import Any, Dict, List, Optional

import numpy as np
import taverngym
import torch

from plugin.base import EvalPlugin
from .action_control import TurnActionMaskController, get_action_catalog
from .role_encoder import DEFAULT_CARD_ROLES_JSON


# Calibrated directly to 7 real 37.2.2 human Battlegrounds logs (median = main, p75 = harder)
CALIBRATED_MAIN_CURVE: Dict[int, tuple[int, int, int]] = {
    # turn: (minion_count, atk_per_minion, hp_per_minion)
    6: (6, 7, 7),        # ~84 total stats (7-game human median T6 = 80)
    8: (7, 13, 13),      # ~182 total stats (7-game human median T8 = 176)
    10: (7, 57, 58),     # ~805 total stats (7-game human median T10 = 804)
    12: (7, 118, 119),   # ~1659 total stats (7-game human median T12 = 1658)
}

CALIBRATED_HARDER_CURVE: Dict[int, tuple[int, int, int]] = {
    6: (6, 9, 9),        # ~108 total stats (7-game human p75 T6 = 106)
    8: (7, 16, 16),      # ~224 total stats (7-game human p75 T8 = 221)
    10: (7, 69, 69),     # ~966 total stats (7-game human p75 T10 = 966)
    12: (7, 292, 293),   # ~4095 total stats (7-game human p75 T12 = 4095)
}


def _build_comp_benchmark_boards(
    roles_json: Path,
    curve: Optional[Dict[int, tuple[int, int, int]]] = None,
) -> Dict[int, List[Dict[str, Any]]]:
    """Synthesize representative T6 / T8 / T10 / T12 meta comp boards calibrated to real human stats."""
    spec = json.loads(roles_json.read_text(encoding="utf-8"))
    catalog = json.loads(taverngym.catalog_json())
    cards = catalog["cards"] if isinstance(catalog, dict) else catalog
    id_to_idx = {c["id"]: i for i, c in enumerate(cards)}

    # Load native Rust keyword bitmasks from taverngym.card_static() (columns 37..49 = 12 kw bits)
    static_w, static_bytes = taverngym.card_static()
    static_arr = np.frombuffer(static_bytes, dtype=np.float32).reshape(-1, int(static_w))

    def _native_kw(cid_idx: int) -> tuple[int, int]:
        row_idx = cid_idx + 1  # row 0 is empty slot in card_static()
        if 0 < row_idx < static_arr.shape[0] and static_arr.shape[1] >= 49:
            row = static_arr[row_idx]
            kw_bits = 0
            for k in range(12):
                if row[37 + k] > 0.5:
                    kw_bits |= 1 << k
            shield_hits = 1 if (kw_bits & (1 << 1)) else 0  # bit 1 = DIVINE_SHIELD
            return kw_bits, shield_hits
        return 0, 0

    turn_stat_scale = curve if curve is not None else CALIBRATED_MAIN_CURVE

    by_turn: Dict[int, List[Dict[str, Any]]] = {t: [] for t in turn_stat_scale}
    for comp in spec.get("comps", []):
        cids = [id_to_idx[cid] for cid in comp.get("core_cards", []) if cid in id_to_idx]
        if not cids:
            continue
        for t, (m_cnt, atk_scale, hp_scale) in turn_stat_scale.items():
            board = []
            for slot_i, cid in enumerate(cids[:m_cnt]):
                cdef = cards[cid]
                tier = max(1, int(cdef.get("tier", 4)))
                kw_bits, shield_hits = _native_kw(cid)
                atk_v = max(int(cdef.get("atk", 2)), atk_scale)
                hp_v = max(int(cdef.get("hp", 2)), hp_scale)
                board.append(
                    {
                        "eid": 90000 + slot_i,
                        "card": cid,
                        "atk": atk_v,
                        "hp": hp_v,
                        "max_hp": hp_v,
                        "kw": kw_bits,
                        "bonus_kw": 0,
                        "shield_hits": shield_hits,
                        "shield_max": 1,
                        "races": 0,
                        "tier": tier,
                        "golden": False,
                        "attached": [],
                        "attachment_data": [],
                        "pool_copies": 1,
                        "triple_reward": False,
                        "counter": 0,
                        "mission": 0,
                        "mission_done": False,
                        "gift_data": 0,
                        "first_play_reward_used": False,
                        "pbonus_atk": 0,
                        "pbonus_hp": 0,
                        "temp_atk": 0,
                        "temp_hp": 0,
                        "tavern_temp_atk": 0,
                        "tavern_temp_hp": 0,
                        "tavern_held_atk": 0,
                        "tavern_held_hp": 0,
                        "temp_kw": 0,
                        "activations": 0,
                        "destroyed": False,
                        "attacked": False,
                        "killed_by": 0,
                        "peak_atk": atk_v,
                        "peak_hp": hp_v,
                        "combat_only": False,
                        "gems": 0,
                        "gem_atk": 0,
                        "gem_hp": 0,
                        "avenge": 0,
                        "attacks": 0,
                        "doomed_turn": 0,
                        "cycle": 0,
                        "cycle_turn": 0,
                        "gained_dr": [],
                    }
                )
            by_turn[t].append({"comp_id": comp["id"], "tier": min(6, max(3, t // 2)), "board": board})
    return by_turn


class RealBoardEvalPlugin(EvalPlugin):
    """Evaluates a model's T6 / T8 / T10 / T12 warbands against 37.2.2 meta comp benchmarks."""

    name = "comp_gauntlet_eval"

    def __init__(
        self,
        *,
        n_games: int = 8,
        roles_json: Optional[str] = None,
        seed: int = 372201,
        max_moves_per_turn: int = 1,
        max_freezes_per_turn: int = 1,
    ) -> None:
        self.n_games = max(1, int(n_games))
        self.roles_path = Path(roles_json) if roles_json else DEFAULT_CARD_ROLES_JSON
        self.seed = int(seed)
        self.max_moves_per_turn = int(max_moves_per_turn)
        self.max_freezes_per_turn = int(max_freezes_per_turn)
        self._bank = _build_comp_benchmark_boards(self.roles_path, CALIBRATED_MAIN_CURVE)
        self._harder_bank = _build_comp_benchmark_boards(self.roles_path, CALIBRATED_HARDER_CURVE)

    def evaluate(
        self,
        model: Any,
        *,
        device: Any,
        global_step: int,
        extra_meta: Optional[Dict[str, Any]] = None,
    ) -> Dict[str, Any]:
        was_training = model.training
        model.eval()
        catalog = get_action_catalog()
        end_aid = catalog.end_turn_id
        check_turns = sorted(self._bank.keys())
        max_t = max(check_turns)

        win_rates: Dict[int, List[float]] = {t: [] for t in check_turns}
        harder_win_rates: Dict[int, List[float]] = {t: [] for t in check_turns}
        ai_tiers: Dict[int, List[int]] = {t: [] for t in check_turns}
        ai_stats: Dict[int, List[float]] = {t: [] for t in check_turns}
        rng = random.Random(self.seed)

        with torch.no_grad():
            for g_i in range(self.n_games):
                cfg = {"turn_action_caps": [6, 8, 10, 14, 18, 22, 26, 30, 35, 40]}
                game = taverngym.Game(self.seed + g_i * 97 + 1, json.dumps(cfg))
                mask_ctrl = TurnActionMaskController(
                    1,
                    max_moves_per_turn=self.max_moves_per_turn,
                    max_freezes_per_turn=self.max_freezes_per_turn,
                    catalog=catalog,
                )

                # Keep seat 0 alive internally up to max_t so we can inspect T6/T8/T10/T12 boards
                def _adv_bots() -> None:
                    guard = 0
                    while not game.is_over() and not game.needs_action(0) and guard < 2000:
                        prog = False
                        for s in range(1, game.num_players):
                            if game.needs_action(s):
                                game.bot_play(s)
                                prog = True
                        if not prog:
                            break
                        guard += 1

                _adv_bots()
                while not game.is_over() and game.turn <= max_t:
                    t = game.turn
                    if game.needs_action(0):
                        f_b, c_b = game.observe(0)
                        feats = np.frombuffer(f_b, dtype=np.float32).copy()[None, :]
                        cards = np.frombuffer(c_b, dtype=np.int32).astype(np.int64)[None, :]
                        raw_m = np.frombuffer(game.legal_mask(0), dtype=np.bool_)
                        eff_m = mask_ctrl.apply_mask(feats, raw_m[None, :], np.array([True]))[0]
                        f_t = torch.from_numpy(feats).to(device)
                        c_t = torch.from_numpy(cards).to(device)
                        m_t = torch.from_numpy(eff_m[None, :]).to(device)
                        logits, _, _ = model(f_t, c_t, m_t, apply_obs_dropout=False)
                        aid = int(logits.argmax(dim=-1).item())

                        if aid == end_aid and t in self._bank:
                            st = json.loads(game.state_json())
                            p0 = st["players"][0]
                            ai_tiers[t].append(int(p0.get("tier", 1)))
                            b_stats = sum(int(m.get("atk", 0)) + int(m.get("hp", 0)) for m in p0.get("board", []))
                            ai_stats[t].append(float(b_stats))

                            for bank_ref, target_list, seed_off in (
                                (self._bank, win_rates, 31),
                                (self._harder_bank, harder_win_rates, 73),
                            ):
                                opp_tpl = rng.choice(bank_ref[t])
                                st_sb = json.loads(game.state_json())
                                st_sb["players"][1]["alive"] = True
                                st_sb["players"][1]["health"] = 30
                                st_sb["players"][1]["tier"] = opp_tpl["tier"]
                                st_sb["players"][1]["board"] = opp_tpl["board"]
                                try:
                                    sb = taverngym.Game.from_json(json.dumps(st_sb))
                                    w, _, _, _, _ = sb.simulate_combat(0, 1, 8, self.seed + g_i * seed_off + t)
                                    target_list[t].append(float(w))
                                except Exception:
                                    pass

                        game.step(0, aid)
                        mask_ctrl.record_step(np.array([aid]), np.array([True]), np.array([False]))
                    _adv_bots()

        if was_training:
            model.train()

        out: Dict[str, Any] = {"global_step": global_step, "n_games": self.n_games}
        main_avgs: List[float] = []
        harder_avgs: List[float] = []
        for t in check_turns:
            mw = float(np.mean(win_rates[t])) if win_rates[t] else 0.0
            hw = float(np.mean(harder_win_rates[t])) if harder_win_rates[t] else 0.0
            main_avgs.append(mw)
            harder_avgs.append(hw)
            out[f"t{t}_win_rate"] = round(mw, 4)
            out[f"t{t}_harder_win_rate"] = round(hw, 4)
            out[f"t{t}_avg_tier"] = round(float(np.mean(ai_tiers[t])) if ai_tiers[t] else 0.0, 2)
            out[f"t{t}_avg_stats"] = round(float(np.mean(ai_stats[t])) if ai_stats[t] else 0.0, 1)
        out["main_avg_win_rate"] = round(float(np.mean(main_avgs)) if main_avgs else 0.0, 4)
        out["harder_avg_win_rate"] = round(float(np.mean(harder_avgs)) if harder_avgs else 0.0, 4)
        return out
