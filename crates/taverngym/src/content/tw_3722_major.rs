//! 37.2.2 Major Timewarp (Tier 5) new minions (Phase 1D-2).

use super::*;

/// Timewarped Hardlight (`BG37_176`): after a friendly Divine Shield prevents `amount` damage,
/// gain `amount` (golden: `2 * amount`) Attack.
pub fn on_shield_prevented(c: &mut Ctx, side: Side, amount: i32) {
    if amount <= 0 {
        return;
    }
    let hardlight = cid("BG37_176");
    let targets: Vec<(EntityId, i32)> = c.boards[side]
        .iter()
        .filter(|m| m.alive() && db().normal_of(m.card) == hardlight)
        .map(|m| (m.eid, if m.golden { 2 } else { 1 }))
        .collect();
    for (eid, g) in targets {
        c.buff(eid, amount.saturating_mul(g), 0);
    }
}

pub fn scripts() -> Vec<(&'static str, Script)> {
    vec![
        // 1. Timewarped Hardlight (BG37_176): Divine Shield. After a friendly Divine Shield
        //    prevents damage, gain that much (twice that much) Attack (`on_shield_prevented`).
        ("BG37_176", E),
        // 2. Timewarped Mecherel (BG37_181): Divine Shield. After another friendly minion loses
        //    Divine Shield, gain Divine Shield.
        (
            "BG37_181",
            Script {
                on_event: Some(|c, me, e| {
                    if let Event::ShieldLost { side, eid } = e
                        && *side == me.side
                        && *eid != me.eid
                        && c.minion(me.eid)
                            .is_some_and(|m| m.alive() && !m.has(Kw::DIVINE_SHIELD))
                    {
                        c.give_kw(me.eid, Kw::DIVINE_SHIELD);
                    }
                }),
                listens: ev::SHIELD_LOST,
                ..E
            },
        ),
        // 3. Timewarped Replicator (BG37_515): Deathrattle: Discard your 2 right-most cards to
        //    summon a (Golden) Timewarped Replicator.
        (
            "BG37_515",
            Script {
                deathrattle: Some(|c, me| {
                    let hids: Vec<EntityId> = c
                        .player_ref(me.side)
                        .map(|p| {
                            p.hand
                                .iter()
                                .rev()
                                .filter(|h| crate::recruit::discardable(h))
                                .take(2)
                                .map(|h| h.hid)
                                .collect()
                        })
                        .unwrap_or_default();
                    let mut discarded = 0;
                    for hid in hids {
                        if crate::recruit::discard_card(c, me.side, hid).is_some() {
                            discarded += 1;
                        }
                    }
                    if discarded > 0 {
                        let card = if me.golden {
                            db().golden_of(cid("BG37_515"))
                        } else {
                            cid("BG37_515")
                        };
                        let m = c.new_minion(me.side, card);
                        c.summon(me.side, me.pos, m);
                    }
                }),
                ..E
            },
        ),
        // 4. Timewarped Sanctifier (BG37_Giant_171): At the end of your turn, cast Sanctify
        //    (twice). Repeat for each friendly minion with Divine Shield.
        (
            "BG37_Giant_171",
            Script {
                end_of_turn: Some(|c, me| {
                    let ds_count = c.boards[me.side]
                        .iter()
                        .filter(|m| m.alive() && m.has(Kw::DIVINE_SHIELD))
                        .count() as i32;
                    let times = me.g().saturating_mul(1 + ds_count);
                    for _ in 0..times {
                        c.you_cast(me.side, cid("BG33_817"), 0, 0, 0);
                    }
                }),
                ..E
            },
        ),
        // 5. Timewarped Bubblebot (BG37_Giant_172): Start of Combat: Give adjacent minions Divine
        //    Shield. If any already have it, it takes 2 (3) more hits to break.
        (
            "BG37_Giant_172",
            Script {
                start_of_combat: Some(|c, me| {
                    let extra = if me.golden { 3 } else { 2 };
                    for t in c.neighbors(me.eid) {
                        if c.minion(t).is_some_and(|m| m.has(Kw::DIVINE_SHIELD)) {
                            if let Some(m) = c.minion_mut(t) {
                                m.shield_hits = m.shield_hits.saturating_add(extra);
                                m.shield_max = m.shield_max.max(m.shield_hits);
                            }
                        } else {
                            c.give_kw(t, Kw::DIVINE_SHIELD);
                        }
                    }
                }),
                ..E
            },
        ),
        // 6. Timewarped Concierge (BG37_Giant_231): Tavern spells that give stats cost (1) ((2))
        //    less (`Game::spell_price`).
        ("BG37_Giant_231", E),
        // 7. Timewarped Deliverer (BG37_Giant_232): Activate (2): Discover 1 (2) Golden Tier 4
        //    minion(s).
        (
            "BG37_Giant_232",
            Script {
                activate: Some((2, TargetSpec::None, |c, me, _| {
                    for _ in 0..me.g() {
                        let cands: Vec<CardId> = c
                            .g
                            .universe
                            .iter()
                            .copied()
                            .filter(|x| {
                                let d = db().get(*x);
                                d.tier == 4 && d.golden.is_some()
                            })
                            .collect();
                        let opts: Vec<Item> = c
                            .g
                            .rng
                            .sample_indices(cands.len(), 3)
                            .into_iter()
                            .map(|i| {
                                let gcard = db().golden_of(cands[i]);
                                Item::Minion(c.new_minion(me.side, gcard))
                            })
                            .collect();
                        if !opts.is_empty() {
                            c.offer_discover(me.side, me.card, opts);
                        }
                    }
                })),
                ..E
            },
        ),
        // 8. Timewarped Looter (BG37_Giant_233): Whenever the Tavern would offer a minion from
        //    Tier 2 (Tier 3) or below, it offers a Bounty instead (`recruit.rs::refill_shop`).
        ("BG37_Giant_233", E),
        // 9. Timewarped Cage Gnawer (BG37_Giant_303): Avenge (3): Cast Goldrinn's Blessing (twice).
        (
            "BG37_Giant_303",
            Script {
                avenge: Some((3, 3, |c, me| {
                    for _ in 0..me.g() {
                        c.you_cast(me.side, cid("BG37_320"), 0, 0, 0);
                    }
                })),
                ..E
            },
        ),
        // 10. Timewarped Mount (BG37_Giant_400): Battlecry, Deathrattle, and Rally: Get 1 (2)
        //     Dragonstorm(s).
        (
            "BG37_Giant_400",
            Script {
                battlecry: Some(|c, me, _| give_n(c, me.side, "BG37_311", me.g() as usize)),
                deathrattle: Some(|c, me| give_n(c, me.side, "BG37_311", me.g() as usize)),
                rally: Some(|c, me, _| give_n(c, me.side, "BG37_311", me.g() as usize)),
                ..E
            },
        ),
        // 11. Timewarped Engineer (BG37_Giant_401): Activate (3): Trigger all your minions' end of
        //     turn effects (twice).
        (
            "BG37_Giant_401",
            Script {
                activate: Some((3, TargetSpec::None, |c, me, _| {
                    let mult = c.end_of_turn_mult(me.side).saturating_mul(me.g() as u32);
                    c.run_board_hook(me.side, |s| s.end_of_turn, mult, "end of turn");
                })),
                ..E
            },
        ),
        // 12. Timewarped Future Fighter (BG37_Giant_402): Battlecry minions in the Tavern cost
        //     (1) ((2)) less (`Game::slot_price`; hero-power blacklist in `timewarp.rs`).
        ("BG37_Giant_402", E),
        // 13. Timewarped Huhuran (BG37_Giant_500): Whenever you play a Deathrattle or Rally minion,
        //     trigger its Deathrattles and Rallies (twice).
        (
            "BG37_Giant_500",
            Script {
                on_event: Some(|c, me, e| {
                    let Event::Played { side, eid, played } = e else {
                        return;
                    };
                    if *side != me.side || played.source == me.eid {
                        return;
                    }
                    let Some((has_dr, has_rally, pos, snap)) = c.locate(*eid).map(|(_, i)| {
                        let m = &c.boards[me.side][i];
                        let dr = crate::script::minion_has(m, crate::script::Hook::Deathrattle);
                        let rl = crate::script::minion_has(m, crate::script::Hook::Rally)
                            && !crate::script::rally_untriggerable(m.card);
                        (dr, rl, i, m.clone())
                    }) else {
                        return;
                    };
                    for _ in 0..me.g() {
                        if has_dr {
                            c.run_deathrattles(me.side, &snap, pos);
                        }
                        if has_rally && c.on_board(*eid) {
                            c.trigger_rally(me.side, *eid, 0);
                        }
                    }
                }),
                listens: ev::PLAYED,
                ..E
            },
        ),
        // 14. Timewarped Mosher (BG37_Giant_502): Resilient. Activate (1): Give another Demon
        //     +30 (+60) Health and Resilient.
        (
            "BG37_Giant_502",
            Script {
                activate: Some((1, TargetSpec::AnyRaceOther(Races::DEMON), |c, me, t| {
                    if t != 0 {
                        c.buff(t, 0, 30 * me.g());
                        c.give_kw(t, Kw::RESILIENT);
                    }
                })),
                ..E
            },
        ),
        // 15. Timewarped Terrorguard (BG37_Giant_503): After you cast a Tavern spell, add 2 (4)
        //     Fodders to your next Refresh.
        (
            "BG37_Giant_503",
            Script {
                on_event: Some(|c, me, e| {
                    if matches!(e, Event::SpellCast { side, tavern: true, .. } if *side == me.side)
                    {
                        c.add_fodder(me.side, (2 * me.g()) as u8, 1);
                    }
                }),
                listens: ev::SPELL_CAST,
                ..E
            },
        ),
        // 16. Timewarped K'Thir (BG37_Giant_526): Activate (0): Discard all cards in your hand.
        //     Give your minions +3/+3 (+6/+6) for each discarded.
        (
            "BG37_Giant_526",
            Script {
                activate: Some((0, TargetSpec::None, |c, me, _| {
                    let hids: Vec<EntityId> = c
                        .player_ref(me.side)
                        .map(|p| {
                            p.hand
                                .iter()
                                .filter(|h| crate::recruit::discardable(h))
                                .map(|h| h.hid)
                                .collect()
                        })
                        .unwrap_or_default();
                    let mut n = 0i32;
                    for hid in hids {
                        if crate::recruit::discard_card(c, me.side, hid).is_some() {
                            n += 1;
                        }
                    }
                    if n > 0 {
                        let v = 3i32.saturating_mul(me.g()).saturating_mul(n);
                        for t in c.friendly(me.side) {
                            c.buff(t, v, v);
                        }
                    }
                })),
                ..E
            },
        ),
        // 17. Timewarped Converter (BG37_Giant_528): Deathrattle: Give your Deity +3/+3 (+6/+6).
        //     (Improved by each card you've discarded this game!)
        (
            "BG37_Giant_528",
            Script {
                deathrattle: Some(|c, me| {
                    let n = c.player_ref(me.side).map_or(0, |p| p.stats.cards_discarded);
                    let v = 3i32.saturating_mul(me.g()).saturating_mul(1 + n);
                    buff_deity(c, me.side, v, v);
                }),
                shown: Some(|c, sh| {
                    let n = c.player_ref(sh.side).map_or(0, |p| p.stats.cards_discarded);
                    let v = 3i32.saturating_mul(sh.g()).saturating_mul(1 + n);
                    vec![v, v]
                }),
                ..E
            },
        ),
        // 18. Timewarped Voidpriest (BG37_Giant_529): After you discard a card, get a copy of it.
        //     (3 (6) times per turn.)
        (
            "BG37_Giant_529",
            Script {
                on_event: Some(|c, me, e| {
                    let Event::Discarded { side, card } = e else {
                        return;
                    };
                    if *side != me.side {
                        return;
                    }
                    let limit = 3 * me.g();
                    let ok = if let Some(m) = c.minion_mut(me.eid) {
                        if m.counter < limit {
                            m.counter += 1;
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    };
                    if ok {
                        c.give_card(me.side, *card);
                    }
                }),
                start_of_turn: Some(|c, me| {
                    if let Some(m) = c.minion_mut(me.eid) {
                        m.counter = 0;
                    }
                }),
                listens: ev::DISCARDED,
                ..E
            },
        ),
        // 19. Timewarped Spawn of N'Zoth (BG37_Giant_531): Deathrattle: Give this minion's
        //     (double) maximum Attack to your Deity.
        (
            "BG37_Giant_531",
            Script {
                deathrattle: Some(|c, me| {
                    let atk = c
                        .dead_record(me.side, me.eid)
                        .map(|r| r.peak_atk)
                        .or_else(|| c.minion(me.eid).map(|m| m.peak_atk))
                        .unwrap_or(8 * me.g());
                    buff_deity(c, me.side, atk.max(0).saturating_mul(me.g()), 0);
                }),
                ..E
            },
        ),
        // 20. Timewarped Bronze Gatekeeper (BG37_Giant_532): Magnetic, Resilient.
        ("BG37_Giant_532", E),
        // 21. Timewarped Clunker (BG37_Giant_533): Activate (2): Discover 3 (6) Magnetic Mechs.
        (
            "BG37_Giant_533",
            Script {
                activate: Some((2, TargetSpec::None, |c, me, _| {
                    let tier = c.tier(me.side);
                    for _ in 0..(3 * me.g()) {
                        c.discover_minion(me.side, me.card, 3, |d| {
                            d.races.intersects(Races::MECH)
                                && d.kw.has(Kw::MAGNETIC)
                                && d.tier <= tier
                        });
                    }
                })),
                ..E
            },
        ),
        // 22. Timewarped Eye of Go'rath (BG37_Giant_534): Start of Combat: Gain the (double)
        //     stats of your Deity.
        (
            "BG37_Giant_534",
            Script {
                start_of_combat: Some(|c, me| {
                    if let Some(d) = c.player_ref(me.side).and_then(|p| p.deity.as_ref()) {
                        let (a, h) = (
                            d.atk.max(0).saturating_mul(me.g()),
                            d.hp.max(0).saturating_mul(me.g()),
                        );
                        c.buff(me.eid, a, h);
                    }
                }),
                ..E
            },
        ),
        // 23. Timewarped Sweet Tooth (BG37_Giant_535): Battlecry and Deathrattle: Get 1 (2)
        //     Corrupted Coin(s) (`BG36_303`).
        (
            "BG37_Giant_535",
            Script {
                battlecry: Some(|c, me, _| give_n(c, me.side, "BG36_303", me.g() as usize)),
                deathrattle: Some(|c, me| give_n(c, me.side, "BG36_303", me.g() as usize)),
                ..E
            },
        ),
        // 24. Timewarped Slinger (BG37_Giant_801): Battlecry: Make another Murloc (two other
        //     Murlocs) Golden.
        (
            "BG37_Giant_801",
            Script {
                battlecry: Some(|c, me, t| {
                    if t != 0
                        && let Some(m) = c.find_any_mut(t)
                    {
                        make_golden(m);
                    }
                    if me.golden {
                        let cands = c.friendly_where(me.side, |m| {
                            m.eid != me.eid
                                && m.eid != t
                                && m.is(Races::MURLOC)
                                && !m.golden
                                && db().get(m.card).golden.is_some()
                        });
                        if let Some(&extra) = c.g.rng.pick(&cands)
                            && let Some(m) = c.minion_mut(extra)
                        {
                            make_golden(m);
                        }
                    }
                }),
                battlecry_target: TargetSpec::AnyRaceOther(Races::MURLOC),
                ..E
            },
        ),
        // 25. Timewarped Flat Tusk (BG37_Giant_810): Whenever you spend 5 Gold, this plays 1 (2)
        //     Blood Gem(s) on all your Quilboar. (5 Gold left!)
        (
            "BG37_Giant_810",
            Script {
                on_event: Some(|c, me, e| {
                    gold_counter(c, me, e, 5, |c, me| {
                        for t in c.friendly_where(me.side, |m| m.is(Races::QUILBOAR)) {
                            gems_on(c, me.side, t, me.g());
                        }
                    });
                }),
                listens: ev::GOLD_SPENT,
                shown: Some(|_, sh| vec![5, (5 - sh.counter()).max(0)]),
                ..E
            },
        ),
        // 26. Timewarped Endurer (BG37_Giant_811): After you play a Blood Gem on a minion, give it
        //     Resilient until next turn. (3 (6) times per turn.)
        (
            "BG37_Giant_811",
            Script {
                on_event: Some(|c, me, e| {
                    let Event::GemPlayed { side, target } = e else {
                        return;
                    };
                    if *side != me.side || *target == 0 {
                        return;
                    }
                    let limit = 3 * me.g();
                    let ok = if let Some(m) = c.minion_mut(me.eid) {
                        if m.counter < limit {
                            m.counter += 1;
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    };
                    if ok {
                        c.give_kw_temp(*target, Kw::RESILIENT);
                    }
                }),
                start_of_turn: Some(|c, me| {
                    if let Some(m) = c.minion_mut(me.eid) {
                        m.counter = 0;
                    }
                }),
                listens: ev::GEM_PLAYED,
                ..E
            },
        ),
        // 27. Timewarped Gem Smuggler (BG37_Giant_812): Battlecry and Activate (0): This plays
        //     2 (4) Blood Gems on all your other minions.
        (
            "BG37_Giant_812",
            Script {
                battlecry: Some(|c, me, _| {
                    for t in c.friendly_where(me.side, |m| m.eid != me.eid) {
                        gems_on(c, me.side, t, 2 * me.g());
                    }
                }),
                activate: Some((0, TargetSpec::None, |c, me, _| {
                    for t in c.friendly_where(me.side, |m| m.eid != me.eid) {
                        gems_on(c, me.side, t, 2 * me.g());
                    }
                })),
                ..E
            },
        ),
        // 28. Timewarped Sergeant (BG37_Giant_820): Deathrattle: Give your other minions +3 (+6)
        //     Health. (Improves permanently after this gains Attack! `engine.rs::stats_changed`)
        (
            "BG37_Giant_820",
            Script {
                deathrattle: Some(|c, me| {
                    let cnt = c
                        .minion(me.eid)
                        .map(|m| m.counter)
                        .or_else(|| c.dead_record(me.side, me.eid).map(|d| d.counter))
                        .unwrap_or(0);
                    let hp = 3i32.saturating_mul(me.g().saturating_add(cnt));
                    for t in c.friendly_where(me.side, |m| m.eid != me.eid) {
                        c.buff(t, 0, hp);
                    }
                }),
                flags: flag::IMPROVES,
                shown: Some(|_, sh| {
                    let hp = 3i32.saturating_mul(sh.g().saturating_add(sh.counter()));
                    vec![hp]
                }),
                ..E
            },
        ),
        // 29. Timewarped Nightmare (BG37_Giant_822): Deathrattle: Give a different friendly Undead
        //     "Deathrattle: Summon a (Golden) Timewarped Nightmare."
        (
            "BG37_Giant_822",
            Script {
                deathrattle: Some(|c, me| {
                    let host_card = c
                        .dead_record(me.side, me.eid)
                        .map(|r| r.card)
                        .or_else(|| c.minion(me.eid).map(|m| m.card));
                    let own = cid("BG37_Giant_822");
                    if host_card.is_some_and(|hc| db().normal_of(hc) == own) {
                        // A Nightmare itself died: pass this Deathrattle to a different Undead.
                        if let Some(t) = c
                            .random_friendly(me.side, |m| m.is(Races::UNDEAD) && m.eid != me.eid)
                            && let Some(m) = c.minion_mut(t)
                        {
                            m.gained_dr.push(me.card);
                        }
                    } else {
                        // Triggered from another Undead's `gained_dr`: summon a (Golden) Nightmare!
                        let card = if me.golden {
                            db().golden_of(own)
                        } else {
                            own
                        };
                        let m = c.new_minion(me.side, card);
                        c.summon(me.side, me.pos, m);
                    }
                }),
                ..E
            },
        ),
        // 30. Timewarped Sabercat (BG37_Giant_823): Whenever a friendly Deathrattle minion dies,
        //     your Tavern spells give an extra +2 (+4) Attack this game.
        (
            "BG37_Giant_823",
            Script {
                on_event: Some(|c, me, e| {
                    if let Event::Died { side, card, .. } = e
                        && *side == me.side
                        && db().get(*card).mech.has(Mech::DEATHRATTLE)
                        && let Some(p) = c.player(me.side)
                    {
                        p.stats.spell_atk = p.stats.spell_atk.saturating_add(2 * me.g());
                    }
                }),
                listens: ev::DIED,
                ..E
            },
        ),
        // 31. Timewarped Mirror Mage (BG37_Giant_826): Activate (0): Get 1 (2) plain copy(s) of a
        //     random friendly minion (except Timewarped minions).
        (
            "BG37_Giant_826",
            Script {
                activate: Some((0, TargetSpec::None, |c, me, _| {
                    let cands: Vec<CardId> = c.boards[me.side]
                        .iter()
                        .filter(|m| !db().get(db().normal_of(m.card)).pools.timewarp)
                        .map(|m| db().normal_of(m.card))
                        .collect();
                    if let Some(&card) = c.g.rng.pick(&cands) {
                        for _ in 0..me.g() {
                            c.give_card(me.side, card);
                        }
                    }
                })),
                ..E
            },
        ),
        // 32. Timewarped Thunder Knight (BG37_Giant_830): Battlecry and Deathrattle: Get 1 (2)
        //     Command the Elements (`BG37_894`).
        (
            "BG37_Giant_830",
            Script {
                battlecry: Some(|c, me, _| give_n(c, me.side, "BG37_894", me.g() as usize)),
                deathrattle: Some(|c, me| give_n(c, me.side, "BG37_894", me.g() as usize)),
                ..E
            },
        ),
        // 33. Timewarped Nether Construct (BG37_Giant_831): Activate (1): Double (Triple) the
        //     stats of minions in the Tavern.
        (
            "BG37_Giant_831",
            Script {
                activate: Some((1, TargetSpec::None, |c, me, _| {
                    let extra = if me.golden { 2 } else { 1 };
                    let sids = c.tavern_minions(me.side);
                    for sid in sids {
                        if let Some((a, h)) =
                            c.find_any(sid).map(|m| (m.atk.max(0), m.max_hp.max(0)))
                        {
                            c.buff(sid, a.saturating_mul(extra), h.saturating_mul(extra));
                        }
                    }
                })),
                ..E
            },
        ),
        // 34. Timewarped Wallow (BG37_Giant_892): Activate (3): Discover 1 (2) minion(s) of your
        //     most common type from Tier 4 or above with a Dark Gift.
        (
            "BG37_Giant_892",
            Script {
                activate: Some((3, TargetSpec::None, |c, me, _| {
                    let r = c.most_common_race(me.side).unwrap_or(Races::NONE);
                    for _ in 0..me.g() {
                        super::heroes_special::discover_with_gift_race_min(
                            c, me.side, me.card, r, 4,
                        );
                    }
                })),
                ..E
            },
        ),
        // 35. Timewarped Murozond (BG37_Giant_893): Activate (0): Discover 1 (2) 2-Cost card(s)
        //     from the Major Timewarp.
        (
            "BG37_Giant_893",
            Script {
                activate: Some((0, TargetSpec::None, |c, me, _| {
                    for _ in 0..me.g() {
                        super::tw_spells::discover_timewarp(c, me, 5, 2, false);
                    }
                })),
                ..E
            },
        ),
        // 36. Timewarped Phalanx (BG37_Giant_894): Deathrattle: Give a friendly minion of each
        //     type +2/+2 (+4/+4) permanently. Improves after you play a minion with no type.
        (
            "BG37_Giant_894",
            Script {
                deathrattle: Some(|c, me| {
                    let cnt = c
                        .minion(me.eid)
                        .map(|m| m.counter)
                        .or_else(|| c.dead_record(me.side, me.eid).map(|d| d.counter))
                        .unwrap_or(0);
                    let v = 2i32.saturating_mul(me.g().saturating_add(cnt));
                    for (t, _) in one_minion_per_type(c, me.side, |_| true) {
                        c.buff_perm(me.side, t, v, v);
                    }
                }),
                on_event: Some(|c, me, e| {
                    if let Event::Played { side, played, .. } = e
                        && *side == me.side
                        && played.source != me.eid
                        && played.races.is_none()
                    {
                        c.counter_perm(me.side, me.eid, me.g());
                    }
                }),
                listens: ev::PLAYED,
                flags: flag::IMPROVES,
                shown: Some(|_, sh| {
                    let v = 2i32.saturating_mul(sh.g().saturating_add(sh.counter()));
                    vec![v, v]
                }),
                ..E
            },
        ),
        // 37. Timewarped Tickatus (BG37_Giant_897): Activate (3): Discover 1 (2) Tier 3 Darkmoon
        //     Prize(s).
        (
            "BG37_Giant_897",
            Script {
                activate: Some((3, TargetSpec::None, |c, me, _| {
                    for _ in 0..me.g() {
                        super::darkmoon::discover_prize(c, me.side, me.card, 3);
                    }
                })),
                ..E
            },
        ),
        // 38. Timewarped Amalgadon (BG37_Giant_900): Divine Shield, Taunt, Windfury, Venomous.
        //     Deathrattle: Summon two (four) 1/1 Plants (`UNG_999t2t1`).
        (
            "BG37_Giant_900",
            Script {
                deathrattle: Some(|c, me| {
                    c.summon_card(me.side, me.pos, cid("UNG_999t2t1"), (2 * me.g()) as usize);
                }),
                ..E
            },
        ),
        // 39. Timewarped Ball of Minions (BG37_Giant_901): Activate (3): Give a different friendly
        //     minion this minion's (double) stats.
        (
            "BG37_Giant_901",
            Script {
                activate: Some((3, TargetSpec::FriendlyOther, |c, me, t| {
                    if t != 0
                        && let Some((a, h)) =
                            c.minion(me.eid).map(|m| (m.atk.max(0), m.max_hp.max(0)))
                    {
                        c.buff(t, a.saturating_mul(me.g()), h.saturating_mul(me.g()));
                    }
                })),
                ..E
            },
        ),
        // 40. Timewarped Tour Group (BG37_Giant_902): Whenever you play a card, give friendly
        //     minions of its Tier or higher +2/+2 (+4/+4).
        (
            "BG37_Giant_902",
            Script {
                on_event: Some(|c, me, e| {
                    if let Event::CardPlayed { side, card, eid } = e
                        && *side == me.side
                        && *eid != me.eid
                    {
                        let tier = db().get(*card).tier;
                        if tier > 0 {
                            let v = 2 * me.g();
                            for t in c.friendly_where(me.side, |m| m.tier >= tier) {
                                c.buff(t, v, v);
                            }
                        }
                    }
                }),
                listens: ev::CARD_PLAYED,
                ..E
            },
        ),
    ]
}
