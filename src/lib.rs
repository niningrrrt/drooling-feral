//! Drooling Feral Mod - DFH Productions.
//!
//! Una mod "tutto in uno" con quattro piccole cose, e niente di piu':
//! - **Zoom** (tasto C): zoom fluido, regolabile con la rotella del mouse.
//! - **Crawl** (tasto V, da tenere premuto): ti mette davvero a gattoni, come le mod Java
//!   (mixin nativi in `src/mixins/`, niente blocchi finti).
//! - **BlockViewer**: in alto al centro, il nome del blocco che guardi e la mod da cui viene.
//! - **Corpse**: quando muori, una cassa con le tue cose dove sei morto e, in chat (solo a te),
//!   le coordinate in rosso con la dimensione.
//!
//! Ogni meccanica sta nel suo file (`mod crawl;` dice a Rust: "c'e' un file src/crawl.rs").
//! Qui sotto c'e' solo il "centralino": il gioco chiama i metodi di `Hooks` e noi li giriamo
//! al file giusto.

mod blockviewer;
mod corpse;
mod crawl;
mod deepsea;
mod deepsea_client;
mod gametests;
mod hudlayout;
mod shockwave;
mod shockwave_fx;
mod trader;
mod zoom;

use mod_api::*;

/// Per i mixin (il codice che il launcher inserisce DENTRO le funzioni del gioco, vedi
/// `horizon-mod.toml`): lo chiamano come `mod_dfh_drooling_feral::crawl_wanted_here()`.
/// Client: il giocatore di questo PC tiene premuto V?
pub fn crawl_wanted_here() -> bool {
    crawl::wanted_here()
}

/// Server: il giocatore con questo uuid tiene premuto V?
pub fn crawl_wanted(uuid: u128) -> bool {
    crawl::wanted(uuid)
}

/// Per i mixin dei dischi (`disc_server`): il numero speciale con cui il server annuncia una nostra
/// canzone, o None se la canzone non e' nostra.
pub fn disc_song_id(song: &str) -> Option<i32> {
    trader::song_id(song)
}

/// Per il mixin `disc_client`: dal numero speciale al suono e al nome della canzone.
pub fn disc_song_sound(id: i32) -> Option<(&'static str, &'static str)> {
    trader::song_sound(id)
}

/// L'id della mod, lo stesso di `horizon-mod.toml`: serve per leggere i nostri tasti.
pub(crate) const MOD_ID: &str = "dfh_drooling_feral";

/// La mod. Non ha campi: lo stato che serve (chi sta strisciando, ecc.) sta nei singoli file.
#[derive(Default)]
struct DroolingFeral;

#[mod_api::horizon_mod]
impl Hooks for DroolingFeral {
    /// All'avvio: registriamo i due tasti (si possono cambiare in Opzioni > Controlli)
    /// e il "messaggio" che il client manda al server quando tieni premuto V.
    fn register(&self, r: &mut dyn Registrar, cx: &RegistrationContext) {
        // Il gioco e' partito in modalita' test (`--game-tests`)? Solo allora registriamo le prove.
        gametests::set_enabled(cx.game_tests_enabled());
        // CONCETTO RUST - "builder": `KeyRegistration::new(...)` crea il tasto e ogni
        // `.label(...)`, `.context(...)` restituisce lo stesso oggetto modificato, cosi' si
        // possono mettere in fila.
        r.register_key_mapping(
            KeyRegistration::new("zoom", "key.keyboard.c")
                .label("key.dfh_drooling_feral.zoom")
                .context(KeyConflictContext::InGame),
        );
        r.register_key_mapping(
            KeyRegistration::new("crawl", "key.keyboard.v")
                .label("key.dfh_drooling_feral.crawl")
                .context(KeyConflictContext::InGame),
        );
        crawl::register_payload(r);
        shockwave::register(r);
        deepsea::register(r);
        trader::register(r);
    }

    // ------------------------------------------------------------------ ZOOM (client)

    /// Il gioco ci chiede a ogni fotogramma se vogliamo zoomare (tutto in src/zoom.rs).
    /// Il cannocchiale vero, se lo usi, ha la precedenza.
    fn zoom(&self, host: &dyn ClientHost, _event: &mut ZoomEvent) -> Option<Zoom> {
        // CONCETTO RUST - `Option`: `Some(valore)` = "si', ecco lo zoom", `None` = "nessuno zoom".
        zoom::zoom(host)
    }

    /// La rotella del mouse: mentre tieni C cambia lo zoom invece dell'oggetto in mano.
    fn mouse_scrolling(&self, host: &mut dyn ClientHost, event: &mut MouseScrollingEvent) -> Flow {
        zoom::scroll(host, event)
    }

