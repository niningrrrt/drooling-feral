fn disc_song_client(game: &mut Game<'_>, pos: [i32; 3], data: i32) -> ::core::ops::ControlFlow<()> {
    // Mixin del CLIENT, all'inizio di `jukebox_song_event`: il server dice "il jukebox in `pos` suona
    // la canzone numero `data`". Se e' un numero speciale della Drooling Feral (vedi `disc_server`)
    // la suoniamo noi, come fa il gioco in `start_song`: suono, scritta "Ora in riproduzione", volume.
    let Some((sound, name)) = ::mod_dfh_drooling_feral::disc_song_sound(data) else {
        return ::core::ops::ControlFlow::Continue(());
    };
    game.stop_sound(pos);
    let id = game.audio.play_jukebox_song(sound, pos);
    game.jukebox_sounds.insert((pos[0], pos[1], pos[2]), id);
    let message = horizon_client::text::Text::translate(
        "record.nowPlaying",
        &[horizon_client::text::Text::translate(name, &[])],
    );
    game.say_system_now(&message);
    game.titles.set_overlay(message, true);
    game.update_song_volumes();
    game.notify_record_playing(pos, true);
    ::core::ops::ControlFlow::Break(())
}
