//! BlockViewer: in alto al centro, un riquadro come i tooltip di Minecraft con l'icona del
//! blocco, il suo nome (bianco) e la mod da cui viene (blu corsivo, "Minecraft" se e' vanilla).
//! Come la mod Jade, ma solo con queste due righe. Gira solo sul client: il server non sa
//! cosa stai guardando.

use std::sync::atomic::{AtomicI32, Ordering};

use mod_api::prelude::*;
use mod_api::client::hud_layout::{Blend, PoseOp};
use mod_api::text::TextStyle;
use mod_api::*;

use crate::{hudlayout, title_case};

/// Spazio tra il bordo del riquadro e il testo, in pixel della GUI.
const PADDING: f32 = 4.0;
/// Distanza del riquadro dal bordo alto dello schermo.
const TOP: f32 = 4.0;
/// Colori in formato 0xAARRGGBB (AA = opacita'): bianco e il blu delle mod di Jade (§9).
const WHITE: u32 = 0xFFFF_FFFF;
const MOD_BLUE: u32 = 0xFF55_55FF;

/// Dove finiscono le barre dei boss disegnate in questo fotogramma (0 = nessuna barra).
///
/// CONCETTO RUST - `AtomicI32`: un numero globale che si legge e si scrive senza `Mutex`
/// (operazioni "atomiche", indivisibili). Comodo per un valore piccolo come questo.
static BOSS_BOTTOM: AtomicI32 = AtomicI32::new(0);

/// Il gioco sta per disegnare una barra di un boss (Wither, Drago, incursione...): ci segniamo
/// dove finisce, cosi' il riquadro va sotto invece di coprirla. La barra e' alta 5 pixel.
pub fn note_boss_bar(event: &CustomizeBossEventProgressEvent<'_>) {
    BOSS_BOTTOM.fetch_max(event.y + 5, Ordering::Relaxed);
}

/// Disegna il riquadro, se stai guardando un blocco.
pub fn draw(host: &dyn ClientHost, draw: &mut dyn DrawContext) {
    // Le barre dei boss di questo fotogramma (e azzeriamo per il prossimo).
    let boss_bottom = BOSS_BOTTOM.swap(0, Ordering::Relaxed);
    // Niente riquadro se c'e' un menu aperto (inventario, chat, pausa...).
    if !host.playing() {
        return;
    }
    // Niente riquadro mentre tieni Tab: la lista dei giocatori sta proprio li'.
    if host.mapping("key.playerlist").ok().flatten().is_some_and(|key| key.down) {
        return;
    }
    // CONCETTO RUST - `let ... else`: se il mirino non e' su un blocco (aria, creatura,
    // niente) usciamo subito; altrimenti `state` e' lo stato del blocco guardato.
    let Some(CrosshairTarget::Block { state, .. }) = host.crosshair_target() else {
        return;
    };
    let block = state.block();
    let id = block.id(host);
    if matches!(id.as_str(), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air") {
        return;
    }
    let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id.as_str()));

    // L'oggetto del blocco (per l'icona e per il nome, come fa Jade con il "pick block").
    let item = host.block_item(block).filter(|item| item.id(host) != "minecraft:air");
    let name = block_name(host, item, namespace, path);
    let mod_name = mod_name(namespace);

    // --- misure del riquadro (alla grandezza 1): icona 16x16 a sinistra, due righe alte 10 pixel,
    // PADDING tutto attorno.
    let icon = if item.is_some() { 16.0 + 4.0 } else { 0.0 };
    let width = icon + draw.text_width(&name).max(draw.text_width(&mod_name)) + 2.0 * PADDING;
    let height = 20.0 + 2.0 * PADDING;
    let [screen_width, _] = draw.size();

    // --- dove: il posto scelto nell'editor della Addons, se c'e', altrimenti in alto al centro,
    // sotto le barre dei boss (3 pixel di spazio).
    let choice = hudlayout::current(host);
    if choice.hidden {
        return;
    }
    let (at, scale) = match choice.place {
        Some(place) => (hudlayout::top_left(place, [width, height], draw.size()), place.scale),
        None => {
            let top = if boss_bottom > 0 { boss_bottom as f32 + 3.0 } else { TOP };
            ([((screen_width - width) / 2.0).floor(), top], 1.0)
        }
    };
    paint(draw, at, scale, choice.background, [width, height], item, &name, &mod_name);
}

