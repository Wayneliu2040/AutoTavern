//! Quilboar (phase 1).

use super::*;

const BARRAGE: &str = "BG34_689"; // Blood Gem Barrage

fn gems_on_all(c: &mut Ctx, side: Side, n: i32, f: impl Fn(&Minion) -> bool) {
    for t in c.friendly_where(side, f) {
        gems_on(c, side, t, n);
    }
}

pub fn scripts() -> Vec<(&'static str, Script)> {
    vec![
        // Gem Rat: end of turn, get 1 (2) Gem Days.
        (
            "BG31_326",
            Script {
                end_of_turn: Some(|c, me| give_n(c, me.side, quilboar::GEM_DAY, me.g() as usize)),
                ..E
            },
        ),
        // Briarback Drummer: Battlecry: get 1 (2) Blood Gem Barrages.
        (
            "BG34_683",
            Script {
                battlecry: Some(|c, me, _| give_n(c, me.side, BARRAGE, me.g() as usize)),
                ..E
            },
        ),
        // Razorfen Flapper: Battlecry and Deathrattle: get 1 (2) Blood Gem Barrages.
        (
            "BG34_682",
            Script {
                battlecry: Some(|c, me, _| give_n(c, me.side, BARRAGE, me.g() as usize)),
                deathrattle: Some(|c, me| give_n(c, me.side, BARRAGE, me.g() as usize)),
                ..E
            },
        ),
        // (Blood Gem Barrage itself is in spells.rs.)
        // Trench Fighter: end of turn, get 1 (2) Gem Confiscations.
        (
            "BG34_684",
            Script {
                end_of_turn: Some(|c, me| give_n(c, me.side, "BG28_698", me.g() as usize)),
                ..E
            },
        ),
        // Sly Infiltrator: Choose One - gain 2 (4) free Refreshes; or get 3 (6) Blood Gems.
        (
            "BG36_330",
            Script {
                choose_one: true,
                battlecry: Some(|c, me, _| {
                    if me.opt_a()
                        && let Some(p) = c.player(me.side)
                    {
                        p.free_refreshes += 2 * me.g();
                    }
                    if me.opt_b() {
                        give_n(c, me.side, BLOOD_GEM, 3 * me.g() as usize);
                    }
                }),
                ..E
            },
        ),
        // Bramble Tunneler: Rally: get 1 (2) random Choose One cards.
        (
            "BG36_331",
            Script {
                rally: Some(|c, me, _| {
                    let cands = choose_one_cards(c, me.side);
                    for _ in 0..me.g() {
                        if let Some(&card) = c.g.rng.pick(&cands) {
                            let mut item = choose_one_item(c, me.side, card);
                            // A generated minion holds one pool copy when one is left.
                            if let Item::Minion(m) = &mut item {
                                c.take_pool_copy(m);
                            }
                            c.add_to_hand(me.side, item);
                        }
                    }
                }),
                ..E
            },
        ),
        // Snare Trapper: Choose One - get 1 (2) random Quilboar; or +1 (+2) maximum Gold.
        (
            "BG36_332",
            Script {
                choose_one: true,
                battlecry: Some(|c, me, _| {
                    if me.opt_a() {
                        let tier = c.tier(me.side);
                        for _ in 0..me.g() {
                            if let Some(q) = c.random_minion(|d| {
                                d.races.intersects(Races::QUILBOAR) && d.tier <= tier
                            }) {
                                c.give_card(me.side, q);
                            }
                        }
                    }
                    if me.opt_b() {
                        c.add_max_gold(me.side, me.g());
                    }
                }),
                ..E
            },
        ),
        // Turbo Hogrider: after you play a Choose One card, play 2 (4) Blood Gems on all your
        // Quilboar (36.6.3: itself included).
        (
            "BG31_323",
            Script {
                on_event: Some(|c, me, e| {
                    let Event::CardPlayed { side, card, eid } = e else {
                        return;
                    };
                    if *side != me.side
                        || *eid == me.eid
                        || !db().get(*card).mech.has(Mech::CHOOSE_ONE)
                    {
                        return;
                    }
                    gems_on_all(c, me.side, 2 * me.g(), |m| m.is(Races::QUILBOAR));
                }),
                listens: ev::CARD_PLAYED,
                ..E
            },
        ),
        // Veteran Brigand: Choose One - play 3 (6) Blood Gems on all your minions; or cast Blood
        // Gem Barrage 3 (6) times.
        (
            "BG36_341",
            Script {
                choose_one: true,
                battlecry: Some(|c, me, _| {
                    if me.opt_a() {
                        gems_on_all(c, me.side, 3 * me.g(), |_| true);
                    }
                    if me.opt_b() {
                        for _ in 0..3 * me.g() {
                            c.you_cast(me.side, cid(BARRAGE), 0, 0, 0);
                        }
                    }
                }),
                ..E
            },
        ),
        // Victorious Geomant: Activate (2): get 6 (12) Blood Gems; cast the ones that don't fit
        // on your left-most minion.
        (
            "BG36_370",
            Script {
                activate: Some((2, TargetSpec::None, |c, me, _| {
                    // The Gems that don't fit are cast by the effect, not by you: the client counts
                    // none of them as your spells - no
                    // "after you cast", no spell count, no Hot-Air Surveyor ("played from your
                    // hand"). Balinda's "your spells that target friendly minions cast twice" still
                    // does: a golden Balinda cast one three times.
                    for _ in 0..6 * me.g() {
                        if c.give_card(me.side, cid(BLOOD_GEM)).is_none()
                            && let Some(t) = c.leftmost(me.side)
                        {
                            for _ in 0..c.balinda_times(me.side, t) {
                                c.cast_spell(me.side, cid(BLOOD_GEM), 0, t, 0);
                            }
                        }
                    }
                })),
                ..E
            },
        ),
        // ------------------------------------------------------------------ 37.2.2 Quilboar (Phase 1C-4)
        // Moon-Bacon Jazzer (BG26_159): Battlecry: Your Blood Gems give an extra +1 (+2) Health
        // this game.
        (
            "BG26_159",
            Script {
                battlecry: Some(|c, me, _| gem_bonus(c, me.side, 0, me.g())),
                ..E
            },
        ),
        // Prickly Piper (BG26_160): Deathrattle: Your Blood Gems give an extra +1 (+2) Attack
        // this game.
        (
            "BG26_160",
            Script {
                deathrattle: Some(|c, me| gem_bonus(c, me.side, me.g(), 0)),
                ..E
            },
        ),
        // Three Lil' Quilboar (BG26_867): Deathrattle: This plays 3 (6) Blood Gems on all your
        // Quilboar.
        (
            "BG26_867",
            Script {
                deathrattle: Some(|c, me| {
                    gems_on_all(c, me.side, 3 * me.g(), |m| m.is(Races::QUILBOAR));
                }),
                ..E
            },
        ),
        // Bloodsnout Warlord (BG33_884): Whenever a friendly Rally minion attacks, this plays
        // 3 (6) Blood Gems on all your minions.
        (
            "BG33_884",
            Script {
                on_event: Some(|c, me, e| {
                    if let Event::Attacks { side, attacker, .. } = e
                        && *side == me.side
                        && c.minion(*attacker)
                            .is_some_and(|m| crate::script::minion_has(m, crate::script::Hook::Rally))
                    {
                        gems_on_all(c, me.side, 3 * me.g(), |_| true);
                    }
                }),
                listens: ev::ATTACKS,
                ..E
            },
        ),
        // Earthsong Shaman (BG35_431): Windfury. At the end of your turn, this plays 1 (2) Blood
        // Gem(s) on your other minions. Repeat for each Bonus Keyword this has.
        (
            "BG35_431",
            Script {
                end_of_turn: Some(|c, me| {
                    let bk = c.minion(me.eid).map_or(0, |m| {
                        Kw::BONUS.iter().filter(|k| m.has(**k)).count() as i32
                    });
                    gems_on_all(c, me.side, me.g() * (1 + bk), |m| m.eid != me.eid);
                }),
                ..E
            },
        ),
        // Bristleback Bully (BG35_432): Taunt. Deathrattle: Get 1 (2) Blood Gem(s) that also give
        // a Quilboar Taunt.
        (
            "BG35_432",
            Script {
                deathrattle: Some(|c, me| give_n(c, me.side, "BG20_GEM_Taunt", me.g() as usize)),
                ..E
            },
        ),
        // Redtusk Thornraiser (BG35_433): At the end of your turn, get 1 (2) Blood Gem(s) that
        // also give a Quilboar Reborn.
        (
            "BG35_433",
            Script {
                end_of_turn: Some(|c, me| give_n(c, me.side, "BG20_GEM_Reborn", me.g() as usize)),
                ..E
            },
        ),
        // Voidtouched Geopriestess (BG37_034): Whenever a friendly minion gains a Bonus Keyword,
        // this plays 2 (4) Blood Gems on your other minions.
        (
            "BG37_034",
            Script {
                on_event: Some(|c, me, e| {
                    if let Event::KeywordGained { side, count, .. } = e
                        && *side == me.side
                        && *count > 0
                    {
                        let n = 2i32.saturating_mul(me.g()).saturating_mul(*count as i32);
                        gems_on_all(c, me.side, n, |m| m.eid != me.eid);
                    }
                }),
                listens: ev::KEYWORD_GAINED,
                ..E
            },
        ),
        // Dauntless Adventurer (BG37_035): Activate (1): This plays 2 (4) Blood Gems on another
        // minion. (Improved by each different Bonus Keyword in your warband!)
        (
            "BG37_035",
            Script {
                activate: Some((1, TargetSpec::AnyOther, |c, me, t| {
                    if t == 0 {
                        return;
                    }
                    let n = 2 * me.g() * (1 + distinct_bonus_keywords(c, me.side));
                    gems_on(c, me.side, t, n);
                })),
                shown: Some(|c, sh| {
                    let n = 2 * sh.g() * (1 + distinct_bonus_keywords(c, sh.side));
                    vec![1, n]
                }),
                ..E
            },
        ),
        // Tenacious Thorn-witch (BG37_037): Mission: Once 8 spells are cast on this, your Blood
        // Gems give an extra +2/+2 (+4/+4) this game. (8 left!)
        (
            "BG37_037",
            Script {
                on_event: Some(|c, me, e| {
                    if aimed_at_me(c, me, e) && c.advance_mission(me.side, me.eid, 1) {
                        gem_bonus(c, me.side, 2 * me.g(), 2 * me.g());
                    }
                }),
                listens: ev::SPELL_CAST,
                shown: Some(|_, sh| {
                    let left = (8 - sh.minion.map_or(0, |m| m.mission_progress)).max(0);
                    vec![8, 2 * sh.g(), 2 * sh.g(), left]
                }),
                ..E
            },
        ),
        // Brutal Bristlethorn (BG37_038): After you spend 5 Gold, gain 1 (2) random Bonus
        // Keyword(s) until next turn. (5 left!)
        (
            "BG37_038",
            Script {
                on_event: Some(|c, me, e| {
                    gold_counter(c, me, e, 5, |c, me| {
                        for _ in 0..me.g() {
                            let Some(m) = c.minion(me.eid) else { return };
                            let missing: Vec<Kw> =
                                Kw::BONUS.iter().copied().filter(|k| !m.has(*k)).collect();
                            if let Some(&k) = c.g.rng.pick(&missing) {
                                c.give_kw_temp(me.eid, k);
                            }
                        }
                    })
                }),
                listens: ev::GOLD_SPENT,
                shown: Some(|_, sh| vec![5, (5 - sh.counter()).max(0)]),
                ..E
            },
        ),
    ]
}
