"""Patch 37.2.2 strategy, action-mask, PBRS, card-role, and eval plugins for AutoTavern."""

from __future__ import annotations

from .action_control import ActionCatalog, ActionStatsTracker, TurnActionMaskController, get_action_catalog
from .pbrs_scaling import TurnPBRSRewardPlugin
from .real_board_bank import RealBoardEvalPlugin
from .rewards import (
    WIN_BOOST_PLACEMENT_REWARDS,
    MovePenaltyRewardPlugin,
    PaceArchetypeShapingPlugin,
    WinBoostRewardPlugin,
    remap_terminal_rewards,
)
from .role_encoder import CardRoleTables, build_card_role_tables, filter_comps_for_lobby, save_card_role_matrix
from .shaping import ShapingConfig, StrategyShaper

__all__ = [
    "ActionCatalog",
    "ActionStatsTracker",
    "TurnActionMaskController",
    "get_action_catalog",
    "ShapingConfig",
    "StrategyShaper",
    "WIN_BOOST_PLACEMENT_REWARDS",
    "remap_terminal_rewards",
    "WinBoostRewardPlugin",
    "MovePenaltyRewardPlugin",
    "PaceArchetypeShapingPlugin",
    "TurnPBRSRewardPlugin",
    "RealBoardEvalPlugin",
    "CardRoleTables",
    "build_card_role_tables",
    "save_card_role_matrix",
]
