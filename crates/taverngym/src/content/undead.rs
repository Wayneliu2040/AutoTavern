//! Undead (phase 1).

use super::*;

/// "Your Undead have +a Attack this game (wherever they are)".
fn undead_atk(c: &mut Ctx, side: Side, a: i32) {
    c.bump_player_stat(side, |s| s.undead_atk = s.undead_atk.saturating_add(a));
}

fn discover_undead(c: &mut Ctx, me: Me) {
    let tier = c.tier(me.side);
    for _ in 0..me.g() {
        c.discover_minion(me.side, me.card, 3, |d| {
            d.races.intersects(Races::UNDEAD) && d.tier <= tier
        });
    }
}

pub fn scripts() -> Vec<(&'static str, Script)> {
    vec![
        // Maw Caster: Battlecry: destroy a friendly Undead to Discover an Undead (2).
        (
            "BG32_340",
            Script {
                battlecry: Some(|c, me, t| {
                    if !c
                        .minion(t)
                        .is_some_and(|m| m.alive() && m.is(Races::UNDEAD))
                    {
                        return;
                    }
                    c.destroy(t);
                    c.resolve_deaths();
                    discover_undead(c, me);
                }),
                battlecry_target: TargetSpec::FriendlyRaceOther(Races::UNDEAD),
                ..E
            },
        ),
        // Friendly Geist: Deathrattle: Tavern spells give an extra +1 (+2) Attack this game.
        (
            "BG32_880",
            Script {
                deathrattle: Some(|c, me| {
                    if let Some(p) = c.player(me.side) {
                        p.stats.spell_atk = p.stats.spell_atk.saturating_add(me.g());
                    }
                }),
                ..E
            },
        ),
        // Dead Bellringer: Activate (1): give a different friendly Undead Reborn, then destroy
        // it to gain +4/+4 (+8/+8).
        (
            "BG36_511",
            Script {
                activate: Some((
                    1,
                    TargetSpec::FriendlyRaceOther(Races::UNDEAD),
                    |c, me, t| {
                        if t == 0 {
                            return;
                        }
                        c.give_kw(t, Kw::REBORN);
                        c.destroy(t);
                        c.resolve_deaths();
                        c.buff(me.eid, 4 * me.g(), 4 * me.g());
                    },
                )),
                ..E
            },
        ),
        // Drustfallen Butcher: Avenge (4): get 1 (2) Butcherings.
        (
            "BG32_324",
            Script {
                avenge: Some((4, 4, |c, me| {
                    give_n(c, me.side, "BG28_604", me.g() as usize)
                })),
                ..E
            },
        ),
        // Butchering: destroy a friendly Undead; your Undead have +8 Attack this game. A Tavern
        // spell with a number: the Tavern-spell bonus adds to it, both parts - the spell's missing
        // number is a 0, so a bonus with Health gives your Undead that Health this game as well.
        (
            "BG28_604",
            Script {
                spell: Some(|c, me, t| {
                    if !c
                        .minion(t)
                        .is_some_and(|m| m.alive() && m.is(Races::UNDEAD))
                    {
                        return;
                    }
                    c.destroy(t);
                    c.resolve_deaths();
                    let (ea, eh) = c.spell_extra(me.side);
                    c.bump_player_stat(me.side, |s| {
                        s.undead_atk = s.undead_atk.saturating_add(ea.saturating_add(8));
                        s.undead_hp = s.undead_hp.saturating_add(eh);
                    });
                }),
                spell_target: TargetSpec::FriendlyRace(Races::UNDEAD),
                // "Destroy a friendly Undead. Your Undead have +8 Attack this game (wherever
                // they are)."
                shown: Some(|c, sh| vec![c.spell_extra(sh.side).0.saturating_add(8)]),
                ..E
            },
        ),
        // Eternal Tycoon (back in 36.6.3): Avenge (5): summon an Eternal Knight (golden: a
        // Golden one); it attacks immediately. Queued like the other "summon and attack"
        // effects: it waits for board space.
        (
            "BG34_403",
            Script {
                avenge: Some((5, 5, |c, me| {
                    let knight = cid(ETERNAL_KNIGHT);
                    let card = if me.golden {
                        db().golden_of(knight)
                    } else {
                        knight
                    };
                    let m = c.new_minion(me.side, card);
                    c.when_space(me.side, crate::engine::SpaceReq::AttackNow(m));
                })),
                ..E
            },
        ),
        // Lichling Hoarder: Avenge (3): get 1 (2) plain copies of a minion that started in your
        // warband this combat.
        (
            "BG36_848",
            Script {
                avenge: Some((3, 3, |c, me| {
                    let Some(p) = c.owner[me.side] else { return };
                    let start: Vec<CardId> = c.g.players[p].board.iter().map(|m| m.card).collect();
                    let Some(&card) = c.g.rng.pick(&start) else {
                        return;
                    };
                    for _ in 0..me.g() {
                        c.give_card(me.side, db().normal_of(card));
                    }
                })),
                ..E
            },
        ),
        // Forsaken Weaver: after you cast a Tavern spell, your Undead have +3 (+6) Attack this
        // game.
        (
            "BG34_692",
            Script {
                on_event: Some(|c, me, e| {
                    if matches!(e, Event::SpellCast { side, tavern: true, .. } if *side == me.side)
                    {
                        undead_atk(c, me.side, 3 * me.g());
                    }
                }),
                listens: ev::SPELL_CAST,
                ..E
            },
        ),
        // Snazzy Phantom: after a friendly minion is Reborn, give stats equal to its Attack
        // (double) to your right-most Undead.
        (
            "BG36_515",
            Script {
                on_event: Some(|c, me, e| {
                    let Event::Reborn { side, eid } = e else {
                        return;
                    };
                    if *side != me.side {
                        return;
                    }
                    let Some(a) = c.minion(*eid).map(|m| m.atk) else {
                        return;
                    };
                    let t = c.boards[me.side]
                        .iter()
                        .rev()
                        .find(|m| m.alive() && m.is(Races::UNDEAD))
                        .map(|m| m.eid);
                    if let Some(t) = t {
                        c.buff(t, a.saturating_mul(me.g()), a.saturating_mul(me.g()));
                    }
                }),
                listens: ev::REBORN,
                ..E
            },
        ),
        // ---- 37.2.2 new & returning Undead (Phase 1C-2) ----
        // Patrolling Gargoyle: Battlecry: Get 1 (2) Unholy Ritual(s).
        (
            "BG37_041",
            Script {
                battlecry: Some(|c, me, _| give_n(c, me.side, "BG37_900", me.g() as usize)),
                ..E
            },
        ),
        // Graveyard Skulker: Activate (0): Destroy another friendly Undead to gain 2 (4) Gold.
        (
            "BG37_870",
            Script {
                activate: Some((
                    0,
                    TargetSpec::FriendlyRaceOther(Races::UNDEAD),
                    |c, me, t| {
                        if !c
                            .minion(t)
                            .is_some_and(|m| m.alive() && m.is(Races::UNDEAD))
                        {
                            return;
                        }
                        c.destroy(t);
                        c.resolve_deaths();
                        c.gain_gold(me.side, 2 * me.g());
                    },
                )),
                ..E
            },
        ),
        // Saronite Colossus: Whenever you would summon an excess minion, give your highest-Health
        // minion +12/+12 (+24/+24).
        (
            "BG37_039",
            Script {
                on_event: Some(|c, me, e| {
                    if !matches!(e, Event::SummonFailed { side, .. } if *side == me.side) {
                        return;
                    }
                    let keyed: Vec<(EntityId, i64)> = c.boards[me.side]
                        .iter()
                        .filter(|m| m.alive())
                        .map(|m| (m.eid, m.hp as i64))
                        .collect();
                    if let Some(t) = c.pick_max(keyed) {
                        c.buff(t, 12 * me.g(), 12 * me.g());
                    }
                }),
                listens: ev::SUMMON_FAILED,
                ..E
            },
        ),
        // Ossifier: Whenever you cast a spell on this, summon 1 (2) 1/1 Skeleton(s). (3 times per turn.)
        (
            "BG37_110",
            Script {
                flags: flag::TURN_USES,
                on_event: Some(|c, me, e| {
                    if !aimed_at_me(c, me, e) {
                        return;
                    }
                    let Some(used) = c.minion(me.eid).map(|m| m.counter) else {
                        return;
                    };
                    if used >= 3 {
                        return;
                    }
                    if let Some(m) = c.minion_mut(me.eid) {
                        m.counter += 1;
                    }
                    let pos = c.locate(me.eid).map_or(c.boards[me.side].len(), |(_, i)| i + 1);
                    for i in 0..(me.g() as usize) {
                        let sk = c.new_minion(me.side, cid("BG_ICC_026t"));
                        c.summon(me.side, pos + i, sk);
                    }
                }),
                listens: ev::SPELL_CAST,
                start_of_turn: Some(|c, me| {
                    if let Some(m) = c.minion_mut(me.eid) {
                        m.counter = 0;
                    }
                }),
                ..E
            },
        ),
        // Scaretaker: Activate (1): Cast Unholy Ritual on another Undead (twice).
        (
            "BG37_871",
            Script {
                activate: Some((1, TargetSpec::AnyRaceOther(Races::UNDEAD), |c, me, t| {
                    for _ in 0..me.g() {
                        c.you_cast(me.side, cid("BG37_900"), 0, t, 0);
                    }
                })),
                ..E
            },
        ),
        // Shackled Shade: Whenever a friendly Deathrattle minion dies, your Undead have +3 (+6)
        // Attack this game (wherever they are).
        (
            "BG37_876",
            Script {
                on_event: Some(|c, me, e| {
                    if let Event::Died { side, eid, .. } = e
                        && *side == me.side
                        && c.dead_record(me.side, *eid)
                            .is_some_and(|r| r.had_deathrattle)
                    {
                        undead_atk(c, me.side, 3 * me.g());
                    }
                }),
                listens: ev::DIED,
                ..E
            },
        ),
        // Thundering Abomination (37.2.2 rework): Whenever you summon an Undead, gain +3/+3
        // (+6/+6) permanently. (+9/+9 (+18/+18) if it doesn't fit!)
        (
            "BG30_124",
            Script {
                on_event: Some(|c, me, e| match e {
                    Event::Summoned { side, eid }
                        if *side == me.side
                            && *eid != me.eid
                            && c.minion(*eid).is_some_and(|m| m.is(Races::UNDEAD)) =>
                    {
                        c.buff_perm(me.side, me.eid, 3 * me.g(), 3 * me.g());
                    }
                    Event::SummonFailed { side, races, .. }
                        if *side == me.side && races.intersects(Races::UNDEAD) =>
                    {
                        c.buff_perm(me.side, me.eid, 9 * me.g(), 9 * me.g());
                    }
                    _ => {}
                }),
                listens: ev::SUMMONED | ev::SUMMON_FAILED,
                ..E
            },
        ),
        // Wintergrasp Ghoul: Deathrattle: Get 1 (2) Tomb Turning(s).
        (
            "BG34_694",
            Script {
                deathrattle: Some(|c, me| give_n(c, me.side, "BG34_888", me.g() as usize)),
                ..E
            },
        ),
        // Catacomb Crasher (37.2.2): Whenever you would summon an excess minion, give your
        // minions +3/+2 (+6/+4) permanently.
        (
            "BG30_129",
            Script {
                on_event: Some(|c, me, e| {
                    if matches!(e, Event::SummonFailed { side, .. } if *side == me.side) {
                        for t in c.friendly(me.side) {
                            c.buff_perm(me.side, t, 3 * me.g(), 2 * me.g());
                        }
                    }
                }),
                listens: ev::SUMMON_FAILED,
                ..E
            },
        ),
    ]
}
