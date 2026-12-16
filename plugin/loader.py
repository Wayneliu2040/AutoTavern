"""Dynamic plugin loader for JSON-configured RewardPlugin / EvalPlugin specs."""

from __future__ import annotations

import importlib
import json
import sys
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Dict, List, Optional, Sequence

from .base import EvalPlugin, RewardPlugin

PLUGIN_ROOT = Path(__file__).resolve().parent
AUTOTAVERN_ROOT = PLUGIN_ROOT.parent


def ensure_plugin_importable() -> None:
    """Ensure `AutoTavern/` is on sys.path so `import plugin.*` always resolves."""
    root_str = str(AUTOTAVERN_ROOT)
    if root_str not in sys.path:
        sys.path.insert(0, root_str)


@dataclass
class PluginSpec:
    module: str
    class_name: str
    config: Dict[str, Any] = field(default_factory=dict)
    enabled: bool = True

    @classmethod
    def from_raw(cls, raw: Any) -> "PluginSpec":
        if isinstance(raw, cls):
            return raw
        if not isinstance(raw, dict):
            raise ValueError(f"Plugin spec must be a JSON object, got {type(raw).__name__}")
        mod = str(raw["module"])
        cname = str(raw["class"])
        cfg = raw.get("config", {})
        if isinstance(cfg, str):
            cfg_path = Path(cfg)
            if not cfg_path.is_absolute():
                # Resolve relative to AutoTavern/plugin or CWD
                cand = PLUGIN_ROOT / cfg_path
                cfg_path = cand if cand.is_file() else cfg_path
            cfg = json.loads(cfg_path.read_text(encoding="utf-8"))
        return cls(
            module=mod,
            class_name=cname,
            config=dict(cfg or {}),
            enabled=bool(raw.get("enabled", True)),
        )


def _instantiate(spec: PluginSpec) -> Any:
    ensure_plugin_importable()
    mod = importlib.import_module(spec.module)
    cls = getattr(mod, spec.class_name)
    return cls(**spec.config)


def load_reward_plugins(raw_specs: Optional[Any]) -> List[RewardPlugin]:
    if not raw_specs:
        return []
    if isinstance(raw_specs, str):
        raw_specs = json.loads(raw_specs)
    plugins: List[RewardPlugin] = []
    for item in raw_specs:
        spec = PluginSpec.from_raw(item)
        if not spec.enabled:
            continue
        inst = _instantiate(spec)
        if not isinstance(inst, RewardPlugin):
            raise TypeError(f"{spec.module}.{spec.class_name} is not a RewardPlugin")
        if inst.is_enabled():
            plugins.append(inst)
    return plugins


def load_eval_plugins(raw_specs: Optional[Any]) -> List[EvalPlugin]:
    if not raw_specs:
        return []
    if isinstance(raw_specs, str):
        raw_specs = json.loads(raw_specs)
    plugins: List[EvalPlugin] = []
    for item in raw_specs:
        spec = PluginSpec.from_raw(item)
        if not spec.enabled:
            continue
        inst = _instantiate(spec)
        if not isinstance(inst, EvalPlugin):
            raise TypeError(f"{spec.module}.{spec.class_name} is not an EvalPlugin")
        plugins.append(inst)
    return plugins
