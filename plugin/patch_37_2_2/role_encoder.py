"""Patch 37.2.2 card role & 21-comp prior matrix builder.

Dynamically maps canonical string CardIds (normal + `_G` golden) and card text
from `AutoTavern/crates/taverngym/data/cards.json` (or `taverngym.catalog_json()`)
into a compact `float32[N_CARDS, D]` matrix with ZERO hardcoded numeric CardIds.
"""

from __future__ import annotations

import json
import re
from collections import Counter
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Dict, Iterable, List, Optional, Tuple

import numpy as np
import taverngym

DEFAULT_CARD_ROLES_JSON = Path(__file__).resolve().parent / "card_roles.json"

MULTIPLIER_ORDER: Tuple[str, ...] = (
    "battlecry_multiplier",
    "deathrattle_multiplier",
    "end_of_turn_multiplier",
    "spell_multiplier",
    "bounty_multiplier",
)

ROLE_KEYWORD_ORDER: Tuple[str, ...] = (
    "scaling_spell_power",
    "economy_engine",
    "gem_scaling",
    "tavern_buff_scaling",
    "deathrattle_engine",
    "battlecry_engine",
)

TIER_WEIGHT: Dict[str, float] = {
    "S": 1.00,
    "A": 0.85,
    "B": 0.70,
}

# Exact race bit order matching `AutoTavern/crates/taverngym/src/types.rs::Races::NAMES`
RACE_ORDER: Tuple[str, ...] = (
    "BEAST",
    "DEMON",
    "DRAGON",
    "ELEMENTAL",
    "MECHANICAL",
    "MURLOC",
    "PIRATE",
    "QUILBOAR",
    "UNDEAD",
    "ABERRATION",
    "NAGA",
)
RACE_TO_IDX: Dict[str, int] = {r: i for i, r in enumerate(RACE_ORDER)}


@dataclass
class CardRoleTables:
    """Runtime lookup tables derived from `card_roles.json` aligned to `taverngym` CardIds."""

    matrix: np.ndarray                 # float32[N_CARDS, D] (row 0 = empty slot, all zeros)
    comp_membership: np.ndarray        # float32[N_CARDS, N_COMPS] (1.0 if card is core for comp)
    comp_required_races: np.ndarray    # bool[N_COMPS, 11] (required races in lobby for comp)
    is_multiplier: np.ndarray          # bool[N_CARDS]
    comp_weights: np.ndarray           # float32[N_COMPS]
    comp_ids: List[str]
    feature_names: List[str]


def _load_engine_catalog() -> List[Dict[str, Any]]:
    """Return list of card dicts ordered by engine CardId (0-based in catalog -> +1 in obs_cards)."""
    raw = json.loads(taverngym.catalog_json())
    if isinstance(raw, dict) and "cards" in raw:
        return list(raw["cards"])
    if isinstance(raw, list):
        return raw
    raise ValueError("Unexpected taverngym.catalog_json() format")


