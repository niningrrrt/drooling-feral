fn disc_song_server(game: &mut Game<'_>) {
    // Mixin del SERVER, all'inizio di `lan_flush_effects` (manda ai giocatori i suoni e gli eventi del
    // tick). Un jukebox che inizia una canzone diventa l'evento 1010 col NUMERO della canzone nel
    // registro `jukebox_song` che il server ha mandato ai giocatori. Le canzoni delle mod native in
    // quel registro non ci sono: il gioco manderebbe 0 = "C418 - 11". Le nostre le togliamo dalla
    // lista e le mandiamo noi con un numero speciale, che il mixin `disc_client` riconosce.
    let Some(lan) = game.lan.as_mut() else {
        return;
    };
    game.lan_songs.retain(|(pos, song)| {
        let Some(id) = song.as_deref().and_then(::mod_dfh_drooling_feral::disc_song_id) else {
            return true;
        };
        lan.hub.level_event(1010, *pos, id, None);
        false
    });
}
