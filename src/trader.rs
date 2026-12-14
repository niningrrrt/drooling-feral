//! Il wandering trader vende SEMPRE il disco "Kindness Luigi" (di Chiavulpes) per 2 smeraldi,
//! oltre ai suoi scambi normali.
//!
//! Perche' serve il codice: in 26.3 gli scambi del mercante sono dati (`trade_set/wandering_trader/...`),
//! ma ogni gruppo ne pesca alcuni A CASO. Per averlo sempre, quando un mercante entra nel mondo
//! gli aggiungiamo noi lo scambio con `add_offer` (che prima tira fuori anche quelli normali).

use std::sync::{Mutex, OnceLock};

use mod_api::*;

const DISC: &str = "dfh_drooling_feral:music_disc_kindness_luigi";
const TRADER: &str = "minecraft:wandering_trader";
/// Quanti dischi vende prima di "finire" (come i suoi altri scambi, li rifornisce solo un mercante nuovo).
const MAX_USES: i32 = 4;

struct Keys {
    disc: ItemKey,
    emerald: ItemKey,
}
static KEYS: OnceLock<Keys> = OnceLock::new();

/// I mercanti appena entrati nel mondo: li sistemiamo a fine tick (dentro l'hook di entrata
/// l'entita' non e' ancora del tutto nel mondo).
static NEW_TRADERS: Mutex<Vec<u32>> = Mutex::new(Vec::new());

pub fn register(r: &mut dyn Registrar) {
    let _ = KEYS.set(Keys { disc: r.item_key(DISC), emerald: r.item_key("minecraft:emerald") });
}

/// Hook `entity_join_level`: un'entita' e' entrata nel mondo (nuova o caricata dal salvataggio).
pub fn joined(kind: &str, entity: u32) {
    if kind == TRADER {
        if let Ok(mut list) = NEW_TRADERS.lock() {
            list.push(entity);
        }
    }
}

/// A fine tick: aggiunge il disco ai mercanti che non ce l'hanno ancora.
pub fn server_tick(host: &mut dyn ServerHost) {
    // CONCETTO RUST - `std::mem::take`: prende il contenuto della lista e ci lascia una lista vuota,
    // cosi' il lucchetto (Mutex) resta chiuso il meno possibile.
    let ids = match NEW_TRADERS.lock() {
        Ok(mut list) if !list.is_empty() => std::mem::take(&mut *list),
        _ => return,
    };
    let Some(keys) = KEYS.get() else { return };
    for id in ids {
        let Some(merchant) = host.entity(id).and_then(|e| host.merchant(e)) else { continue };
        // Gia' ce l'ha (es. un mercante ricaricato dal salvataggio)? Allora niente doppioni.
        // CONCETTO RUST - `Option::is_some_and`: vero solo se c'e' un valore E il controllo dice si'.
        let has_disc = merchant
            .offers(host)
            .is_some_and(|offers| offers.iter().any(|o| o.result.item() == keys.disc));
        if has_disc {
            continue;
        }
        let (Some(price), Some(disc)) = (ItemStack::new(keys.emerald, 2), ItemStack::new(keys.disc, 1)) else {
            continue;
        };
        // Come gli altri scambi del mercante: 1 punto esperienza, sconto/rincaro 5%.
        let offer = MerchantOffer::new(ItemCost::new(price), None, disc, MAX_USES, 1, 0.05);
        let _ = merchant.add_offer(host, offer);
    }
}

/// Hook `data_pack_files`: la canzone del disco. Il jukebox cerca le canzoni tra i file del gioco e
/// quelli dei data pack del mondo, e la cartella `data/` di una mod nativa li' non arriva: la
/// aggiungiamo noi, con lo stesso file JSON (`include_bytes!` lo mette DENTRO la mod mentre compila).
pub fn data_pack_files(files: &mut Vec<(String, Vec<u8>)>) {
    files.push((
        "jukebox_song/dfh_drooling_feral:kindness_luigi".to_owned(),
        include_bytes!("../data/dfh_drooling_feral/jukebox_song/kindness_luigi.json").to_vec(),
    ));
}

// ============================================================================ la canzone in rete

/// Le nostre canzoni: (id della canzone, numero speciale, suono, chiave del nome).
/// Il numero e' alto apposta: nessun registro vero arriva a tanto.
/// CONCETTO RUST - array di tuple `[(A, B, C, D); N]`: una piccola tabella fissa, scritta nel codice.
const SONGS: [(&str, i32, &str, &str); 1] = [(
    "dfh_drooling_feral:kindness_luigi",
    0x0DF4_0001,
    "dfh_drooling_feral:music_disc.kindness_luigi",
    "jukebox_song.dfh_drooling_feral.kindness_luigi",
)];

pub fn song_id(song: &str) -> Option<i32> {
    SONGS.iter().find(|s| s.0 == song).map(|s| s.1)
}

pub fn song_sound(id: i32) -> Option<(&'static str, &'static str)> {
    SONGS.iter().find(|s| s.1 == id).map(|s| (s.2, s.3))
}
