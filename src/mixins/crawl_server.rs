fn crawl_pose_server(game: &mut Game<'_>) {
    // Mixin del SERVER, all'inizio di `block_extinguish_player`: il gioco la chiama solo nel tick di
    // un giocatore collegato (anche in giocatore singolo), SUBITO DOPO aver scelto la sua posa.
    // In quel momento `game.player` e' il corpo di quel giocatore e `lan_acting_uuid` il suo uuid.
    // Se tiene V lo mettiamo a gattoni: e' questa la posa che il server manda agli altri giocatori
    // e con cui controlla le collisioni.
    let (Some(uuid), Some(conn)) = (game.lan_acting_uuid, game.lan_acting) else {
        return;
    };
    if !::mod_dfh_drooling_feral::crawl_wanted(uuid) {
        return;
    }
    // CONCETTO RUST - `is_some_and`: "c'e' l'ospite E la condizione e' vera".
    let busy_guest = game.lan.as_ref().is_some_and(|lan| {
        lan.hub.guest(conn).is_some_and(|guest| {
            guest.sleeping
                || guest.fall_flying
                || guest.dead
                || guest.vehicle.is_some()
                || guest.abilities.flying
                || guest.spectator()
        })
    });
    if busy_guest {
        return;
    }
    let Some(player) = game.player.as_mut() else {
        return;
    };
    let busy = player.sleeping
        || player.swimming
        || player.fall_flying
        || player.flying
        || player.spectator
        || player.auto_spin_attack_ticks > 0
        || player.fluids.was_touching_water;
    if !busy {
        let _ = player.set_pose(crate::pose::Pose::Swimming);
    }
}
