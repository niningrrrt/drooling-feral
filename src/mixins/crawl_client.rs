fn crawl_pose_client(game: &mut Game<'_>) {
    // Mixin del CLIENT, all'inizio di `seat_own_stands`: il gioco la chiama a ogni tick SUBITO DOPO
    // aver mosso il giocatore di questo PC e avergli scelto la posa con la sua regola vanilla.
    // Se tieni V la cambiamo in "swimming", cioe' a gattoni: al tick dopo il gioco ti muove gia' con
    // la posa nuova (velocita' del crawl, passi nei buchi alti un blocco).
    if !::mod_dfh_drooling_feral::crawl_wanted_here() || game.riding.is_some() || game.sleeping.is_some() {
        return;
    }
    let Some(player) = game.player.as_mut() else {
        return;
    };
    // Non da morto, in volo, in acqua, con l'elitra o il tridente Riptide.
    let busy = player.health.dead_or_dying()
        || player.sleeping
        || player.swimming
        || player.fall_flying
        || player.flying
        || player.spectator
        || player.auto_spin_attack_ticks > 0
        || player.fluids.was_touching_water;
    if busy {
        return;
    }
    if player.set_pose(crate::pose::Pose::Swimming).is_ok() {
        // Il gioco ha appena avvicinato la telecamera all'altezza degli occhi "in piedi"
        // (eye = prima + (altezza - prima) * 0,5): rifacciamo lo stesso passo verso gli occhi
        // "a gattoni", cosi' la telecamera scende morbida come quando entri in un buco.
        game.eye = game.previous_eye + (player.dimensions.eye_height - game.previous_eye) * 0.5;
    }
}