def build_card_role_tables(roles_json: Path = DEFAULT_CARD_ROLES_JSON) -> CardRoleTables:
    """Build `[N_CARDS, D]` feature matrix and fast comp/multiplier lookup tables."""
    spec = json.loads(roles_json.read_text(encoding="utf-8"))
    catalog = _load_engine_catalog()
    n_cards = int(taverngym.N_CARDS)  # index 0 is empty slot; catalog[i] -> CardId i + 1

    # Map canonical string id -> list of engine obs_cards indices (normal + golden _G)
    str_to_indices: Dict[str, List[int]] = {}
    id_to_text: Dict[int, str] = {}
    for idx, c in enumerate(catalog):
        obs_cid = idx + 1
        if obs_cid >= n_cards:
            break
        cid_str = str(c.get("id", ""))
        if not cid_str:
            continue
        str_to_indices.setdefault(cid_str, []).append(obs_cid)
        # Also map normal id -> golden variant so config only needs normal CardId
        base_str = cid_str[:-2] if cid_str.endswith("_G") else cid_str
        if base_str != cid_str:
            str_to_indices.setdefault(base_str, []).append(obs_cid)
        id_to_text[obs_cid] = str(c.get("text", "")).lower()

    comps = list(spec.get("comps", []))
    n_comps = len(comps)
    n_mult = len(MULTIPLIER_ORDER)
    n_kw = len(ROLE_KEYWORD_ORDER)
    dim = n_mult + n_kw + n_comps

    mat = np.zeros((n_cards, dim), dtype=np.float32)
    comp_mem = np.zeros((n_cards, n_comps), dtype=np.float32)
    is_mult = np.zeros(n_cards, dtype=np.bool_)

    # 1) Multiplier columns
    mult_spec = spec.get("multipliers", {})
    for m_col, m_key in enumerate(MULTIPLIER_ORDER):
        for cid_str in mult_spec.get(m_key, []):
            for obs_cid in str_to_indices.get(cid_str, []):
                mat[obs_cid, m_col] = 1.0
                is_mult[obs_cid] = True

    # 2) Text-extracted functional role columns
    kw_spec = spec.get("role_keywords", {})
    for k_idx, k_key in enumerate(ROLE_KEYWORD_ORDER):
        phrases = [str(p).lower() for p in kw_spec.get(k_key, [])]
        if not phrases:
            continue
        col = n_mult + k_idx
        for obs_cid, txt in id_to_text.items():
            if any(p in txt for p in phrases):
                mat[obs_cid, col] = 1.0

    # 3) 21-Comp membership columns (weighted by comp tier S/A/B) + required lobby race masks
    comp_weights = np.zeros(n_comps, dtype=np.float32)
    comp_req_races = np.zeros((n_comps, len(RACE_ORDER)), dtype=np.bool_)
    comp_ids: List[str] = []
    for c_idx, comp in enumerate(comps):
        comp_ids.append(str(comp["id"]))
        tw = TIER_WEIGHT.get(str(comp.get("tier", "B")).upper(), 0.70)
        comp_weights[c_idx] = tw
        for rname in comp.get("primary_races", []):
            r_idx = RACE_TO_IDX.get(str(rname).upper())
            if r_idx is not None:
                comp_req_races[c_idx, r_idx] = True
        col = n_mult + n_kw + c_idx
        for cid_str in comp.get("core_cards", []):
            for obs_cid in str_to_indices.get(cid_str, []):
                mat[obs_cid, col] = tw
                comp_mem[obs_cid, c_idx] = 1.0

    feature_names = (
        list(MULTIPLIER_ORDER)
        + list(ROLE_KEYWORD_ORDER)
        + [f"comp:{cid}" for cid in comp_ids]
    )
    return CardRoleTables(
        matrix=mat,
        comp_membership=comp_mem,
        comp_required_races=comp_req_races,
        is_multiplier=is_mult,
        comp_weights=comp_weights,
        comp_ids=comp_ids,
        feature_names=feature_names,
    )


def filter_comps_for_lobby(
    lobby_races: Iterable[str],
    roles_json: Path = DEFAULT_CARD_ROLES_JSON,
) -> List[Dict[str, Any]]:
    """Return all 37.2.2 comps whose required `primary_races` are available in the given lobby."""
    active = {str(r).upper() for r in lobby_races if r}
    spec = json.loads(roles_json.read_text(encoding="utf-8"))
    matched: List[Dict[str, Any]] = []
    for comp in spec.get("comps", []):
        req = {str(r).upper() for r in comp.get("primary_races", [])}
        if req.issubset(active):
            matched.append(comp)
    return matched


def save_card_role_matrix(out_path: Path, roles_json: Path = DEFAULT_CARD_ROLES_JSON) -> Tuple[Path, Tuple[int, int]]:
    tables = build_card_role_tables(roles_json)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    np.save(out_path, tables.matrix)
    return out_path, tuple(tables.matrix.shape)


_HTML_TAG_RE = re.compile(r"<[^>]+>|\[x\]")
_STAT_BUFF_RE = re.compile(r"[+-]\d+/[+-]\d+")
_WORD_RE = re.compile(r"[a-z][a-z0-9_']{1,}")
_STOPWORDS = frozenset({
    "the", "and", "for", "with", "that", "this", "from", "into", "your", "you",
    "have", "has", "are", "was", "were", "its", "their", "them", "they", "then",
    "than", "when", "where", "which", "while", "each", "more", "most", "also",
    "can", "will", "not", "all", "one", "two", "three", "four", "five", "any",
    "per", "only", "until", "after", "before", "during",
})


def _tokenize_card_rule_text(card: Dict[str, Any]) -> List[str]:
    """Extract normalized mechanic & rule-text unigrams/bigrams from a catalog card entry."""
    raw_text = str(card.get("text", "") or "")
    cleaned = _HTML_TAG_RE.sub(" ", raw_text)
    cleaned = _STAT_BUFF_RE.sub(" stat_buff ", cleaned).lower()
    words = [w for w in _WORD_RE.findall(cleaned) if w not in _STOPWORDS]

    tokens: List[str] = []
    # Structural tags give zero-text or rare cards sensible semantic grouping
    ctype = str(card.get("type", "") or "").lower()
    if ctype:
        tokens.append(f"type_{ctype}")
    for r in card.get("races") or []:
        rl = str(r).lower()
        if rl and rl != "invalid":
            tokens.append(f"race_{rl}")
    for m in card.get("mechanics") or []:
        ml = str(m).lower()
        if ml:
            tokens.append(f"mech_{ml}")

    tokens.extend(words)
    # Add adjacent bigrams to capture key BG mechanics ("end turn", "divine shield", "blood gem", "tavern spell")
    for i in range(len(words) - 1):
        tokens.append(f"{words[i]}_{words[i + 1]}")
    return tokens