    // ------------------------------------------------------------------ CRAWL

    /// Client, 20 volte al secondo: si segna se tieni premuto V e lo dice al server.
    fn client_tick_post(&self, host: &mut dyn ClientHost, _event: &mut ClientTickPostEvent) {
        crawl::client_tick(host);
    }

    /// Server, a fine di ogni tick: toglie le barriere rimaste dalla versione 0.1 (se ce ne sono).
    fn server_tick(&self, host: &mut dyn ServerHost, event: &mut ServerTickEvent<'_>) {
        // CONCETTO RUST - `matches!`: vero se il valore ha quella "forma" (qui: fine del tick).
        if matches!(event.phase, ServerTickPhase::ServerTickEnd { .. }) {
            crawl::server_tick(host);
            shockwave::server_tick(host);
            deepsea::server_tick(host);
            trader::server_tick(host);
        }
    }

    fn player_logged_in(&self, host: &mut dyn ServerHost, event: &mut PlayerLoggedInEvent<'_>) {
        // La versione 0.1 strisciava con delle barriere: se ne sono rimaste nel mondo, via.
        crawl::clean_old_barriers(host, event.player);
    }

    fn player_logged_out(&self, _host: &mut dyn ServerHost, event: &mut PlayerLoggedOutEvent<'_>) {
        crawl::stop(event.player);
    }

    fn server_stopping(&self, host: &mut dyn ServerHost, _event: &mut ServerStoppingEvent) {
        crawl::stop_all(host);
    }

    // ------------------------------------------------------------------ TEXTURE E LOGO DFH

    /// Le mod Horizon non possono cambiare da sole i file di Minecraft: le texture ricolorate e i
    /// loghi DFH stanno in un resource pack dentro la mod (assets/dfh_drooling_feral/resourcepacks/
    /// drooling_feral). Qui lo aggiungiamo alla lista dei pack, sempre attivo e nascosto: nessuno
    /// deve attivarlo a mano.
    fn add_pack_finders(&self, _host: HostSide, event: &mut AddPackFindersEvent<'_>) {
        if event.packs.pack_type() != PackType::ClientResources {
            return;
        }
        let place = format!("{MOD_ID}:assets/{MOD_ID}/resourcepacks/drooling_feral");
        let Ok(location) = Identifier::parse(&place) else { return };
        let mut pack = PackRegistration::new(location, PackType::ClientResources, Text::literal("Drooling Feral"));
        pack.always_active = true;
        pack.hidden = true;
        pack.position = PackPosition::Top;
        let _ = event.packs.add_pack_finders(pack);
    }

    // ------------------------------------------------------------------ BLOCKVIEWER (client)

    /// Dopo l'HUD (non con F1): disegniamo il riquadro in alto al centro.
    fn render_gui_post(&self, host: &dyn ClientHost, event: &mut RenderGuiPostEvent<'_>) {
        blockviewer::draw(host, &mut *event.draw);
    }

    /// Una barra di un boss sta per essere disegnata: il BlockViewer si sposta sotto.
    fn customize_boss_event_progress(
        &self,
        _host: &dyn ClientHost,
        event: &mut CustomizeBossEventProgressEvent<'_>,
    ) -> Flow {
        blockviewer::note_boss_bar(event);
        Flow::Continue
    }

    // ------------------------------------------------------------------ GAME TEST

    /// Le prove automatiche nel mondo vero (`/test runall`), solo se il gioco e' partito con
    /// `--game-tests`: nei mondi normali non compaiono.
    fn register_game_tests(&self, _host: &dyn Host, event: &mut RegisterGameTestsEvent<'_>) {
        gametests::register(event);
    }

    // ------------------------------------------------------------------ CORPSE (server)

    /// Un giocatore e' morto: messaggio rosso solo a lui (e smette di strisciare).
    fn player_died(&self, host: &mut dyn ServerHost, event: &mut PlayerDiedEvent<'_>) {
        crawl::stop(event.player);
        corpse::tell_death_position(host, event.player);
    }

    /// Le cose che il giocatore morto sta per far cadere: le mettiamo in una cassa.
    fn living_drops(&self, host: &mut dyn ServerHost, event: &mut LivingDropsEvent<'_>) -> Flow {
        corpse::drops_into_chest(host, event);
        Flow::Continue
    }

    // ------------------------------------------------------------------ DEEPSEA CHEST (src/deepsea.rs)

    /// Tasto destro su un blocco: la Deepsea Chest la apre solo il proprietario (o chi ha la chiave).
    fn right_click_block(&self, host: HostSide, event: &mut RightClickBlockEvent<'_>) -> Flow {
        deepsea::right_click(host, event)
    }

