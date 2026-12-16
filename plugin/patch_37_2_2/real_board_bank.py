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


def _build_comp_benchmark_boards(roles_json: Path) -> Dict[int, List[Dict[str, Any]]]:
    """Synthesize representative T6 / T8 / T10 / T12 meta comp boards from `card_roles.json`."""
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

    # Realistic mid/late-game stat scaling targets per minion across turns
    turn_stat_scale = {
        6: (12, 14),
        8: (35, 38),
        10: (95, 95),
        12: (210, 210),
    }

    by_turn: Dict[int, List[Dict[str, Any]]] = {t: [] for t in turn_stat_scale}
    for comp in spec.get("comps", []):
        cids = [id_to_idx[cid] for cid in comp.get("core_cards", []) if cid in id_to_idx]
        if not cids:
            continue
        for t, (atk_scale, hp_scale) in turn_stat_scale.items():
            board = []
            for slot_i, cid in enumerate(cids[:7]):
                cdef = cards[cid]
                tier = max(1, int(cdef.get("tier", 4)))
                kw_bits, shield_hits = _native_kw(cid)
                board.append(
                    {
                        "id": 90000 + slot_i,
                        "card": cid,
                        "atk": max(int(cdef.get("atk", 4)), atk_scale),
                        "hp": max(int(cdef.get("hp", 4)), hp_scale),
                        "max_hp": max(int(cdef.get("hp", 4)), hp_scale),
                        "tier": tier,
                        "golden": False,
                        "kw": kw_bits,
                        "shield_hits": shield_hits,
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
        self._bank = _build_comp_benchmark_boards(self.roles_path)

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
        ai_tiers: Dict[int, List[int]] = {t: [] for t in check_turns}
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
                            ai_tiers[t].append(int(st["players"][0].get("tier", 1)))
                            opp_tpl = rng.choice(self._bank[t])
                            st_sb = json.loads(game.state_json())
                            st_sb["players"][1]["alive"] = True
                            st_sb["players"][1]["health"] = 30
                            st_sb["players"][1]["tier"] = opp_tpl["tier"]
                            st_sb["players"][1]["board"] = opp_tpl["board"]
                            try:
                                sb = taverngym.Game.from_json(json.dumps(st_sb))
                                w, _, _, _, _ = sb.simulate_combat(0, 1, 8, self.seed + g_i * 31 + t)
                                win_rates[t].append(float(w))
                            except Exception:
                                pass

                        game.step(0, aid)
                        mask_ctrl.record_step(np.array([aid]), np.array([True]), np.array([False]))
                    _adv_bots()

        if was_training:
            model.train()

        out: Dict[str, Any] = {"global_step": global_step, "n_games": self.n_games}
        for t in check_turns:
            out[f"t{t}_win_rate"] = round(float(np.mean(win_rates[t])) if win_rates[t] else 0.0, 4)
            out[f"t{t}_avg_tier"] = round(float(np.mean(ai_tiers[t])) if ai_tiers[t] else 0.0, 2)
        return out
