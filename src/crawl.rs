//! Crawl: tieni premuto V e vai a gattoni, come le mod di crawl per Java.
//!
//! Niente trucchi: la mod cambia davvero la POSA del giocatore (la stessa "swimming" che il gioco
//! usa quando sei in un buco alto un blocco). Il gioco non ha un'API per farlo, quindi la Drooling
//! Feral e' una mod NATIVA con due mixin (vedi `horizon-mod.toml` e la cartella `src/mixins/`):
//! - sul tuo PC (`mixins/crawl_client.rs`), alla fine del tick del giocatore: se tieni V ti sdraia.
//!   Cosi' la telecamera si abbassa, vai alla velocita' del crawl e passi nei buchi alti un blocco;
//! - sul server (`mixins/crawl_server.rs`), alla fine del tick di ogni giocatore collegato: se quel
//!   giocatore tiene V lo sdraia anche li'. Cosi' gli ALTRI ti vedono a gattoni e il server sa che
//!   occupi solo 0,6 blocchi di altezza.
//!
//! Questo file tiene solo "chi vuole strisciare": il tuo client (tasto V) e, sul server, l'elenco dei
//! giocatori che gliel'hanno detto con un messaggio di rete. Quando lasci V il gioco ti rialza da
//! solo con la sua regola normale (se sopra c'e' un soffitto basso resti giu', come in vanilla).
//!
//! La versione 0.1 faceva il crawl con delle barriere invisibili sopra la testa. Qui sotto resta solo
//! il codice che TOGLIE quelle eventualmente rimaste nei mondi (scritte nei dati del giocatore).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use mod_api::*;

use crate::MOD_ID;

/// Il "permesso" per mandare il messaggio client -> server (lo da' il gioco alla registrazione).
///
/// CONCETTO RUST - `static` + `OnceLock`: una variabile globale che si scrive una volta sola
/// (alla registrazione) e poi si legge da tutte le parti.
static TOKEN: OnceLock<ToServer<bool>> = OnceLock::new();

/// Client: tieni premuto V adesso? (lo legge il mixin del client a ogni tick)
///
/// CONCETTO RUST - `AtomicBool`: un `bool` che si puo' leggere e scrivere da piu' parti del
/// programma senza `Mutex`, perche' l'operazione e' "atomica" (non si puo' interrompere a meta').
static LOCAL_WANTS: AtomicBool = AtomicBool::new(false);

/// Server: i giocatori (per uuid) che in questo momento tengono premuto V.
static WANTED: Mutex<Vec<u128>> = Mutex::new(Vec::new());

/// Client: l'ultima cosa detta al server e un contatore di tick.
static CLIENT: Mutex<ClientState> = Mutex::new(ClientState { told_server: false, ticks: 0 });

/// Server: barriere vecchie (versione 0.1) da togliere appena il loro chunk e' caricato.
static LEFTOVERS: Mutex<Vec<Leftover>> = Mutex::new(Vec::new());

/// Dove la versione 0.1 scriveva le sue barriere nei dati del giocatore.
const RECORD_KEY: &str = "dfh_drooling_feral_crawl";

struct ClientState {
    told_server: bool,
    ticks: u32,
}

/// Una barriera vecchia da togliere, e di chi era.
struct Leftover {
    player: u128,
    level: LevelRef,
    pos: [i32; 3],
}

// ============================================================================ chi vuole strisciare

/// Client: vero mentre il giocatore di questo PC tiene premuto V (e sta giocando).
pub fn wanted_here() -> bool {
    LOCAL_WANTS.load(Ordering::Relaxed)
}

/// Server: vero se il giocatore `uuid` tiene premuto V.
pub fn wanted(uuid: u128) -> bool {
    WANTED.lock().is_ok_and(|wanted| wanted.contains(&uuid))
}

fn set_wanted(uuid: u128, wants: bool) {
    if let Ok(mut wanted) = WANTED.lock() {
        // `retain` tiene solo gli elementi per cui la condizione e' vera: cosi' lo togliamo.
        wanted.retain(|&other| other != uuid);
        if wants {
            wanted.push(uuid);
        }
    }
}

// ============================================================================ registrazione

/// Registra il messaggio "sto tenendo V: si'/no". `optional`: chi non ha la mod puo' comunque
/// entrare nel server (semplicemente non strisciera').
pub fn register_payload(r: &mut dyn Registrar) {
    let token = r
        .payload_handlers()
        .registrar("1")
        .optional()
        .play_to_server_typed::<bool>(PayloadId("dfh_drooling_feral:crawl".into()), |wants, cx| {
            // Questa funzione gira sul server quando arriva il messaggio.
            // CONCETTO RUST - closure: una funzione senza nome scritta al volo (`|argomenti| corpo`).
            let player = cx.player().map_err(|_| "crawl: no player".to_string())?;
            set_wanted(player.uuid(), wants);
            Ok(())
        });
    let _ = TOKEN.set(token);
}

