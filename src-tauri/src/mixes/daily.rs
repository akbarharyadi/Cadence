//! Daily mixes: built from local listening pools, named and ordered by the AI DJ when ready.

use crate::ctx::Ctx;

/// Today's mixes: made once a day (or when `refresh` is set) and kept in ai-mixes.json.
pub fn ai_mixes(ctx: &Ctx, refresh: bool) -> Result<Vec<crate::ai::AiMix>, String> {
    let state = &ctx.state;
    let file = state.data_dir.join("ai-mixes.json");
    let cache: crate::ai::DailyCache = crate::state::read_json(&file);
    let today = crate::ai::today();
    // Made once a day: today's mixes are reused unless asked for new ones.
    if !refresh && cache.day == today && !cache.mixes.is_empty() {
        let mut mixes = cache.mixes;
        crate::ai::distinct_titles(&mut mixes);
        return Ok(mixes);
    }
    let input = crate::api::dj_library(state);
    // Songs from the last week's mixes go to the back of the line.
    let recent: Vec<(u64, Vec<String>)> = cache.recent.into_iter().filter(|(d, _)| d + 7 > today).collect();
    let clusters: Vec<(String, Vec<String>)> = crate::api::with_sonic(state, |items, _| crate::sonic::mixes(items))
        .into_iter()
        .map(|m| (m.name, m.track_ids))
        .collect();
    let now = crate::history::now();
    let utc_hour = ((now / 3600) % 24) as i64;
    let mut utc_offset = (crate::ai::local_hour() as i64 - utc_hour).rem_euclid(24);
    if utc_offset > 12 {
        utc_offset -= 24;
    }
    let pools = {
        let history = state.history.lock();
        crate::lanes::pools(crate::lanes::Input {
            tracks: input.candidates,
            events: &history.events,
            now,
            utc_offset,
            clusters,
            recent: recent.iter().flat_map(|(_, ids)| ids.iter().cloned()).collect(),
            seed: now,
            day: today,
        })
    };
    if pools.is_empty() {
        return Err("The library is too small for mixes yet.".into());
    }
    // "New mixes": tell the DJ what it made last time so it doesn't make the same again.
    let avoid = if refresh && cache.day == today { cache.mixes } else { Vec::new() };
    let try_ai = crate::ai::ready(&input.settings) && (refresh || cache.day != today || cache.error.is_empty());
    let (mixes, ai_err) = if try_ai {
        match crate::ai::daily_mixes(&input.settings, &input.taste, &pools, &input.history, &avoid) {
            Ok(mixes) => (mixes, String::new()),
            Err(e) => {
                log::warn!("daily mixes fell back to local pools: {e}");
                (crate::ai::local_daily_mixes(&pools), e)
            }
        }
    } else {
        let err = if cache.day == today { cache.error } else { String::new() };
        (crate::ai::local_daily_mixes(&pools), err)
    };
    if mixes.is_empty() {
        return Err("The library is too small for mixes yet.".into());
    }
    let mut recent = recent;
    recent.push((today, mixes.iter().flat_map(|m| m.track_ids.iter().cloned()).collect()));
    crate::state::write_json(&file, &crate::ai::DailyCache { day: today, mixes: mixes.clone(), recent, error: ai_err });
    Ok(mixes)
}