    /// Qualcuno inizia a picchiare un blocco: Mining Fatigue VII a chi prova a rompere una Deepsea non sua.
    fn left_click_block(&self, host: &mut dyn ServerHost, event: &mut LeftClickBlockEvent) -> Flow {
        deepsea::left_click(host, event);
        Flow::Continue
    }

    /// Velocita' di rottura: 0 su una Deepsea Chest non tua.
    fn player_break_speed(&self, host: HostSide, event: &mut PlayerBreakSpeedEvent) -> Flow {
        deepsea::break_speed(host, event)
    }

    fn break_block(&self, host: &mut dyn ServerHost, event: &mut BreakBlockEvent<'_>) -> Flow {
        deepsea::break_block(host, event)
    }

    /// La Deepsea Chest rotta lascia cadere se stessa.
    fn block_drops(&self, _level: &dyn LevelHost, event: &mut BlockDropsEvent<'_>) -> Flow {
        deepsea::block_drops(event)
    }

    /// Un'entita' entra nel mondo: se e' un wandering trader, gli diamo il disco di Kindness Luigi.
    fn entity_join_level(&self, _host: &mut dyn ServerHost, event: &mut EntityJoinLevelEvent<'_>) -> Flow {
        trader::joined(event.kind, event.entity);
        Flow::Continue
    }

    /// Il server prepara i dati del mondo: aggiungiamo la canzone del disco.
    fn data_pack_files(&self, _host: &mut dyn ServerHost, event: &mut DataPackFilesEvent<'_>) {
        trader::data_pack_files(event.files);
    }

    /// Una sola Deepsea Chest a testa.
    fn entity_place(&self, host: &mut dyn ServerHost, event: &mut EntityPlaceEvent) -> Flow {
        deepsea::entity_place(host, event)
    }

    /// Menu aperto/chiuso: il coperchio e il suono.
    fn mod_container_viewers(&self, host: &mut dyn ServerHost, event: &mut ModContainerViewersEvent<'_>) {
        deepsea::viewers(host, event);
    }

    // ------------------------------------------------------------------ SHOCKWAVE GRENADE

    /// Server: vogliamo sapere quando un proiettile tocca qualcosa (la granata si ferma li').
    fn hears_projectile_impacts(&self, _host: &dyn Host, event: &mut HearsProjectileImpactsEvent) {
        shockwave::hears_impacts(event);
    }

    fn projectile_impact(&self, host: &mut dyn ServerHost, event: &mut ProjectileImpactEvent<'_>) -> Flow {
        shockwave::impact(host, event)
    }

    /// Chi e' stato lanciato dall'onda d'urto non prende danno da caduta.
    fn living_fall(&self, _context: &dyn LoopContext, event: &mut LivingFallEvent<'_>) -> Flow {
        shockwave::living_fall(event)
    }

    /// Il comando segreto `/shockwave`.
    fn player_command(&self, _host: &mut dyn ServerHost, event: &mut PlayerCommandEvent<'_>) -> Flow {
        shockwave::player_command(event)
    }

    /// Client: il cubetto della granata al posto dell'oggetto piatto.
    fn register_entity_renderers(&self, _context: &RegistrationContext, event: &mut RegisterEntityRenderersEvent<'_>) {
        event.renderers.register(shockwave::ENTITY.into(), std::sync::Arc::new(shockwave_fx::GrenadeRenderer));
    }

    /// Client: arco di mira, cupola e anelli.
    fn render_level_stage(&self, host: &dyn ClientHost, event: &mut RenderLevelStageEvent<'_>) {
        shockwave_fx::render_level_stage(host, event);
    }

    /// Client: il tremolio della visuale dopo un'esplosione vicina.
    fn camera_shake(&self, _host: &dyn ClientHost, event: &mut CameraShakeEvent<'_>) {
        shockwave_fx::camera_shake(event);
    }
}

/// "minecraft" -> "Minecraft", "the_nether" -> "The Nether": parole separate da `_`, iniziali maiuscole.
///
/// CONCETTO RUST - iteratori: `split('_')` spezza il testo, `map` trasforma ogni pezzo,
/// `collect` rimette tutto in una lista. Niente cicli `for` scritti a mano.
pub(crate) fn title_case(text: &str) -> String {
    text.split('_')
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut letters = word.chars();
            match letters.next() {
                Some(first) => first.to_uppercase().collect::<String>() + letters.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::title_case;

    #[test]
    fn iniziali_maiuscole() {
        assert_eq!(title_case("minecraft"), "Minecraft");
        assert_eq!(title_case("dfh_drooling_feral"), "Dfh Drooling Feral");
        assert_eq!(title_case("__strano__nome"), "Strano Nome");
    }
}
