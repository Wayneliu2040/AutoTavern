//! 37.2.2 Minor Timewarp (Tier 3) new minions (Phase 1D-1).

use super::*;

/// Timewarped Tumor (`BG37_Giant_525`): whenever you discard a minion, gain its Bonus Keywords
/// and stats (golden: double its stats).
pub fn on_discard_minion(c: &mut Ctx, side: Side, discarded: &Minion) {
    let tumor = cid("BG37_Giant_525");
    let targets: Vec<(EntityId, i32)> = c.boards[side]
        .iter()
        .filter(|m| m.alive() && db().normal_of(m.card) == tumor)
        .map(|m| (m.eid, if m.golden { 2 } else { 1 }))
        .collect();
    if targets.is_empty() {
        return;
    }
    let bonus_kw = Kw::BONUS
        .iter()
        .copied()
        .filter(|k| discarded.has(*k))
        .fold(Kw::NONE, |a, k| Kw(a.0 | k.0));
    let (a, h) = (discarded.atk.max(0), discarded.max_hp.max(0));
    for (eid, g) in targets {
        c.buff(eid, a.saturating_mul(g), h.saturating_mul(g));
        if bonus_kw != Kw::NONE {
            c.give_kw(eid, bonus_kw);
        }
    }
}

pub fn scripts() -> Vec<(&'static str, Script)> {
    vec![
        // 1. Timewarped Muscle-o-Tron (BG37_170): Mission: Magnetize 3 Mechs to this to double
        //    (triple) this minion's stats. (3 left!)
        (
            "BG37_170",
            Script {
                on_event: Some(|c, me, e| {
                    if let Event::Magnetized { side, host, card } = e
                        && *side == me.side
                        && *host == me.eid
                        && db().get(*card).races.intersects(Races::MECH)
                        && c.advance_mission(me.side, me.eid, 1)
                        && let Some((a, h)) = c.minion(me.eid).map(|m| (m.atk, m.max_hp))
                    {
                        let extra = if me.golden { 2 } else { 1 };
                        c.buff(me.eid, a.saturating_mul(extra), h.saturating_mul(extra));
                    }
                }),
                listens: ev::MAGNETIZED,
                shown: Some(|_, sh| {
                    let left = (3 - sh.minion.map_or(0, |m| m.mission_progress)).max(0);
                    vec![3, left]
                }),
                ..E
            },
        ),
        // 2. Timewarped Cutlassier (BG37_516): Mission: Add 15 cards to your hand for your Tavern
        //    spells to give an extra +5/+5 (+10/+10) this game. (15 left!)
        (
            "BG37_516",
            Script {
                on_event: Some(|c, me, e| {
                    if matches!(e, Event::CardAdded { side, .. } if *side == me.side)
                        && c.advance_mission(me.side, me.eid, 1)
                        && let Some(p) = c.player(me.side)
                    {
                        p.stats.spell_atk = p.stats.spell_atk.saturating_add(5 * me.g());
                        p.stats.spell_hp = p.stats.spell_hp.saturating_add(5 * me.g());
                    }
                }),
                listens: ev::CARD_ADDED,
                shown: Some(|_, sh| {
                    let left = (15 - sh.minion.map_or(0, |m| m.mission_progress)).max(0);
                    vec![15, 5 * sh.g(), 5 * sh.g(), left]
                }),
                ..E
            },
        ),
        // 3. Timewarped Recyclebot (BG37_Giant_170): When you sell this, get 2 (Golden) Magnetic
        //    Satellites with this minion's Bonus Keywords and stats.
        (
            "BG37_Giant_170",
            Script {
                on_sell: Some(|c, me| {
                    let (a, h, src_kw) = c
                        .minion(me.eid)
                        .map(|m| (m.atk, m.max_hp, m.kw))
                        .unwrap_or((6 * me.g(), 8 * me.g(), Kw::NONE));
                    let sat = if me.golden {
                        db().golden_of(cid("BG31_171t"))
                    } else {
                        cid("BG31_171t")
                    };
                    for _ in 0..2 {
                        let mut m = c.new_minion(me.side, sat);
                        m.set_stats(a.max(1), h.max(1));
                        m.give(Kw::MAGNETIC);
                        for k in Kw::BONUS {
                            if src_kw.has(k) {
                                m.give(k);
                            }
                        }
                        c.add_to_hand(me.side, Item::Minion(m));
                    }
                }),
                ..E
            },
        ),
        // 4. Timewarped Breakout (BG37_Giant_230): Battlecry, Deathrattle, and Rally: Get a
        //    Lockbox. If you already have one, it opens 1 (2) turn(s) sooner instead.
        (
            "BG37_Giant_230",
            Script {
                battlecry: Some(|c, me, _| lockbox_or_hasten(c, me.side, me.g())),
                deathrattle: Some(|c, me| lockbox_or_hasten(c, me.side, me.g())),
                rally: Some(|c, me, _| lockbox_or_hasten(c, me.side, me.g())),
                ..E
            },
        ),
        // 5. Timewarped Rylak (BG37_Giant_300): Taunt. Deathrattle: Trigger the Battlecries of
        //    adjacent minions (twice).
        (
            "BG37_Giant_300",
            Script {
                deathrattle: Some(|c, me| {
                    let b = &c.boards[me.side];
                    let mut adj = Vec::new();
                    if me.pos > 0
                        && let Some(left) = b.get(me.pos - 1)
                    {
                        adj.push(left.eid);
                    }
                    if let Some(right) = b.get(me.pos) {
                        adj.push(right.eid);
                    }
                    for t in adj {
                        if c.minion(t).is_some_and(|m| {
                            crate::script::minion_has(m, crate::script::Hook::Battlecry)
                        }) {
                            for _ in 0..me.g() {
                                c.trigger_battlecry_ext(me.side, t);
                            }
                        }
                    }
                }),
                ..E
            },
        ),
        // 6. Timewarped Fruit Vendor (BG37_Giant_301): Activate (0): Get 3 (6) Tavern Dish Bananas.
        (
            "BG37_Giant_301",
            Script {
                activate: Some((0, TargetSpec::None, |c, me, _| {
                    give_n(c, me.side, "BG28_897", (3 * me.g()) as usize);
                })),
                ..E
            },
        ),
        // 7. Timewarped Cub (BG37_Giant_302): Deathrattle: Get 1 (2) Goldrinn's Blessing(s).
        (
            "BG37_Giant_302",
            Script {
                deathrattle: Some(|c, me| give_n(c, me.side, "BG37_320", me.g() as usize)),
                ..E
            },
        ),
        // 8. Timewarped Assistant (BG37_Giant_304): Battlecry and Rally: Add 1 (2) Fodder(s) to
        //    your next 3 Refreshes.
        (
            "BG37_Giant_304",
            Script {
                battlecry: Some(|c, me, _| c.add_fodder(me.side, me.g() as u8, 3)),
                rally: Some(|c, me, _| c.add_fodder(me.side, me.g() as u8, 3)),
                ..E
            },
        ),
        // 9. Timewarped Picky Eater (BG37_Giant_305): Activate (0): Choose a minion in the Tavern.
        //    Consume it to gain its Bonus Keywords and (double) its stats.
        (
            "BG37_Giant_305",
            Script {
                activate: Some((0, TargetSpec::Tavern, |c, me, t| {
                    let Some(m) = c.take_from_shop(me.side, t) else {
                        return;
                    };
                    c.g.pool.return_minion(&m);
                    let bonus_kw = Kw::BONUS
                        .iter()
                        .copied()
                        .filter(|k| m.has(*k))
                        .fold(Kw::NONE, |a, k| Kw(a.0 | k.0));
                    let (a, h) = (
                        m.atk.max(0).saturating_mul(me.g()),
                        m.max_hp.max(0).saturating_mul(me.g()),
                    );
                    c.buff(me.eid, a, h);
                    if bonus_kw != Kw::NONE {
                        c.give_kw(me.eid, bonus_kw);
                    }
                    c.emit(Event::Consumed {
                        side: me.side,
                        eater: me.eid,
                        tavern: true,
                        card: m.card,
                        atk: a,
                        hp: h,
                        kw: m.kw,
                    });
                })),
                ..E
            },
        ),
        // 10. Timewarped Reverber Drake (BG37_Giant_306): Activate (0): Cast Echoing Roar on this
        //     and another friendly minion (twice).
        (
            "BG37_Giant_306",
            Script {
                activate: Some((0, TargetSpec::FriendlyOther, |c, me, t| {
                    for _ in 0..me.g() {
                        c.you_cast(me.side, cid("BG28_814"), 0, me.eid, 0);
                        if t != 0 {
                            c.you_cast(me.side, cid("BG28_814"), 0, t, 0);
                        }
                    }
                })),
                ..E
            },
        ),
        // 11. Timewarped Traverser (BG37_Giant_307): At the end of your turn, get 1 (2) random
        //     Chromadrake(s) and trigger their Battlecries.
        (
            "BG37_Giant_307",
            Script {
                end_of_turn: Some(|c, me| {
                    for _ in 0..me.g() {
                        let Some(&id) = c.g.rng.pick(&CHROMADRAKES) else {
                            break;
                        };
                        let card = cid(id);
                        c.give_card(me.side, card);
                        if let Some(bc) = script(card).and_then(|s| s.battlecry) {
                            let mult = c.battlecry_mult(me.side);
                            for _ in 0..mult {
                                let bm = Me {
                                    side: me.side,
                                    eid: me.eid,
                                    card,
                                    golden: false,
                                    opt: 0,
                                    pos: 0,
                                    data: 0,
                                };
                                let prev = c.src.replace(card);
                                bc(c, bm, 0);
                                c.src = prev;
                                c.emit(Event::BattlecryTriggered {
                                    side: me.side,
                                    eid: me.eid,
                                });
                            }
                        }
                    }
                }),
                ..E
            },
        ),
        // 12. Timewarped Necromancer (BG37_Giant_520): Reborn. Activate (0): Discard a card to
        //     give your (2) left-most Aberration(s) Reborn.
        (
            "BG37_Giant_520",
            Script {
                activate: Some((0, TargetSpec::Hand, |c, me, t| {
                    if crate::recruit::discard_card(c, me.side, t).is_none() {
                        return;
                    }
                    let targets: Vec<EntityId> = c.boards[me.side]
                        .iter()
                        .filter(|m| m.alive() && m.is(Races::ABERRATION))
                        .map(|m| m.eid)
                        .take(me.g() as usize)
                        .collect();
                    for x in targets {
                        c.give_kw(x, Kw::REBORN);
                    }
                })),
                ..E
            },
        ),
        // 13. Timewarped Soldier (BG37_Giant_521): Whenever this gains stats outside combat, also
        //     give the (double) stats to your Deity (`engine.rs::stats_changed`).
        ("BG37_Giant_521", E),
        // 14. Timewarped Willbreaker (BG37_Giant_522): Activate (1): Get 3 (6) random Tavern
        //     spells. After you cast one (two), discard the others.
        (
            "BG37_Giant_522",
            Script {
                activate: Some((1, TargetSpec::None, |c, me, _| {
                    let tier = c.tier(me.side);
                    let mut cards = Vec::new();
                    for _ in 0..(3 * me.g()) {
                        if let Some(s) = c.random_spell(|d| d.tier <= tier) {
                            cards.push(s);
                        }
                    }
                    if !cards.is_empty() {
                        crate::recruit::give_linked_group(c, me.side, &cards, me.g() as u8);
                    }
                })),
                ..E
            },
        ),
        // 15. Timewarped Duke (BG37_Giant_523): Has +3/+3 (+6/+6) for each card you've discarded
        //     this game (wherever this is) (`engine.rs::bonus_of`).
        ("BG37_Giant_523", E),
        // 16. Timewarped Rot (BG37_Giant_524): After you cast a spell on this, get 1 (2) Growing
        //     Ooze(s). (2 times per turn.)
        (
            "BG37_Giant_524",
            Script {
                on_event: Some(|c, me, e| {
                    if !aimed_at_me(c, me, e) {
                        return;
                    }
                    let ok = if let Some(m) = c.minion_mut(me.eid) {
                        if m.counter < 2 {
                            m.counter += 1;
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    };
                    if ok {
                        give_n(c, me.side, "BG36_305", me.g() as usize);
                    }
                }),
                start_of_turn: Some(|c, me| {
                    if let Some(m) = c.minion_mut(me.eid) {
                        m.counter = 0;
                    }
                }),
                listens: ev::SPELL_CAST,
                ..E
            },
        ),
        // 17. Timewarped Tumor (BG37_Giant_525): Whenever you discard a minion, gain its Bonus
        //     Keywords and (double) its stats (`on_discard_minion`).
        ("BG37_Giant_525", E),
        // 18. Timewarped Mycologist (BG37_Giant_805): Activate (2): Discover a Tavern spell and
        //     get a 1/1 Murloc to teach that spell (twice).
        (
            "BG37_Giant_805",
            Script {
                activate: Some((2, TargetSpec::None, |c, me, _| {
                    let tier = c.tier(me.side);
                    for _ in 0..me.g() {
                        c.discover_spell(me.side, me.card, 3, |d| d.tier <= tier);
                    }
                })),
                discover_pick: Some(|c, side, _, item| {
                    let spell = item.card();
                    let mut m = c.new_minion(side, cid("BG33_890t"));
                    m.gift_data = spell.0 as i32;
                    Some(Item::Minion(m))
                }),
                ..E
            },
        ),
        // 19. Timewarped Contortionist (BG37_Giant_806): Rally: Your Tavern spells give an extra
        //     +1/+1 (+2/+2) this game.
        (
            "BG37_Giant_806",
            Script {
                rally: Some(|c, me, _| {
                    if let Some(p) = c.player(me.side) {
                        p.stats.spell_atk = p.stats.spell_atk.saturating_add(me.g());
                        p.stats.spell_hp = p.stats.spell_hp.saturating_add(me.g());
                    }
                }),
                ..E
            },
        ),
        // 20. Timewarped Prophet of the Boar (BG37_Giant_815): Taunt. After you play a Quilboar,
        //     get 1 (2) Blood Gem(s) and play 1 (2) more on this.
        (
            "BG37_Giant_815",
            Script {
                on_event: Some(|c, me, e| {
                    if let Event::Played { side, played, .. } = e
                        && *side == me.side
                        && played.source != me.eid
                        && played.races.intersects(Races::QUILBOAR)
                    {
                        give_n(c, me.side, BLOOD_GEM, me.g() as usize);
                        gems_on(c, me.side, me.eid, me.g());
                    }
                }),
                listens: ev::PLAYED,
                ..E
            },
        ),
        // 21. Timewarped Scrapsmith (BG37_Giant_816): Battlecry and Deathrattle: Get 1 (2) Blood
        //     Gem(s) that give a Quilboar Taunt, Divine Shield, or Reborn.
        (
            "BG37_Giant_816",
            Script {
                battlecry: Some(|c, me, _| {
                    give_random_of(
                        c,
                        me.side,
                        &["BG20_GEM_Taunt", "BG20_GEM_DivineShield", "BG20_GEM_Reborn"],
                        me.g(),
                    );
                }),
                deathrattle: Some(|c, me| {
                    give_random_of(
                        c,
                        me.side,
                        &["BG20_GEM_Taunt", "BG20_GEM_DivineShield", "BG20_GEM_Reborn"],
                        me.g(),
                    );
                }),
                ..E
            },
        ),
        // 22. Timewarped Graverobber (BG37_Giant_825): Activate (0): Destroy another friendly
        //     minion to gain "Deathrattle: Summon 1 (2) copy(s) of that minion" until next turn.
        (
            "BG37_Giant_825",
            Script {
                activate: Some((0, TargetSpec::FriendlyOther, |c, me, t| {
                    let Some(card) = c.minion(t).map(|m| m.card) else {
                        return;
                    };
                    c.destroy(t);
                    c.resolve_deaths();
                    if let Some(m) = c.minion_mut(me.eid) {
                        m.gift_data = card.0 as i32;
                    }
                })),
                deathrattle: Some(|c, me| {
                    let raw = c
                        .dead_record(me.side, me.eid)
                        .map(|_| 0)
                        .unwrap_or(0);
                    let _ = raw;
                    let card_id = c
                        .minion(me.eid)
                        .map(|m| m.gift_data)
                        .unwrap_or(me.data);
                    if card_id > 0 {
                        let card = CardId(card_id as u16);
                        c.summon_card(me.side, me.pos, card, me.g() as usize);
                    }
                }),
                start_of_turn: Some(|c, me| {
                    if let Some(m) = c.minion_mut(me.eid) {
                        m.gift_data = 0;
                    }
                }),
                ..E
            },
        ),
        // 23. Timewarped Outpourer (BG37_Giant_835): Whenever you play an Elemental, cast 1 (2)
        //     random Elemental Invocation(s) on it.
        (
            "BG37_Giant_835",
            Script {
                on_event: Some(|c, me, e| {
                    if let Event::Played { side, eid, played } = e
                        && *side == me.side
                        && played.source != me.eid
                        && played.races.intersects(Races::ELEMENTAL)
                    {
                        for _ in 0..me.g() {
                            if let Some(&id) = c.g.rng.pick(&ELEMENTAL_INVOCATIONS) {
                                c.you_cast(me.side, cid(id), 0, *eid, 0);
                            }
                        }
                    }
                }),
                listens: ev::PLAYED,
                ..E
            },
        ),
        // 24. Timewarped Avalanche Caller (BG37_Giant_836): Activate (0): Sell a friendly minion
        //     to gain its Bonus Keywords and (double) its stats.
        (
            "BG37_Giant_836",
            Script {
                activate: Some((0, TargetSpec::FriendlyOther, |c, me, t| {
                    let Some((a, h, src_kw, idx)) = c
                        .locate(t)
                        .filter(|(s, _)| *s == me.side)
                        .map(|(_, i)| {
                            let m = &c.boards[me.side][i];
                            (m.atk.max(0), m.max_hp.max(0), m.kw, i)
                        })
                    else {
                        return;
                    };
                    c.sell_minion(me.side, idx);
                    c.buff(me.eid, a.saturating_mul(me.g()), h.saturating_mul(me.g()));
                    let bonus_kw = Kw::BONUS
                        .iter()
                        .copied()
                        .filter(|k| src_kw.has(*k))
                        .fold(Kw::NONE, |acc, k| Kw(acc.0 | k.0));
                    if bonus_kw != Kw::NONE {
                        c.give_kw(me.eid, bonus_kw);
                    }
                })),
                ..E
            },
        ),
        // 25. Timewarped Clan Trainer (BG37_Giant_891): Activate (3): Double (Triple) the stats of
        //     your two lowest-Attack minions.
        (
            "BG37_Giant_891",
            Script {
                activate: Some((3, TargetSpec::None, |c, me, _| {
                    let mut cands: Vec<(EntityId, i32)> = c.boards[me.side]
                        .iter()
                        .filter(|m| m.alive())
                        .map(|m| (m.eid, m.atk))
                        .collect();
                    c.g.rng.shuffle(&mut cands);
                    cands.sort_by_key(|&(_, atk)| atk);
                    let extra = if me.golden { 2 } else { 1 };
                    for (t, _) in cands.into_iter().take(2) {
                        if let Some((a, h)) = c.minion(t).map(|m| (m.atk.max(0), m.max_hp.max(0))) {
                            c.buff(t, a.saturating_mul(extra), h.saturating_mul(extra));
                        }
                    }
                })),
                ..E
            },
        ),
        // 26. Timewarped Sr. Scout (BG37_Giant_895): When you sell this, Discover 1 (2) Tier 2
        //     minion(s) with a Dark Gift. (Improves each turn! Caps at Tier 7 if Tier 7 unlocked.)
        (
            "BG37_Giant_895",
            Script {
                start_of_turn: Some(|c, me| {
                    if let Some(m) = c.find_any_mut(me.eid) {
                        m.counter = m.counter.saturating_add(1);
                    }
                }),
                on_sell: Some(|c, me| {
                    let cap = if c.g.players.iter().any(|p| p.tier7) {
                        7
                    } else {
                        6
                    };
                    let tier = (2i32.saturating_add(me.data)).clamp(2, cap) as u8;
                    for _ in 0..me.g() {
                        super::heroes_special::discover_with_gift(
                            c, me.side, me.card, tier, tier,
                        );
                    }
                }),
                on_merge: Some(|g, parts| {
                    g.counter = parts.iter().map(|p| p.counter).max().unwrap_or(0);
                }),
                shown: Some(|c, sh| {
                    let cap = if c.g.players.iter().any(|p| p.tier7) {
                        7
                    } else {
                        6
                    };
                    vec![(2i32.saturating_add(sh.counter())).clamp(2, cap)]
                }),
                ..E
            },
        ),
        // 27. Timewarped Reflector (BG37_Giant_896): After you cast a Tavern spell on a friendly
        //     minion, this casts it on the minion to the left of it (twice).
        (
            "BG37_Giant_896",
            Script {
                on_event: Some(|c, me, e| {
                    let Event::SpellCast {
                        side,
                        card,
                        target,
                        tavern: true,
                        ..
                    } = e
                    else {
                        return;
                    };
                    if *side != me.side || *target == 0 {
                        return;
                    }
                    let Some((s, i)) = c.locate(*target) else {
                        return;
                    };
                    if s != me.side || i == 0 {
                        return;
                    }
                    let left = c.boards[s][i - 1].eid;
                    for _ in 0..me.g() {
                        c.cast_spell(me.side, *card, 0, left, 0);
                    }
                }),
                listens: ev::SPELL_CAST,
                ..E
            },
        ),
        // 28. Timewarped Morchie (BG37_Giant_899): Activate (2): Discover 1 (2) 2-Cost minion(s)
        //     from the Minor Timewarp.
        (
            "BG37_Giant_899",
            Script {
                activate: Some((2, TargetSpec::None, |c, me, _| {
                    for _ in 0..me.g() {
                        super::tw_spells::discover_timewarp(c, me, 3, 2, true);
                    }
                })),
                ..E
            },
        ),
        // 29. Timewarped Holmes (BG37_Giant_910) + No Minions helper token (BG37_Giant_910t):
        //     Activate (0): Guess which minion is in your next opponent's warband to get 1 (2)
        //     copy(s) of it.
        (
            "BG37_Giant_910",
            Script {
                activate: Some((0, TargetSpec::None, |c, me, _| {
                    let Some(p) = c.owner[me.side] else { return };
                    let opp_cards: Vec<CardId> = c.g.players[p]
                        .next_opponent
                        .map(|o| {
                            c.g.players[o]
                                .last_board
                                .iter()
                                .map(|m| db().normal_of(m.card))
                                .collect()
                        })
                        .unwrap_or_default();
                    let answer = c
                        .g
                        .rng
                        .pick(&opp_cards)
                        .copied()
                        .unwrap_or_else(|| cid("BG37_Giant_910t"));
                    let decoy = c
                        .random_minion(|d| !opp_cards.contains(&d.cid) && d.cid != answer)
                        .unwrap_or_else(|| cid("BG36_345"));
                    c.set_card_data(me.side, me.card, answer.0 as i32);
                    let mut opts = vec![
                        Item::Minion(c.new_minion(me.side, answer)),
                        Item::Minion(c.new_minion(me.side, decoy)),
                    ];
                    c.g.rng.shuffle(&mut opts);
                    c.offer_discover(me.side, me.card, opts);
                })),
                discover_pick: Some(|c, side, src, item| {
                    let ans = CardId(c.card_data(side, src) as u16);
                    let g = if db().get(src).is_golden() { 2 } else { 1 };
                    let picked = db().normal_of(item.card());
                    if picked == ans {
                        if ans == cid("BG37_Giant_910t") {
                            give_n(c, side, "BG37_Giant_910t2", g);
                        } else {
                            for _ in 0..g {
                                c.give_card(side, ans);
                            }
                        }
                    }
                    None
                }),
                ..E
            },
        ),
        ("BG37_Giant_910t", E),
        // 30. Timewarped Amalgam of the Deep (BG37_Giant_911): Activate (1): Choose another
        //     friendly minion. Discover 1 (2) minion(s) of the same type.
        (
            "BG37_Giant_911",
            Script {
                activate: Some((1, TargetSpec::FriendlyOther, |c, me, t| {
                    let Some(r) = c.minion(t).map(|m| m.races) else {
                        return;
                    };
                    let r = target_type(c, r);
                    if r.is_none() {
                        return;
                    }
                    let tier = c.tier(me.side);
                    for _ in 0..me.g() {
                        c.discover_minion(me.side, me.card, 3, |d| {
                            d.races.intersects(r) && d.tier <= tier
                        });
                    }
                })),
                ..E
            },
        ),
    ]
}
