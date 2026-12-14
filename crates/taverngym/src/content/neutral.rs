//! Neutral minions (phase 1).

use super::*;

fn spell_stats(c: &mut Ctx, side: Side, a: i32, h: i32) {
    if let Some(p) = c.player(side) {
        p.stats.spell_atk = p.stats.spell_atk.saturating_add(a);
        p.stats.spell_hp = p.stats.spell_hp.saturating_add(h);
    }
}

pub fn scripts() -> Vec<(&'static str, Script)> {
    vec![
        // Intrepid Botanist (37.2.2): Choose One - Tavern spells give an extra +2 (+4) Attack
        // this game; or +2 (+4) Health.
        (
            "BG32_237",
            Script {
                choose_one: true,
                battlecry: Some(|c, me, _| {
                    if me.opt_a() {
                        spell_stats(c, me.side, 2 * me.g(), 0);
                    }
                    if me.opt_b() {
                        spell_stats(c, me.side, 0, 2 * me.g());
                    }
                }),
                ..E
            },
        ),
        // Decoy Conjurer: Activate (2): steal the 1 (2) highest-Attack minions in the Tavern.
        (
            "BG36_354",
            Script {
                activate: Some((2, TargetSpec::None, |c, me, _| {
                    let Some(p) = c.owner[me.side] else { return };
                    for _ in 0..me.g() {
                        if c.g.players[p].hand.len() >= c.g.cfg.hand_size {
                            return;
                        }
                        let keyed: Vec<(EntityId, i64)> = c.g.players[p]
                            .shop
                            .iter()
                            .filter_map(|s| s.item.as_minion().map(|m| (s.sid, m.atk as i64)))
                            .collect();
                        let Some(sid) = c.pick_max(keyed) else { return };
                        if let Some(m) = c.take_from_shop(me.side, sid) {
                            c.add_to_hand(me.side, Item::Minion(m));
                        }
                    }
                })),
                ..E
            },
        ),
        // Iron Groundskeeper: Battlecry: get 2 (4) Fortify.
        (
            "BG27_000",
            Script {
                battlecry: Some(|c, me, _| give_n(c, me.side, "BG28_503", 2 * me.g() as usize)),
                ..E
            },
        ),
        // Disguised Graverobber: Battlecry: destroy a friendly Undead to get 1 (2) plain copies.
        (
            "BG28_303",
            Script {
                battlecry: Some(|c, me, t| {
                    let Some(card) = c.minion(t).map(|m| db().normal_of(m.card)) else {
                        return;
                    };
                    c.destroy(t);
                    c.resolve_deaths();
                    for _ in 0..me.g() {
                        c.give_card(me.side, card);
                    }
                }),
                battlecry_target: TargetSpec::FriendlyRaceOther(Races::UNDEAD),
                ..E
            },
        ),
        // Fruit Vendor: Activate (1): get 2 (4) Tavern Dish Bananas.
        (
            "BG36_346",
            Script {
                activate: Some((1, TargetSpec::None, |c, me, _| {
                    give_n(c, me.side, "BG28_897", 2 * me.g() as usize)
                })),
                ..E
            },
        ),
        // Sin'dorei Straight Shot (37.2.2): Rally: remove Taunt, Reborn, and Resilient from the target.
        (
            "BG25_016",
            Script {
                rally: Some(|c, _, t| {
                    if let Some(m) = c.minion_mut(t) {
                        m.remove(Kw::REBORN);
                        m.remove(Kw::TAUNT);
                        m.remove(Kw::RESILIENT);
                    }
                }),
                ..E
            },
        ),
        // Humon'gozz: Tavern spells give an extra +1/+2 (+2/+4) (`Ctx::spell_extra`).
        ("BG32_341", E),
        // Heroic Underdog: Rally: gain the target's Attack (double).
        (
            "BG34_604",
            Script {
                rally: Some(|c, me, t| {
                    if let Some(a) = c.minion(t).map(|m| m.atk) {
                        c.buff(me.eid, a.saturating_mul(me.g()), 0);
                    }
                }),
                ..E
            },
        ),
        // Rodeo Performer: Battlecry: Discover 1 (2) Tavern spells.
        (
            "BG28_550",
            Script {
                battlecry: Some(|c, me, _| {
                    let tier = c.tier(me.side);
                    for _ in 0..me.g() {
                        c.discover_spell(me.side, me.card, 3, |d| d.tier <= tier);
                    }
                }),
                ..E
            },
        ),
        // Cataclysmic Harbinger: end of turn, get 1 (2) copies of the last Tavern spell cast.
        (
            "BG35_123",
            Script {
                end_of_turn: Some(|c, me| {
                    give_last_tavern_spell(c, me.side, me.g());
                }),
                ..E
            },
        ),
        // Balinda Stonehearth: spells on friendly minions cast twice (three times)
        // (`spell_cast_times`).
        ("BG35_883", E),
        // ---- 37.2.2 new & returning Neutral minions (Phase 1C-1) ----
        // Patron Gatherer: Mission: Fill your warband to give your minions +2/+1 (+4/+2) permanently.
        (
            "BG37_400",
            Script {
                battlecry: Some(|c, me, _| patron_check(c, me)),
                on_event: Some(|c, me, e| {
                    if matches!(
                        e,
                        Event::Played { side, .. } | Event::Summoned { side, .. } if *side == me.side
                    ) {
                        patron_check(c, me);
                    }
                }),
                listens: ev::PLAYED | ev::SUMMONED,
                ..E
            },
        ),
        // Obsessive Artisan: Mission: Buy 5 cards to Discover 1 (2) Tier 4 minion(s). (5 left!)
        (
            "BG37_001",
            Script {
                on_event: Some(|c, me, e| {
                    if matches!(e, Event::Bought { side, .. } if *side == me.side)
                        && c.advance_mission(me.side, me.eid, 1)
                    {
                        for _ in 0..me.g() {
                            c.discover_minion(me.side, me.card, 3, |d| d.tier == 4);
                        }
                    }
                }),
                listens: ev::BOUGHT,
                shown: Some(|_, sh| {
                    let left = (5 - sh.minion.map_or(0, |m| m.mission_progress)).max(0);
                    vec![5, 4, left]
                }),
                ..E
            },
        ),
        // Temple Keeper: Activate (0): Give another minion 2 (4) random Bonus Keywords until next turn.
        (
            "BG37_312",
            Script {
                activate: Some((0, TargetSpec::AnyOther, |c, me, t| {
                    let missing: Vec<Kw> = match c.find_any(t) {
                        Some(m) => Kw::BONUS.iter().copied().filter(|k| !m.has(*k)).collect(),
                        None => return,
                    };
                    let n = (2 * me.g() as usize).min(missing.len());
                    if n == 0 {
                        return;
                    }
                    let mut combined = Kw::NONE;
                    for i in c.g.rng.sample_indices(missing.len(), n) {
                        combined = combined.union(missing[i]);
                    }
                    c.give_kw_temp(t, combined);
                })),
                ..E
            },
        ),
        // Eclectic Musician: At the end of your turn, give a friendly minion of each type +4/+3
        // (+8/+6) and improve this.
        (
            "BG37_318",
            Script {
                end_of_turn: Some(|c, me| {
                    let k = me
                        .g()
                        .saturating_add(c.minion(me.eid).map_or(0, |m| m.counter));
                    for (t, _) in one_minion_per_type(c, me.side, |_| true) {
                        c.buff(t, 4i32.saturating_mul(k), 3i32.saturating_mul(k));
                    }
                    c.counter_perm(me.side, me.eid, me.g());
                }),
                flags: flag::IMPROVES,
                shown: Some(|_, sh| {
                    let k = sh.g().saturating_add(sh.counter());
                    vec![4i32.saturating_mul(k), 3i32.saturating_mul(k)]
                }),
                ..E
            },
        ),
        // Free Travel Winner (37.2.2 Mission rework): Mission: Once this minion survives combat,
        // get 1 (2) Triple Reward(s).
        (
            "BG30_103",
            Script {
                on_event: Some(|c, me, e| {
                    if matches!(
                        e,
                        Event::Played { eid, .. } | Event::Summoned { eid, .. } if *eid == me.eid
                    ) {
                        free_travel_watch(c, me);
                    }
                }),
                listens: ev::PLAYED | ev::SUMMONED,
                persistent_event: Some(|c, me, e| {
                    if let Event::Died {
                        side, eid, card, ..
                    } = e
                        && *side == me.side
                        && c.combat
                        && db().normal_of(*card) == me.card
                        && let Some(p) = c.owner[me.side]
                        && let Some(m) = c.g.players[p].board.iter_mut().find(|m| m.eid == *eid)
                    {
                        m.counter = 1;
                    }
                }),
                persistent_listens: ev::DIED,
                on_sell: Some(|c, me| {
                    let card = db().normal_of(me.card);
                    let other = c.boards[me.side]
                        .iter()
                        .any(|m| m.eid != me.eid && db().normal_of(m.card) == card);
                    if !other
                        && let Some(p) = c.player(me.side)
                    {
                        p.effects.retain(|x| x.card != card);
                    }
                }),
                start_of_turn: Some(|c, me| {
                    free_travel_watch(c, me);
                    let Some(m) = c.minion_mut(me.eid) else {
                        return;
                    };
                    let died = m.counter == 1;
                    m.counter = 0;
                    if !died && c.complete_mission(me.side, me.eid) {
                        for _ in 0..me.g() {
                            give_triple_reward(c, me.side);
                        }
                    }
                }),
                ..E
            },
        ),
        // Deadly Spore: Venomous.
        ("BGS_131", E),
        // Reef Explorer: Battlecry: Discover 1 (2) minion(s) of a type you don't control.
        (
            "BG23_016",
            Script {
                battlecry: Some(|c, me, _| {
                    let controlled = c.boards[me.side]
                        .iter()
                        .filter(|m| m.alive())
                        .fold(Races::NONE, |a, m| a.union(m.races));
                    let uncontrolled = Races(c.g.lobby_races.0 & !controlled.0);
                    let tier = c.tier(me.side);
                    for _ in 0..me.g() {
                        if !uncontrolled.is_none() {
                            c.discover_minion(me.side, me.card, 3, |d| {
                                d.tier <= tier
                                    && d.races != Races::ALL
                                    && d.races.intersects(uncontrolled)
                            });
                        } else {
                            c.discover_minion(me.side, me.card, 3, |d| {
                                d.tier <= tier && !d.races.is_none()
                            });
                        }
                    }
                }),
                ..E
            },
        ),
        // Hog Watcher: Battlecry: Get 1 (2) Blood Gem(s) that also give a Quilboar Divine Shield.
        (
            "BG33_888",
            Script {
                battlecry: Some(|c, me, _| {
                    give_n(c, me.side, "BG20_GEM_DivineShield", me.g() as usize)
                }),
                ..E
            },
        ),
        // Kangor's Apprentice: Deathrattle: Summon plain copies of your first 2 (4) Mechs that
        // died this combat.
        (
            "BGS_012",
            Script {
                deathrattle: Some(|c, me| {
                    let n = 2 * me.g() as usize;
                    let dead: Vec<CardId> = c.cs[me.side]
                        .dead
                        .iter()
                        .filter(|r| r.races.intersects(Races::MECH))
                        .map(|r| r.card)
                        .take(n)
                        .collect();
                    let mut pos = me.pos;
                    for card in dead {
                        let m = c.new_minion(me.side, card);
                        if c.summon(me.side, pos, m).is_some() {
                            pos += 1;
                        }
                    }
                }),
                ..E
            },
        ),
        // Mantid Queen (37.2.2): Venomous. Start of Combat: For each of your minion types, gain
        // +5/+5 and a random Bonus Keyword (twice).
        (
            "BG22_402",
            Script {
                start_of_combat: Some(|c, me| {
                    let types = distinct_type_count(c, me.side);
                    for _ in 0..(types * me.g()) {
                        c.buff(me.eid, 5, 5);
                        let missing: Vec<Kw> = match c.minion(me.eid) {
                            Some(m) => Kw::BONUS.iter().copied().filter(|k| !m.has(*k)).collect(),
                            None => return,
                        };
                        if let Some(&kw) = c.g.rng.pick(&missing) {
                            c.give_kw(me.eid, kw);
                        }
                    }
                }),
                ..E
            },
        ),
    ]
}

fn patron_check(c: &mut Ctx, me: Me) {
    if c.boards[me.side].len() >= c.g.cfg.board_size && c.complete_mission(me.side, me.eid) {
        for x in c.friendly(me.side) {
            c.buff_perm(me.side, x, 2 * me.g(), me.g());
        }
    }
}

fn free_travel_watch(c: &mut Ctx, me: Me) {
    let card = db().normal_of(me.card);
    if !c
        .player_ref(me.side)
        .is_some_and(|p| p.effects.iter().any(|x| x.card == card))
    {
        c.add_player_effect(me.side, card, 1);
    }
}
