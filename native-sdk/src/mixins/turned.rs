// The game draws what is named Dinnerbone upside down. While a frame is drawn, so is what Seija
// turned over; nothing else runs in between, and each has its own name again before it returns.
fn turned(game: &mut crate::game::Game<'_>) -> ::core::ops::ControlFlow<Result<bool>> {
    let ids = ::mod_thkaguyamod_native::seija::seen();
    if ids.is_empty() || !::mod_thkaguyamod_native::seija::start_drawing() {
        return ::core::ops::ControlFlow::Continue(());
    }
    let turned: Vec<usize> = game
        .mobs
        .iter()
        .enumerate()
        .filter(|(_, m)| ids.contains(&m.id))
        .map(|(i, _)| i)
        .collect();
    let mut names = Vec::with_capacity(turned.len());
    for &i in &turned {
        names.push(game.mobs.update(i, |m| m.custom_name.replace("Dinnerbone".into())));
    }
    let own = u32::try_from(game.own_entity_id()).is_ok_and(|id| ids.contains(&id));
    let mut own_name = None;
    if own && let Some(m) = game.player_model.as_mut() {
        own_name = m.custom_name.replace("Dinnerbone".into());
    }
    let drawn = game.render_frame();
    for (&i, name) in turned.iter().zip(names) {
        game.mobs.update(i, |m| m.custom_name = name);
    }
    if own && let Some(m) = game.player_model.as_mut() {
        m.custom_name = own_name;
    }
    ::mod_thkaguyamod_native::seija::stop_drawing();
    ::core::ops::ControlFlow::Break(drawn)
}
