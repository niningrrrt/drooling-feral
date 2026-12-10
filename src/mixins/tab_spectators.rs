fn tab_without_spectator_style(
    value: Option<(Vec<horizon_client::tab_list::TabPlayer>, bool, Vec<u128>)>,
) -> Option<(Vec<horizon_client::tab_list::TabPlayer>, bool, Vec<u128>)> {
    // Mixin del CLIENT, sul valore che `remote_tab_players` restituisce: la lista del TAB appena
    // preparata. Il gioco scrive gli spettatori in corsivo, semitrasparenti e in fondo alla lista
    // guardando solo `game_mode`: nella copia che serve al TAB lo mettiamo a "sopravvivenza", cosi'
    // tutti si vedono uguali. Il gioco vero (la modalita' di ognuno) non cambia.
    let mut value = value;
    if let Some((players, _, _)) = value.as_mut() {
        for player in players.iter_mut() {
            if player.game_mode == horizon_client::tab_list::SPECTATOR {
                player.game_mode = 0;
            }
        }
    }
    value
}
