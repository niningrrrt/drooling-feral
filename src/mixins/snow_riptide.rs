fn snow_riptide(game: &mut Game<'_>) -> ::core::ops::ControlFlow<bool> {
    // Mixin (client E server), all'inizio di `in_water_or_rain`: la domanda "il tridente Riptide si
    // puo' usare qui?". Il gioco dice si' con acqua o pioggia; noi aggiungiamo la NEVE: sta piovendo,
    // il cielo e' scoperto sopra i piedi o la testa, e il bioma li' fa nevicare (`precipitation` = Some(true)).
    // Se nevica rispondiamo subito `true`; altrimenti lasciamo decidere al gioco (acqua e pioggia come prima).
    let Some(p) = &game.player else {
        return ::core::ops::ControlFlow::Continue(());
    };
    let (x, z) = (p.position.x.floor() as i32, p.position.z.floor() as i32);
    let feet = p.position.y.floor() as i32;
    let head = p.bounds().max_position().y.floor() as i32;
    if game.weather_levels(1.0).0 <= 0.2 {
        return ::core::ops::ControlFlow::Continue(());
    }
    for y in [feet, head] {
        if game.world.light(x, y, z) >> 4 == 15
            && game.rain_height(x, z) <= y
            && game.precipitation(x, y, z) == Some(true)
        {
            return ::core::ops::ControlFlow::Break(true);
        }
    }
    ::core::ops::ControlFlow::Continue(())
}
