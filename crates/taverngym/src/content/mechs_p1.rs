//! Mechs (phase 1).

use super::*;

// The client's Satellite (Spark Snapper's and Reusable Batteries' BG31_171te enchantment); its
// stats are always set.
const SATELLITE: &str = "BG31_171t";

/// Magnetize a Satellite with stats `a`/`h` to `host`.
fn satellite(c: &mut Ctx, side: Side, host: EntityId, a: i32, h: i32) {
    let mut m = c.new_minion(side, cid(SATELLITE));
    m.set_stats(a, h);
    crate::recruit::magnetize_onto(c, side, host, m);
}

/// Stats that go into the Magnetization a host has just taken (no card attached of their own).
fn fold_into_magnet(c: &mut Ctx, host: EntityId, a: i32, h: i32) {
    let Some(m) = c.minion_mut(host) else { return };
    m.add_stats(a, h);
    c.stats_changed(host, a.max(0), h.max(0));
}

fn mech_played(_c: &Ctx, me: Me, e: &Event) -> Option<EntityId> {
    match e {
        Event::Played { side, eid, played }
            if *side == me.side
                && played.source != me.eid
                && played.races.intersects(Races::MECH) =>
        {
            Some(*eid)
        }
        _ => None,
    }
}

pub fn scripts() -> Vec<(&'static str, Script)> {
    vec![
        // Mechagnome Interpreter: whenever you play or Magnetize a Mech, give it +3/+1 (+6/+2).
        (
            "BG31_177",
            Script {
                on_event: Some(|c, me, e| {
                    let t = match e {
                        Event::Magnetized { side, host, card }
                            if *side == me.side
                                && db().get(*card).races.intersects(Races::MECH) =>
                        {
                            Some(*host)
                        }
                        // "Play or Magnetize": one trigger per action.
                        _ if c.magnet_play => None,
                        _ => mech_played(c, me, e),
                    };
                    if let Some(t) = t {
                        c.buff(t, 3 * me.g(), me.g());
                    }
                }),
                listens: ev::PLAYED | ev::MAGNETIZED,
                ..E
            },
        ),
        // Rescue Bot (37.2.2): Taunt. Battlecry and Deathrattle: Get 1 (2) Repair Job(s).
        (
            "BG36_854",
            Script {
                battlecry: Some(|c, me, _| give_n(c, me.side, "BG36_624", me.g() as usize)),
                deathrattle: Some(|c, me| give_n(c, me.side, "BG36_624", me.g() as usize)),
                ..E
            },
        ),
        // Enchanted Sentinel: Tavern spells give an extra +1/+1 (+2/+2) (`Ctx::spell_extra`).
        ("BG35_341", E),
        // Drone Duplicator: Activate (1): the next Magnetization to this this turn happens 1 (2)
        // extra times (`magnetize_onto`).
        (
            "BG36_506",
            Script {
                activate: Some((1, TargetSpec::None, |c, me, _| {
                    if let Some(m) = c.minion_mut(me.eid) {
                        m.counter = me.g();
                    }
                })),
                start_of_turn: Some(|c, me| {
                    if let Some(m) = c.minion_mut(me.eid) {
                        m.counter = 0;
                    }
                }),
                ..E
            },
        ),
        // Gearfin: end of turn, get 2 (4) random 1-Cost Tavern spells.
        (
            "BG36_764",
            Script {
                end_of_turn: Some(|c, me| {
                    let tier = c.tier(me.side);
                    for _ in 0..2 * me.g() {
                        if let Some(s) = c.random_spell(|d| d.cost == 1 && d.tier <= tier) {
                            c.give_card(me.side, s);
                        }
                    }
                }),
                ..E
            },
        ),
        // Glambot: whenever you cast a spell on a Mech, Magnetize a 4/4 Satellite to it (twice).
        (
            "BG36_853",
            Script {
                on_event: Some(|c, me, e| {
                    let Event::SpellCast { side, target, .. } = e else {
                        return;
                    };
                    if *side != me.side || !c.on_board(*target) {
                        return;
                    }
                    if c.minion(*target).is_some_and(|m| {
                        m.is(Races::MECH) && c.locate(m.eid).map(|l| l.0) == Some(me.side)
                    }) {
                        for _ in 0..me.g() {
                            satellite(c, me.side, *target, 5, 5);
                        }
                    }
                }),
                listens: ev::SPELL_CAST,
                ..E
            },
        ),
        // Charging Czarina: whenever you cast a Tavern spell, your Divine Shield minions get
        // +4 (+8) Attack.
        (
            "BG28_741",
            Script {
                on_event: Some(|c, me, e| {
                    if matches!(e, Event::SpellCast { side, tavern: true, .. } if *side == me.side)
                    {
                        // Czarina Portrait: they also give Health.
                        let h = if has_trinket(c, me.side, "BG32_MagicItem_283") {
                            4 * me.g()
                        } else {
                            0
                        };
                        for t in c.friendly_where(me.side, |m| m.has(Kw::DIVINE_SHIELD)) {
                            c.buff(t, 4 * me.g(), h);
                        }
                    }
                }),
                listens: ev::SPELL_CAST,
                ..E
            },
        ),
        // Spark Snapper: whenever you play a Mech, Magnetize a 2/3 (4/6) Satellite to it and
        // improve this (each improvement adds the base stats again).
        (
            "BG36_851",
            Script {
                on_event: Some(|c, me, e| {
                    let Some(t) = mech_played(c, me, e) else {
                        return;
                    };
                    let k = me
                        .g()
                        .saturating_add(c.minion(me.eid).map_or(0, |m| m.counter));
                    if c.magnet_play {
                        // The Mech was played by Magnetizing it: "it" is the magnet, already part
                        // of the host. The client puts the Satellite's stats into that
                        // Magnetization, no Satellite of its own (client 2026-10-22, 20 cases:
                        // the host's attached cards and Utility Drone's count).
                        fold_into_magnet(c, t, 2i32.saturating_mul(k), 2i32.saturating_mul(k));
                    } else {
                        satellite(
                            c,
                            me.side,
                            t,
                            2i32.saturating_mul(k),
                            2i32.saturating_mul(k),
                        );
                    }
                    c.counter_perm(me.side, me.eid, me.g());
                }),
                listens: ev::PLAYED,
                flags: flag::IMPROVES,
                // "Whenever you play a Mech, Magnetize a 2/2 Satellite to it and improve this."
                shown: Some(|_, sh| {
                    let k = sh.g().saturating_add(sh.counter());
                    vec![2i32.saturating_mul(k), 2i32.saturating_mul(k)]
                }),
                ..E
            },
        ),
        // Utility Drone: end of turn, give your minions +4/+5 (+8/+10) per Magnetization.
        (
            "BG26_152",
            Script {
                end_of_turn: Some(|c, me| {
                    let targets: Vec<(EntityId, i32)> = c.boards[me.side]
                        .iter()
                        .map(|m| {
                            let n = m
                                .attached
                                .iter()
                                .filter(|a| db().get(**a).kind == crate::cards::CardKind::Minion)
                                .count() as i32;
                            (m.eid, n)
                        })
                        .collect();
                    for (t, n) in targets {
                        if n > 0 {
                            c.buff(t, 4 * me.g() * n, 5 * me.g() * n);
                        }
                    }
                }),
                ..E
            },
        ),
        // Falling Sky Golem: +4/+2 (+8/+4) per Deathrattle triggered (`apply_bonuses`).
        ("BG35_342", E),
        // ------------------------------------------------------------------ 37.2.2 Mechs (Phase 1C-3)
        // Annoy-o-Module: Magnetic, Divine Shield, Taunt.
        ("BG_BOT_911", E),
        // Ancestral Automaton (37.2.2): +4/+2 (+8/+4) for each other Automaton summoned this game
        // (`Ctx::summon` & `bonus_of`).
        ("BG_TTN_401", E),
        // Auto Assembler: Magnetic. Deathrattle: Summon a (Golden) Ancestral Automaton.
        (
            "BG32_172",
            Script {
                deathrattle: Some(|c, me| {
                    let card = if me.golden {
                        db().golden_of(cid("BG_TTN_401"))
                    } else {
                        cid("BG_TTN_401")
                    };
                    let m = c.new_minion(me.side, card);
                    c.summon(me.side, me.pos, m);
                }),
                ..E
            },
        ),
        // Deflect-o-Bot: Divine Shield. Whenever you summon a Mech during combat, gain +2 (+4)
        // Attack and Divine Shield.
        (
            "BGS_071",
            Script {
                on_event: Some(|c, me, e| {
                    if let Event::Summoned { side, eid } = e
                        && c.combat
                        && *side == me.side
                        && *eid != me.eid
                        && c.minion(*eid).is_some_and(|m| m.is(Races::MECH))
                    {
                        c.buff(me.eid, 2 * me.g(), 0);
                        c.give_kw(me.eid, Kw::DIVINE_SHIELD);
                    }
                }),
                listens: ev::SUMMONED,
                ..E
            },
        ),
        // Clunker Junker: Battlecry: Choose a friendly Mech. Discover 1 (2) Mech(s) to Magnetize
        // to it.
        (
            "BG29_503",
            Script {
                battlecry: Some(|c, me, t| {
                    if t == 0 {
                        return;
                    }
                    let tier = c.tier(me.side);
                    for _ in 0..me.g() {
                        offer_targeted_transform(c, me.side, me.card, t, 3, |d| {
                            d.races.intersects(Races::MECH)
                                && d.kw.has(Kw::MAGNETIC)
                                && d.tier <= tier
                        });
                    }
                }),
                battlecry_target: TargetSpec::FriendlyRace(Races::MECH),
                discover_pick: Some(|c, side, src, item| {
                    let host = take_transform_target(c, side, src);
                    if let Some(h) = host
                        && c.on_board(h)
                        && let Item::Minion(m) = item
                    {
                        crate::recruit::magnetize_onto(c, side, h, m);
                        return None;
                    }
                    if let Item::Minion(m) = &item
                        && !c.combat
                    {
                        c.g.pool.return_minion(m);
                    }
                    None
                }),
                ..E
            },
        ),
        // Divine Sparkbot: Taunt, Divine Shield. Deathrattle: Get 1 (2) Sanctify(s).
        (
            "BG33_809",
            Script {
                deathrattle: Some(|c, me| give_n(c, me.side, "BG33_817", me.g() as usize)),
                ..E
            },
        ),
        // Scrap Scraper: Deathrattle: Get 1 (2) random Magnetic Mech(s).
        (
            "BG26_148",
            Script {
                deathrattle: Some(|c, me| {
                    let tier = c.tier(me.side);
                    for _ in 0..me.g() {
                        if let Some(card) = c.random_minion(|d| {
                            d.races.intersects(Races::MECH)
                                && d.kw.has(Kw::MAGNETIC)
                                && d.tier <= tier
                        }) {
                            c.give_card(me.side, card);
                        }
                    }
                }),
                ..E
            },
        ),
        // Junk Jouster: After you Magnetize a minion, give your minions +5/+5 (+10/+10).
        (
            "BG34_175",
            Script {
                on_event: Some(|c, me, e| {
                    if matches!(e, Event::Magnetized { side, .. } if *side == me.side) {
                        let v = 5 * me.g();
                        for t in c.friendly(me.side) {
                            c.buff(t, v, v);
                        }
                    }
                }),
                listens: ev::MAGNETIZED,
                ..E
            },
        ),
        // Bot Launcher (BG37_180): Divine Shield. Mission: Once 5 friendly minions lose Divine
        // Shield, get two (four) random Magnetic Mechs. (5 left!)
        (
            "BG37_180",
            Script {
                on_event: Some(|c, me, e| {
                    if matches!(e, Event::ShieldLost { side, .. } if *side == me.side)
                        && c.advance_mission(me.side, me.eid, 1)
                    {
                        let tier = c.tier(me.side);
                        for _ in 0..(2 * me.g()) {
                            if let Some(card) = c.random_minion(|d| {
                                d.races.intersects(Races::MECH)
                                    && d.kw.has(Kw::MAGNETIC)
                                    && d.tier <= tier
                            }) {
                                c.give_card(me.side, card);
                            }
                        }
                    }
                }),
                listens: ev::SHIELD_LOST,
                shown: Some(|_, sh| {
                    let left = (5 - sh.minion.map_or(0, |m| m.mission_progress)).max(0);
                    vec![5, left]
                }),
                ..E
            },
        ),
        // Prototype Builder (BG37_018): Once you have space each combat, summon a (Golden)
        // Ancestral Automaton. Give it this minion's Bonus Keywords.
        (
            "BG37_018",
            Script {
                start_of_combat: Some(|c, me| {
                    let src_kw = c.minion(me.eid).map_or(Kw::NONE, |m| m.kw);
                    let card = if me.golden {
                        db().golden_of(cid("BG_TTN_401"))
                    } else {
                        cid("BG_TTN_401")
                    };
                    let mut m = c.new_minion(me.side, card);
                    for k in Kw::BONUS {
                        if src_kw.has(k) {
                            m.give(k);
                        }
                    }
                    c.when_space(me.side, crate::engine::SpaceReq::Minion(m));
                }),
                ..E
            },
        ),
        // Hammer Hero (BG37_019): After a friendly minion loses Divine Shield, give your minions
        // +1/+1 (+2/+2). After you Magnetize, improve this.
        (
            "BG37_019",
            Script {
                on_event: Some(|c, me, e| match e {
                    Event::ShieldLost { side, .. } if *side == me.side => {
                        let k = me
                            .g()
                            .saturating_add(c.minion(me.eid).map_or(0, |m| m.counter));
                        for t in c.friendly(me.side) {
                            c.buff(t, k, k);
                        }
                    }
                    Event::Magnetized { side, .. } if *side == me.side => {
                        c.counter_perm(me.side, me.eid, me.g());
                    }
                    _ => {}
                }),
                listens: ev::SHIELD_LOST | ev::MAGNETIZED,
                flags: flag::IMPROVES,
                shown: Some(|_, sh| {
                    let k = sh.g().saturating_add(sh.counter());
                    vec![k, k]
                }),
                ..E
            },
        ),
        // Defense Mechanism (BG37_182): Taunt. Whenever this is attacked, give 1 (2) different
        // friendly minion(s) Divine Shield.
        (
            "BG37_182",
            Script {
                on_event: Some(|c, me, e| {
                    if let Event::Attacks { defender, .. } = e
                        && *defender == me.eid
                    {
                        let mut cands = c.friendly_where(me.side, |m| {
                            m.eid != me.eid && !m.has(Kw::DIVINE_SHIELD)
                        });
                        c.g.rng.shuffle(&mut cands);
                        for t in cands.into_iter().take(me.g() as usize) {
                            c.give_kw(t, Kw::DIVINE_SHIELD);
                        }
                    }
                }),
                listens: ev::ATTACKS,
                ..E
            },
        ),
        // Surging Sanctifier (BG37_173): Divine Shield. After you cast a spell on this, cast
        // Sanctify (twice).
        (
            "BG37_173",
            Script {
                on_event: Some(|c, me, e| {
                    if let Event::SpellCast { side, target, .. } = e
                        && *side == me.side
                        && *target == me.eid
                    {
                        for _ in 0..me.g() {
                            c.you_cast(me.side, cid("BG33_817"), 0, 0, 0);
                        }
                    }
                }),
                listens: ev::SPELL_CAST,
                ..E
            },
        ),
        // Light Generator (BG37_178): After a friendly minion loses Divine Shield, your Tavern
        // spells give an extra +2 (+4) Attack this game.
        (
            "BG37_178",
            Script {
                on_event: Some(|c, me, e| {
                    if matches!(e, Event::ShieldLost { side, .. } if *side == me.side)
                        && let Some(p) = c.player(me.side)
                    {
                        p.stats.spell_atk = p.stats.spell_atk.saturating_add(2 * me.g());
                    }
                }),
                listens: ev::SHIELD_LOST,
                ..E
            },
        ),
    ]
}
