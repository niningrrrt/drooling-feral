//! Il posto del BlockViewer scelto nell'editor dell'HUD della Drooling Feral Addons (tasto DFH nel
//! menu di pausa). L'editor sta nella Addons e scrive `config/dfh_drooling_feral_addons/hud_layout.txt`;
//! qui leggiamo solo due righe: `background true|false` e `blockviewer cx cy scale`.
//! Senza la Addons il file non c'e' e il BlockViewer resta al suo posto di sempre.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Instant, SystemTime};

use mod_api::*;

/// Il posto scelto: centro in frazioni dello schermo e grandezza.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Place {
    pub cx: f32,
    pub cy: f32,
    pub scale: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Choice {
    pub background: bool,
    pub place: Option<Place>,
    /// Tolto con la X nell'editor.
    pub hidden: bool,
}

impl Default for Choice {
    fn default() -> Self {
        Self { background: true, place: None, hidden: false }
    }
}

/// Le due righe che ci interessano; il resto del file e' della Addons.
pub fn parse(text: &str) -> Choice {
    let mut choice = Choice::default();
    for line in text.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.as_slice() {
            ["background", value] => choice.background = *value != "false",
            ["hidden", "blockviewer"] => choice.hidden = true,
            ["blockviewer", cx, cy, scale] => {
                if let (Ok(cx), Ok(cy), Ok(scale)) = (cx.parse::<f32>(), cy.parse::<f32>(), scale.parse::<f32>()) {
                    if cx.is_finite() && cy.is_finite() && scale.is_finite() {
                        choice.place = Some(Place {
                            cx: cx.clamp(0.0, 1.0),
                            cy: cy.clamp(0.0, 1.0),
                            scale: scale.clamp(0.5, 3.0),
                        });
                    }
                }
            }
            _ => {}
        }
    }
    choice
}

struct Cache {
    choice: Choice,
    modified: Option<SystemTime>,
    checked: Option<Instant>,
}

static CACHE: Mutex<Cache> = Mutex::new(Cache { choice: Choice { background: true, place: None, hidden: false }, modified: None, checked: None });

fn path(host: &dyn ClientHost) -> PathBuf {
    host.instance_dir().join("config").join("dfh_drooling_feral_addons").join("hud_layout.txt")
}

/// La scelta in uso. Guarda il file al massimo una volta al secondo, e lo rilegge solo se e'
/// cambiato (la data di modifica): cosi' disegnare a ogni fotogramma non costa niente.
pub fn current(host: &dyn ClientHost) -> Choice {
    let Ok(mut cache) = CACHE.lock() else { return Choice::default() };
    let fresh = cache.checked.is_some_and(|at| at.elapsed().as_millis() < 1000);
    if !fresh {
        cache.checked = Some(Instant::now());
        let file = path(host);
        let modified = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
        if modified != cache.modified {
            cache.modified = modified;
            cache.choice = std::fs::read_to_string(&file).map(|text| parse(&text)).unwrap_or_default();
        }
    }
    cache.choice
}

/// Dove va l'angolo in alto a sinistra di un riquadro `size` (alla grandezza 1), sempre dentro lo
/// schermo. Lo stesso calcolo della Addons.
pub fn top_left(place: Place, size: [f32; 2], screen: [f32; 2]) -> [f32; 2] {
    let w = size[0] * place.scale;
    let h = size[1] * place.scale;
    let x = (place.cx * screen[0] - w / 2.0).clamp(0.0, (screen[0] - w).max(0.0));
    let y = (place.cy * screen[1] - h / 2.0).clamp(0.0, (screen[1] - h).max(0.0));
    [x.round(), y.round()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legge_solo_le_sue_righe() {
        let choice = parse("# commento\nbackground false\ninfo 0.1 0.1 1.00\nblockviewer 0.5000 0.2000 1.50\n");
        assert!(!choice.background);
        assert_eq!(choice.place, Some(Place { cx: 0.5, cy: 0.2, scale: 1.5 }));
        assert_eq!(parse(""), Choice::default());
    }
}