def build_rule_text_embeddings(text_dim: int = 32, min_df: int = 3) -> np.ndarray:
    """Build deterministic L2-normalized TF-IDF + SVD rule-text embeddings `float32[N_CARDS, text_dim]`.

    Uses pure NumPy eigendecomposition on the compact vocabulary Gram matrix (zero external
    model downloads, 100% deterministic sign convention, row 0 = empty slot zeros).
    """
    catalog = _load_engine_catalog()
    n_cards = int(taverngym.N_CARDS)
    docs: Dict[int, List[str]] = {}
    df: Counter[str] = Counter()

    for idx, card in enumerate(catalog):
        obs_cid = idx + 1
        if obs_cid >= n_cards:
            break
        toks = _tokenize_card_rule_text(card)
        if not toks:
            continue
        docs[obs_cid] = toks
        for t in set(toks):
            df[t] += 1

    # Deterministic sorted vocabulary filtered by document frequency
    vocab = sorted(t for t, c in df.items() if c >= min_df)
    if not vocab:
        return np.zeros((n_cards, text_dim), dtype=np.float32)

    tok_to_col = {t: i for i, t in enumerate(vocab)}
    n_docs = max(1, len(docs))
    idf = np.array([np.log((1.0 + n_docs) / (1.0 + df[t])) + 1.0 for t in vocab], dtype=np.float32)

    # Build TF-IDF matrix [n_cards, V] (float32)
    X = np.zeros((n_cards, len(vocab)), dtype=np.float32)
    for obs_cid, toks in docs.items():
        counts = Counter(toks)
        for t, cnt in counts.items():
            col = tok_to_col.get(t)
            if col is not None:
                X[obs_cid, col] = (1.0 + np.log(float(cnt))) * idf[col]

    # Row-normalize TF-IDF before SVD so verbose cards don't dominate
    row_norms = np.linalg.norm(X, axis=1, keepdims=True)
    nz = row_norms[:, 0] > 1e-8
    X[nz] /= row_norms[nz]

    # Exact truncated SVD via symmetric Gram matrix G = X^T X ([V, V], typically ~1200x1200)
    k = min(int(text_dim), X.shape[1])
    gram = (X.T @ X).astype(np.float64)
    eigvals, eigvecs = np.linalg.eigh(gram)
    order = np.argsort(eigvals)[::-1][:k]
    V_k = eigvecs[:, order]

    # Deterministic sign convention: largest-magnitude entry in each eigenvector is positive
    for j in range(k):
        max_i = int(np.argmax(np.abs(V_k[:, j])))
        if V_k[max_i, j] < 0.0:
            V_k[:, j] = -V_k[:, j]

    emb = (X.astype(np.float64) @ V_k).astype(np.float32)
    if k < text_dim:
        pad = np.zeros((n_cards, text_dim - k), dtype=np.float32)
        emb = np.concatenate([emb, pad], axis=1)

    # L2-normalize non-zero rows to match [0, 1] scale of role prior features; row 0 stays exact 0
    emb[0] = 0.0
    e_norms = np.linalg.norm(emb, axis=1, keepdims=True)
    e_nz = e_norms[:, 0] > 1e-8
    emb[e_nz] /= e_norms[e_nz]
    return emb


def build_combined_card_embeddings(
    roles_json: Path = DEFAULT_CARD_ROLES_JSON,
    text_dim: int = 32,
) -> np.ndarray:
    """Concatenate `[32-dim role priors | text_dim rule-text SVD]` for Stage 3 warm-start."""
    role_mat = build_card_role_tables(roles_json).matrix
    text_mat = build_rule_text_embeddings(text_dim=text_dim)
    return np.concatenate([role_mat, text_mat], axis=1).astype(np.float32)


def save_combined_card_embeddings(
    out_path: Path,
    roles_json: Path = DEFAULT_CARD_ROLES_JSON,
    text_dim: int = 32,
) -> Tuple[Path, Tuple[int, int]]:
    mat = build_combined_card_embeddings(roles_json=roles_json, text_dim=text_dim)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    np.save(out_path, mat)
    return out_path, tuple(mat.shape)


if __name__ == "__main__":
    default_out = Path(__file__).resolve().parent / "card_roles_37_2_2.npy"
    p, shape = save_card_role_matrix(default_out)
    print(f"[OK] Saved 37.2.2 card role matrix -> {p} shape={shape}")
    comb_out = Path(__file__).resolve().parent / "card_roles_text_37_2_2.npy"
    p2, shape2 = save_combined_card_embeddings(comb_out, text_dim=32)
    print(f"[OK] Saved 37.2.2 combined role+text matrix -> {p2} shape={shape2}")