// ============================================================================ client

/// Ogni tick del client: ricorda se tieni V (per il mixin) e, se e' cambiato, lo dice al server;
/// mentre lo tieni premuto lo ripete una volta al secondo (se il server ti aveva "lasciato", ad
/// esempio dopo una morte o un cambio di dimensione, riparti subito).
pub fn client_tick(host: &mut dyn ClientHost) {
    let wants = host.playing() && host.is_down(MOD_ID, "crawl");
    LOCAL_WANTS.store(wants, Ordering::Relaxed);
    let Some(token) = TOKEN.get() else { return };
    let Ok(mut state) = CLIENT.lock() else { return };
    state.ticks = state.ticks.wrapping_add(1);
    let reminder = wants && state.ticks % 20 == 0;
    if (wants != state.told_server || reminder) && token.send(host, &wants).is_ok() {
        state.told_server = wants;
    }
}

// ============================================================================ server

/// Smette di farlo strisciare (morte, uscita): al prossimo tick il gioco lo rialza.
pub fn stop(uuid: u128) {
    set_wanted(uuid, false);
}

/// Il server si sta spegnendo. In giocatore singolo il "server" e' dentro il gioco e le variabili
/// `static` sopravvivono quando esci dal mondo: le svuotiamo, cosi' un altro mondo parte pulito.
pub fn stop_all(host: &mut dyn ServerHost) {
    retry_leftovers(host);
    if let Ok(mut leftovers) = LEFTOVERS.lock() {
        leftovers.clear();
    }
    if let Ok(mut wanted) = WANTED.lock() {
        wanted.clear();
    }
}

/// A ogni tick: riprova a togliere le barriere vecchie rimaste in chunk non caricati (di solito
/// l'elenco e' vuoto e non costa niente).
pub fn server_tick(host: &mut dyn ServerHost) {
    retry_leftovers(host);
}

// ============================================================================ pulizia della 0.1

/// Al rientro: se nei dati del giocatore ci sono barriere della versione 0.1 (server spento di
/// colpo mentre strisciava) le toglie, poi cancella l'elenco.
pub fn clean_old_barriers(host: &mut dyn ServerHost, uuid: u128) {
    let Some(player) = host.player(uuid) else { return };
    let Some(level) = player.level(host) else { return };
    let Some(mut data) = player.persistent_data(host) else { return };
    // CONCETTO RUST - `remove` su una mappa restituisce il valore tolto (se c'era): lo leggiamo e
    // insieme lo cancelliamo dai dati.
    let Some(Tag::IntArray(flat)) = data.remove(&RECORD_KEY.into()) else { return };
    let _ = player.set_persistent_data(host, data);
    for pos in flat.chunks_exact(3).map(|c| [c[0], c[1], c[2]]) {
        remove_barrier(host, uuid, level, pos);
    }
}

/// Toglie una barriera vecchia (solo se e' ancora una barriera) e rimette l'aria. Avvisa i vicini,
/// come `/setblock`: una torcia appoggiata sulla barriera cade invece di restare sospesa.
/// Se il chunk non e' caricato la mette tra quelle da riprovare.
pub(crate) fn remove_barrier(host: &mut dyn ServerHost, player: u128, level: LevelRef, pos: [i32; 3]) {
    if !level.is_loaded(host, pos) {
        if let Ok(mut leftovers) = LEFTOVERS.lock() {
            leftovers.push(Leftover { player, level, pos });
        }
        return;
    }
    if !is_barrier(host, level, pos) {
        return;
    }
    if let Some(air) = host.block_state_id("minecraft:air") {
        let _ = level.set_block(host, pos, air, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
    }
}

pub(crate) fn is_barrier(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    level.block(host, pos).is_some_and(|block| block.id(host) == "minecraft:barrier")
}

fn retry_leftovers(host: &mut dyn ServerHost) {
    let pending: Vec<Leftover> = match LEFTOVERS.lock() {
        Ok(mut leftovers) if !leftovers.is_empty() => std::mem::take(&mut *leftovers),
        _ => return,
    };
    for leftover in pending {
        remove_barrier(host, leftover.player, leftover.level, leftover.pos);
    }
}

#[cfg(test)]
mod tests {
    use super::{set_wanted, wanted};

    #[test]
    fn premere_e_lasciare_v() {
        let uuid = 0xDF4;
        assert!(!wanted(uuid));
        set_wanted(uuid, true);
        set_wanted(uuid, true); // due volte: resta una sola voce
        assert!(wanted(uuid));
        set_wanted(uuid, false);
        assert!(!wanted(uuid));
    }
}
