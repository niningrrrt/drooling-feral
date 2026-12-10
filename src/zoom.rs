//! Zoom (tasto C) regolabile con la rotella del mouse, come le mod Java (OK Zoomer, Zoomify).
//!
//! - Tieni premuto C: zoom 4x con l'animazione morbida.
//! - Mentre tieni C, la rotella avvicina (in su) o allontana (in giu'), da 1,5x a 50x. La rotella
//!   NON cambia l'oggetto in mano finche' zoomi.
//! - Lasci C: al prossimo zoom si riparte da 4x.
//! - Piu' zoomi, piu' il mouse rallenta, cosi' la mira resta precisa.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use mod_api::*;

use crate::MOD_ID;

/// Lo zoom di partenza (4 volte) e i limiti.
const START: f32 = 4.0;
const MIN: f32 = 1.5;
const MAX: f32 = 50.0;
/// Ogni scatto della rotella moltiplica (o divide) lo zoom per questo numero.
const STEP: f32 = 1.25;

/// Lo zoom attuale. Un `f32` salvato come i suoi 32 bit, perche' le variabili atomiche esistono
/// per i numeri interi.
///
/// CONCETTO RUST - `f32::to_bits` / `f32::from_bits`: un numero con la virgola e' fatto di 32 bit;
/// li possiamo mettere in un `AtomicU32` (sicuro da leggere/scrivere da piu' parti senza `Mutex`)
/// e poi ritrasformarli nel numero, senza perdere niente.
static FACTOR: AtomicU32 = AtomicU32::new(0); // 0 = "non ancora deciso": vale START
/// C era premuto al fotogramma prima? Serve per ripartire da START a ogni nuova pressione.
static WAS_DOWN: AtomicBool = AtomicBool::new(false);

fn factor() -> f32 {
    match FACTOR.load(Ordering::Relaxed) {
        0 => START,
        bits => f32::from_bits(bits),
    }
}

fn set_factor(value: f32) {
    FACTOR.store(value.to_bits(), Ordering::Relaxed);
}

/// Il nuovo zoom dopo `steps` scatti della rotella (positivi = in su = piu' vicino).
pub(crate) fn scrolled(current: f32, steps: i32) -> f32 {
    (current * STEP.powi(steps)).clamp(MIN, MAX)
}

/// Quanto rallentare il mouse: a 10x e' 0,125 (come il cannocchiale), a 50x 0,025.
pub(crate) fn turn_for(factor: f32) -> f32 {
    (1.25 / factor).clamp(0.02, 1.0)
}

/// Hook `zoom`: a ogni fotogramma il gioco chiede se vogliamo zoomare.
pub fn zoom(host: &dyn ClientHost) -> Option<Zoom> {
    let down = host.is_down(MOD_ID, "zoom");
    let was = WAS_DOWN.swap(down, Ordering::Relaxed);
    if !down {
        return None;
    }
    if !was {
        set_factor(START); // nuova pressione: si riparte da 4x
    }
    let factor = factor();
    Some(Zoom { factor, smooth: true, turn: turn_for(factor) })
}

/// Hook `mouse_scrolling`: se stai zoomando, la rotella cambia lo zoom e NON la hotbar.
pub fn scroll(host: &dyn ClientHost, event: &MouseScrollingEvent) -> Flow {
    if !host.is_down(MOD_ID, "zoom") {
        return Flow::Continue;
    }
    // `accumulated` = scatti interi gia' contati dal gioco; con un touchpad possono essere 0
    // anche se ti sei mosso: allora basta il segno di `scroll`.
    let steps = match event.accumulated[1] {
        0 if event.scroll[1] > 0.0 => 1,
        0 if event.scroll[1] < 0.0 => -1,
        steps => steps,
    };
    if steps != 0 {
        set_factor(scrolled(factor(), steps));
    }
    Flow::Cancel
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_rotella_avvicina_e_allontana_entro_i_limiti() {
        assert_eq!(scrolled(4.0, 1), 5.0);
        assert_eq!(scrolled(5.0, -1), 4.0);
        assert_eq!(scrolled(40.0, 5), MAX);
        assert_eq!(scrolled(2.0, -10), MIN);
    }

    #[test]
    fn piu_zoom_mouse_piu_lento() {
        assert_eq!(turn_for(10.0), 0.125);
        assert!(turn_for(50.0) < turn_for(4.0));
        assert_eq!(turn_for(1.0), 1.0);
    }
}