/// Disegna il riquadro con l'angolo in alto a sinistra in `at`, grande `scale` volte.
#[allow(clippy::too_many_arguments)]
fn paint(
    draw: &mut dyn DrawContext,
    at: [f32; 2],
    scale: f32,
    background: bool,
    [width, height]: [f32; 2],
    item: Option<ItemKey>,
    name: &str,
    mod_name: &str,
) {
    let icon = if item.is_some() { 16.0 + 4.0 } else { 0.0 };
    // CONCETTO RUST - `Push`/`Pop`: tutto quello che sta in mezzo viene spostato in `at` e
    // ingrandito di `scale`, cosi' disegniamo con le misure "normali" e il gioco fa il resto.
    let mut ops = vec![GuiDraw::Push(vec![PoseOp::Translate(at[0], at[1]), PoseOp::Scale(scale, scale)])];
    // --- sfondo e cornice: gli stessi sprite dei tooltip vanilla (tooltip/background e
    // tooltip/frame), che hanno 9 pixel trasparenti attorno al bordo visibile.
    if background {
        for sprite in ["tooltip/background", "tooltip/frame"] {
            ops.push(GuiDraw::Sprite {
                sprite: sprite.into(),
                x: -9,
                y: -9,
                w: (width + 18.0) as i32,
                h: (height + 18.0) as i32,
                region: None,
                color: WHITE,
                blend: Blend::Textured,
            });
        }
    }
    // --- nome bianco, mod in blu corsivo.
    let mut italic = TextStyle::default();
    italic.italic = Some(true);
    let text_x = (PADDING + icon) as i32;
    ops.push(GuiDraw::Text { text: Text::literal(name), x: text_x, y: (PADDING + 1.0) as i32, color: WHITE, shadow: true });
    ops.push(GuiDraw::Text {
        text: Text::literal(mod_name).with_style(italic),
        x: text_x,
        y: (PADDING + 11.0) as i32,
        color: MOD_BLUE,
        shadow: true,
    });
    ops.push(GuiDraw::Pop);
    let _ = draw.gui_paint(&ops);
    // --- l'icona non sta nel pacchetto: la mettiamo noi al posto giusto e della grandezza giusta.
    if let Some(item) = item {
        draw.item(item, [at[0] + PADDING * scale, at[1] + (PADDING + 2.0) * scale], 16.0 * scale);
    }
}

/// Il nome del blocco nella lingua del gioco: prima quello del suo oggetto ("Torcia" anche per
/// la torcia sul muro), poi quello del blocco, e come ultima spiaggia l'id reso leggibile.
fn block_name(host: &dyn ClientHost, item: Option<ItemKey>, namespace: &str, path: &str) -> String {
    // CONCETTO RUST - catena di `Option`: `and_then`/`or_else` provano un passo dopo l'altro e
    // si fermano al primo che riesce, senza `if` annidati.
    item.and_then(|item| ItemStack::new(item, 1))
        .map(|stack| host.hover_name(&stack))
        .filter(|name| !name.is_empty())
        .or_else(|| host.translate(&format!("block.{namespace}.{path}")))
        .unwrap_or_else(|| title_case(path))
}

/// Il nome della mod da cui viene il blocco: "Minecraft" per i blocchi vanilla.
fn mod_name(namespace: &str) -> String {
    if namespace == "minecraft" { "Minecraft".to_string() } else { title_case(namespace) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn nomi_delle_mod() {
        assert_eq!(super::mod_name("minecraft"), "Minecraft");
        assert_eq!(super::mod_name("dfh_drooling_feral"), "Dfh Drooling Feral");
    }
}
