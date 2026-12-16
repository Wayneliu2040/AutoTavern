"""AutoTavern external strategy & training plugin system.

All version-specific strategy logic (action masks, reward shaping, card role priors,
external evaluators) lives under `AutoTavern/plugin/` so upstream engine files in
`AutoTavern/crates/` and `AutoTavern/python/` remain clean and easy to rebase.
"""

from __future__ import annotations

from .base import ActionMaskPlugin, EvalPlugin, RewardPlugin
from .loader import PluginSpec, load_eval_plugins, load_reward_plugins

__all__ = [
    "ActionMaskPlugin",
    "RewardPlugin",
    "EvalPlugin",
    "PluginSpec",
    "load_reward_plugins",
    "load_eval_plugins",
]
