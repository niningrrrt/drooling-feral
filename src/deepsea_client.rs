//! Deepsea Chest, parte del CLIENT: il disegno della cassa nel mondo e il suo menu.
//!
//! - **La cassa**: la stessa forma della cassa vanilla (fondo, coperchio, serratura, presi dal
//!   modello `minecraft:chest#main` del gioco), con la texture Deepsea o quella della cassa normale
//!   quando e' camuffata (anche quella di Natale dal 24 al 26 dicembre, come le casse vere: un
//!   camuffamento deve essere perfetto). Il coperchio si apre e si chiude come quello vanilla.
//! - **La trasformazione**: in 1 secondo il vestito nuovo "sale" dal basso verso l'alto e copre
//!   quello vecchio (il server intanto fa cadere le briciole di quello vecchio).
//! - **Il menu**: lo sfondo della cassa doppia vanilla, le caselle con la texture Deepsea (che si
//!   girano una dopo l'altra durante la trasformazione) e, sopra l'angolo in alto a destra, il tasto
//!   per camuffarla, visibile solo al proprietario.

use std::sync::Mutex;

use mod_api::*;

use crate::deepsea::{self, BUTTON_DISGUISE, COOLDOWN_TICKS, TRANSFORM_TICKS};

// ============================================================================ il modello

/// Una faccia del modello: 4 angoli (in "texel", 16 per blocco) nell'ordine che vuole il gioco
/// (alto-sinistra, basso-sinistra, basso-destra, alto-destra visti da fuori) e il rettangolo della
/// texture in pixel della texture 64x64.
#[derive(Clone, Copy)]
struct Face {
    corners: [[f32; 3]; 4],
    uv: [f32; 4],
}

/// Un pezzo della cassa: dove sta (spostamento in texel) e le sue 6 facce.
struct Part {
    offset: [f32; 3],
    faces: [Face; 6],
    /// Il coperchio e la serratura girano quando la cassa si apre.
    lid: bool,
}

/// Le facce di un parallelepipedo come le fa `ModelPart.Cube` di Minecraft: `from`/`size` in texel,
/// `tex` = l'angolo della sua zona nella texture. Le stesse coordinate del modello vanilla
/// (`entity-models.json`, `minecraft:chest#main`), cosi' ogni texture fatta per la cassa vanilla
/// si "veste" uguale.
fn cube(from: [f32; 3], size: [f32; 3], tex: [f32; 2]) -> [Face; 6] {
    let [x0, y0, z0] = from;
    let [w, h, d] = size;
    let [x1, y1, z1] = [x0 + w, y0 + h, z0 + d];
    let [u, v] = tex;
    let face = |corners, uv| Face { corners, uv };
    [
        // sotto, sopra, ovest, nord, est, sud
        face([[x0, y0, z1], [x0, y0, z0], [x1, y0, z0], [x1, y0, z1]], [u + d, v, u + d + w, v + d]),
        face([[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]], [u + d + w, v + d, u + d + 2.0 * w, v]),
        face([[x0, y0, z1], [x0, y1, z1], [x0, y1, z0], [x0, y0, z0]], [u, v + d, u + d, v + d + h]),
        face([[x0, y0, z0], [x0, y1, z0], [x1, y1, z0], [x1, y0, z0]], [u + d, v + d, u + d + w, v + d + h]),
        face([[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]], [u + d + w, v + d, u + 2.0 * d + w, v + d + h]),
        face([[x1, y0, z1], [x1, y1, z1], [x0, y1, z1], [x0, y0, z1]], [u + 2.0 * d + w, v + d, u + 2.0 * d + 2.0 * w, v + d + h]),
    ]
}

/// I tre pezzi della cassa vanilla. Il davanti (la serratura) guarda verso sud (+z).
fn parts() -> [Part; 3] {
    [
        Part { offset: [0.0, 0.0, 0.0], faces: cube([1.0, 0.0, 1.0], [14.0, 10.0, 14.0], [0.0, 19.0]), lid: false },
        Part { offset: [0.0, 9.0, 1.0], faces: cube([1.0, 0.0, 0.0], [14.0, 5.0, 14.0], [0.0, 0.0]), lid: true },
        Part { offset: [0.0, 9.0, 1.0], faces: cube([7.0, -2.0, 14.0], [2.0, 4.0, 1.0], [0.0, 0.0]), lid: true },
    ]
}

/// L'angolo del coperchio (in radianti) per un'apertura da 0 a 1, come `ChestRenderer` vanilla:
/// parte veloce e rallenta alla fine.
fn lid_angle(open: f32) -> f32 {
    let closed = 1.0 - open;
    -(1.0 - closed * closed * closed) * std::f32::consts::FRAC_PI_2
}

/// Il giro della cassa per la direzione in cui guarda (`Direction.toYRot` vanilla).
fn y_rot(facing: &str) -> f32 {
    match facing {
        "west" => 90.0,
        "north" => 180.0,
        "east" => 270.0,
        _ => 0.0,
    }
}

// ============================================================================ le texture

const DEEPSEA_SPRITES: [&str; 2] = ["dfh_drooling_feral:entity/deepsea_chest", "dfh_drooling_feral:block/deepsea_chest"];
const NORMAL_SPRITES: [&str; 2] = ["entity/chest/normal", "minecraft:entity/chest/normal"];
const CHRISTMAS_SPRITES: [&str; 2] = ["entity/chest/christmas", "minecraft:entity/chest/christmas"];

/// Quale nome della texture il gioco conosce davvero (il primo che disegna qualcosa vince).
/// CONCETTO RUST - `Mutex<[usize; 3]>`: tre numeri condivisi fra tutte le chiamate, protetti da
/// un lucchetto (`lock()`), cosi' due fili di esecuzione non li cambiano insieme.
static SPRITE_CHOICE: Mutex<[usize; 3]> = Mutex::new([0; 3]);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Skin {
    Deepsea,
    Normal,
    Christmas,
}

impl Skin {
    fn index(self) -> usize {
        match self {
            Skin::Deepsea => 0,
            Skin::Normal => 1,
            Skin::Christmas => 2,
        }
    }

    fn names(self) -> [&'static str; 2] {
        match self {
            Skin::Deepsea => DEEPSEA_SPRITES,
            Skin::Normal => NORMAL_SPRITES,
            Skin::Christmas => CHRISTMAS_SPRITES,
        }
    }

    fn sprite(self) -> &'static str {
        let choice = SPRITE_CHOICE.lock().map(|c| c[self.index()]).unwrap_or(0);
        self.names()[choice.min(1)]
    }

    /// Il gioco non conosce questo nome: la prossima volta prova l'altro.
    fn sprite_failed(self) {
        if let Ok(mut choice) = SPRITE_CHOICE.lock() {
            let c = &mut choice[self.index()];
            *c = (*c + 1) % 2;
        }
    }
}

/// Il vestito da cassa normale: dal 24 al 26 dicembre quella di Natale, come fa il gioco.
fn disguise_skin() -> Skin {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let (month, day) = month_day(secs.div_euclid(86_400));
    if month == 12 && (24..=26).contains(&day) { Skin::Christmas } else { Skin::Normal }
}

/// Mese e giorno di un giorno contato dal 1/1/1970 (algoritmo "civil from days").
fn month_day(days: i64) -> (u32, u32) {
    let z = days + 719_468;
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (month, day)
}

// ============================================================================ lo stato di ogni cassa (client)

/// Cosa il client ricorda di ogni cassa che vede: coperchio, vestito, proprietario.
struct Seen {
    pos: [i32; 3],
    /// Apertura del coperchio, da 0 a 1, e il momento (orologio delle animazioni) in cui l'abbiamo calcolata.
    open: f32,
    at: f64,
    /// Il vestito attuale e quando e' cambiato (per l'animazione di 1 secondo).
    disguised: bool,
    changed_at: f64,
    owner: Option<u128>,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

/// L'ultima Deepsea Chest cliccata da questo giocatore: e' quella del menu aperto.
static CLICKED: Mutex<Option<[i32; 3]>> = Mutex::new(None);

/// Il client clicca col destro un blocco: se e' una Deepsea Chest ce lo segniamo.
pub fn clicked(host: &dyn ClientHost, pos: [i32; 3]) {
    let Some(level) = host.local_player().and_then(|p| p.level(host)) else { return };
    if level.block_state(host, pos).is_some_and(deepsea::is_chest) {
        if let Ok(mut c) = CLICKED.lock() {
            *c = Some(pos);
        }
    }
}

/// Il giocatore di questo PC non puo' rompere la cassa in `pos`? (Solo una previsione: decide il
/// server. In creativa lasciamo provare: il server fa passare solo gli operatori.)
pub fn blocked_here(host: &dyn ClientHost, pos: [i32; 3]) -> bool {
    let Some(player) = host.local_player() else { return false };
    if player.is_creative(host).unwrap_or(false) {
        return false;
    }
    let me = Some(player.uuid());
    let owner = SEEN.lock().ok().and_then(|seen| seen.iter().find(|s| s.pos == pos).and_then(|s| s.owner));
    owner.is_some_and(|owner| Some(owner) != me)
}

/// Il giocatore di questo PC e' il proprietario della cassa del menu aperto?
fn local_is_owner(host: &dyn ClientHost) -> bool {
    let Some(pos) = CLICKED.lock().ok().and_then(|c| *c) else { return false };
    let me = host.local_player().map(|p| p.uuid());
    let owner = SEEN.lock().ok().and_then(|seen| seen.iter().find(|s| s.pos == pos).and_then(|s| s.owner));
    // Senza proprietario (cassa da /setblock) il tasto c'e' per tutti, ma il server lo ignora.
    owner.is_some_and(|owner| Some(owner) == me)
}

// ============================================================================ disegno nel mondo

/// Disegna la cassa (una volta per fotogramma, finche' e' in vista).
pub fn submit(host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
    let state = host.block_state_string(event.state).unwrap_or_default();
    let facing = deepsea::property_in(&state, "facing").unwrap_or("south");
    let open_target = deepsea::property_in(&state, "open") == Some("true");
    let disguised = deepsea::property_in(&state, "disguised") == Some("true");
    let owner = deepsea::owner_of(&event.entity.nbt);
    let draw = &mut *event.draw;
    let now = draw.animation_time();

    // CONCETTO RUST - un blocco `{ ... }` che restituisce un valore: il lucchetto di SEEN resta
    // chiuso solo li' dentro e si riapre da solo alla fine del blocco (il "drop" della guardia).
    let (open, progress, old_disguised) = {
        let Ok(mut seen) = SEEN.lock() else { return };
        let index = match seen.iter().position(|s| s.pos == event.pos) {
            Some(i) => i,
            None => {
                // Pulizia: le casse non disegnate da 10 secondi si dimenticano.
                if seen.len() > 64 {
                    seen.retain(|s| now - s.at < 200.0);
                }
                seen.push(Seen {
                    pos: event.pos,
                    open: if open_target { 1.0 } else { 0.0 },
                    at: now,
                    disguised,
                    changed_at: f64::NEG_INFINITY,
                    owner,
                });
                seen.len() - 1
            }
        };
        let s = &mut seen[index];
        s.owner = owner;
        // Come `ChestLidController`: 0.1 di apertura per tick verso l'aperto o il chiuso.
        let step = ((now - s.at).clamp(0.0, 10.0) * 0.1) as f32;
        s.open = if open_target { (s.open + step).min(1.0) } else { (s.open - step).max(0.0) };
        s.at = now;
        if s.disguised != disguised {
            s.disguised = disguised;
            s.changed_at = now;
        }
        let progress = ((now - s.changed_at) / TRANSFORM_TICKS as f64).clamp(0.0, 1.0) as f32;
        (s.open, progress, !disguised)
    };

    let new_skin = if disguised { disguise_skin() } else { Skin::Deepsea };
    let old_skin = if old_disguised { disguise_skin() } else { Skin::Deepsea };
    // La linea del cambio sale da 0 a 14 texel (l'altezza della cassa) in un secondo.
    let line = if progress < 1.0 { Some(progress * 14.0) } else { None };

    draw.push();
    draw.rotate_about([0.0, 1.0, 0.0], -y_rot(facing), [0.5, 0.0, 0.5]);
    let lid = lid_angle(open).to_degrees();
    for part in parts() {
        draw.push();
        draw.translate([part.offset[0] / 16.0, part.offset[1] / 16.0, part.offset[2] / 16.0]);
        if part.lid && lid != 0.0 {
            draw.rotate_about([1.0, 0.0, 0.0], lid, [0.0, 0.0, 0.0]);
        }
        for face in part.faces {
            match line {
                None => draw_face(draw, new_skin, face, None),
                Some(height) => {
                    // Il punto del taglio nelle coordinate di questo pezzo (a coperchio chiuso).
                    let local = height - part.offset[1];
                    draw_face(draw, new_skin, face, Some((f32::NEG_INFINITY, local)));
                    draw_face(draw, old_skin, face, Some((local, f32::INFINITY)));
                }
            }
        }
        draw.pop();
    }
    draw.pop();
}

/// Disegna una faccia (solo la parte fra le altezze `band`, se c'e').
fn draw_face(draw: &mut dyn BlockEntityDrawContext, skin: Skin, face: Face, band: Option<(f32, f32)>) {
    let Some(face) = clip(face, band) else { return };
    let corners = face.corners.map(|c| c.map(|v| v / 16.0));
    // Pixel della texture 64x64 -> "texel di 16 per lato".
    let uv = face.uv.map(|v| v / 4.0);
    if !draw.quad(skin.sprite(), corners, uv, 0xFF_FFFF) {
        skin.sprite_failed();
    }
}

/// Taglia una faccia fra due altezze. Le facce di lato vanno da un'altezza (angoli 0 e 3) a
/// un'altra (angoli 1 e 2): basta spostare i bordi e ricalcolare la texture in proporzione. Le facce
/// sopra e sotto sono piatte: o tutte dentro o tutte fuori.
fn clip(face: Face, band: Option<(f32, f32)>) -> Option<Face> {
    let Some((low, high)) = band else { return Some(face) };
    let ya = face.corners[0][1];
    let yb = face.corners[1][1];
    if ya == yb {
        return (ya >= low && ya < high).then_some(face);
    }
    let (bottom, top) = (ya.min(yb), ya.max(yb));
    let from = bottom.max(low);
    let to = top.min(high);
    if from >= to {
        return None;
    }
    // CONCETTO RUST - una closure: `at(y)` e' una piccola funzione "al volo" che ricorda `ya`,
    // `yb` e `face` dal codice intorno. Dice la coordinata v della texture all'altezza y.
    let at = |y: f32| face.uv[1] + (y - ya) / (yb - ya) * (face.uv[3] - face.uv[1]);
    let (ya2, yb2) = if ya < yb { (from, to) } else { (to, from) };
    let mut out = face;
    out.corners[0][1] = ya2;
    out.corners[3][1] = ya2;
    out.corners[1][1] = yb2;
    out.corners[2][1] = yb2;
    out.uv[1] = at(ya2);
    out.uv[3] = at(yb2);
    Some(out)
}

// ============================================================================ il menu

/// Larghezza e altezza del menu: quelle della cassa doppia vanilla (`generic_9x6`).
const WIDTH: f32 = 176.0;
const HEIGHT: f32 = 222.0;
/// Il tasto: 20x20, appoggiato sopra l'angolo in alto a destra del menu...
const BUTTON_ABOVE: [f32; 4] = [WIDTH - 22.0, -22.0, 20.0, 20.0];
/// ...o, se sopra non c'e' posto (finestra piccola: il menu da 54 caselle e' alto), a destra in alto.
const BUTTON_SIDE: [f32; 4] = [WIDTH + 2.0, 0.0, 20.0, 20.0];
/// Dove e' stato disegnato il tasto l'ultima volta (il clic lo cerca li').
static BUTTON: Mutex<[f32; 4]> = Mutex::new(BUTTON_ABOVE);

fn button_rect() -> [f32; 4] {
    BUTTON.lock().map(|b| *b).unwrap_or(BUTTON_ABOVE)
}

pub fn screen_layout() -> Screen {
    Screen {
        width: WIDTH,
        height: HEIGHT,
        slots: (0..54).map(|i| Some([8.0 + (i % 9) as f32 * 18.0, 18.0 + (i / 9) as f32 * 18.0])).collect(),
        inventory_y: 140.0,
        inventory_x: 8.0,
        own_labels: true,
        own_background: true,
        ..Default::default()
    }
}

/// Lo stato del menu aperto: vestito attuale e da quando (orologio del PC, in millisecondi),
/// e quando il proprietario ha premuto il tasto l'ultima volta.
struct MenuState {
    disguised: Option<bool>,
    changed_ms: u64,
    pressed_ms: u64,
}
static MENU: Mutex<MenuState> = Mutex::new(MenuState { disguised: None, changed_ms: 0, pressed_ms: 0 });

const TICK_MS: u64 = 50;

pub fn screen_draw(host: &dyn ClientHost, event: &mut ScreenDrawEvent<'_>) {
    let [ox, oy] = event.origin;
    let now = host.millis();
    let disguised = event.data.first().is_some_and(|d| *d != 0);
    // Quanto e' avanzata la trasformazione (0..1); appena aperto il menu, nessuna animazione.
    let progress = {
        let Ok(mut menu) = MENU.lock() else { return };
        match menu.disguised {
            Some(old) if old == disguised => {}
            Some(_) => {
                menu.disguised = Some(disguised);
                menu.changed_ms = now;
            }
            None => {
                menu.disguised = Some(disguised);
                menu.changed_ms = 0;
            }
        }
        (now.saturating_sub(menu.changed_ms) as f32 / (TRANSFORM_TICKS as u64 * TICK_MS) as f32).min(1.0)
    };
    let draw = &mut *event.draw;

    // Lo sfondo della cassa doppia vanilla: le 6 righe in alto, poi l'inventario.
    let rows_h = 6.0 * 18.0 + 17.0;
    draw.sprite("gui/container/generic_54", [0.0, 0.0, WIDTH, rows_h], [ox, oy, WIDTH, rows_h], None);
    draw.sprite("gui/container/generic_54", [0.0, 126.0, WIDTH, 96.0], [ox, oy + rows_h, WIDTH, 96.0], None);

    // Le caselle Deepsea (la texture e' un blocco di 5x3 caselle, ripetuto). Durante la
    // trasformazione si girano una alla volta, in diagonale dall'angolo in basso a sinistra.
    for i in 0..54 {
        let (col, row) = (i % 9, i / 9);
        let order = (col + (5 - row)) as f32 / 13.0;
        let flipped = progress > order * 0.9;
        let deepsea_here = if flipped { !disguised } else { disguised };
        if !deepsea_here {
            continue;
        }
        let src = [(col % 5) as f32 * 18.0, (row % 3) as f32 * 18.0, 18.0, 18.0];
        let dst = [ox + 7.0 + col as f32 * 18.0, oy + 17.0 + row as f32 * 18.0, 18.0, 18.0];
        draw.sprite("dfh_drooling_feral:gui/deepsea_slots", src, dst, None);
    }

    // I titoli: camuffata si chiama "Chest" come una cassa vera.
    let title_key = if disguised { "container.chest" } else { "block.dfh_drooling_feral.deepsea_chest" };
    let title = host.translate(title_key).unwrap_or_else(|| if disguised { "Chest".into() } else { "Deepsea Chest".into() });
    draw.text(&title, [ox + 8.0, oy + 6.0], 0xFF40_4040, false);
    let inventory = host.translate("container.inventory").unwrap_or_else(|| "Inventory".into());
    draw.text(&inventory, [ox + 8.0, oy + 128.0], 0xFF40_4040, false);

    // Il tasto, solo per il proprietario.
    if !local_is_owner(host) {
        return;
    }
    let ready = button_ready(now);
    let button = if oy >= 24.0 { BUTTON_ABOVE } else { BUTTON_SIDE };
    if let Ok(mut b) = BUTTON.lock() {
        *b = button;
    }
    let rect = [ox + button[0], oy + button[1], button[2], button[3]];
    let mouse = host.cursor();
    let over = mouse[0] >= rect[0] && mouse[0] < rect[0] + rect[2] && mouse[1] >= rect[1] && mouse[1] < rect[1] + rect[3];
    let _ = draw.widget_button(rect, &Text::literal(""), ready, over && ready);
    // L'icona: Deepsea -> la cassa normale (camuffa), camuffata -> la Deepsea (torna com'era).
    let at = [rect[0] + 2.0, rect[1] + 2.0];
    let tint = if ready { None } else { Some(0xFF80_8080) };
    if disguised {
        if let Some(item) = deepsea_item(host) {
            draw.item(item, at, 16.0);
        }
    } else {
        draw.sprite("dfh_drooling_feral:gui/disguise", [0.0, 0.0, 64.0, 64.0], [at[0], at[1], 16.0, 16.0], tint);
    }
}

/// Il tasto si puo' premere? (2 secondi dopo l'ultima pressione.)
fn button_ready(now: u64) -> bool {
    MENU.lock().map(|m| now.saturating_sub(m.pressed_ms) >= COOLDOWN_TICKS as u64 * TICK_MS).unwrap_or(true)
}

fn deepsea_item(host: &dyn ClientHost) -> Option<ItemKey> {
    host.item_key(&Identifier::parse(deepsea::BLOCK).ok()?)
}

/// Un clic sul menu, fuori dalle caselle: se e' sul tasto lo mandiamo al server.
pub fn screen_click(host: &dyn ClientHost, event: &mut ScreenClickEvent<'_>) -> Option<i32> {
    let [x, y] = event.at;
    let b = button_rect();
    let inside = x >= b[0] && x < b[0] + b[2] && y >= b[1] && y < b[1] + b[3];
    if event.right || !inside || !local_is_owner(host) {
        return None;
    }
    let now = host.millis();
    if !button_ready(now) {
        return None;
    }
    if let Ok(mut menu) = MENU.lock() {
        menu.pressed_ms = now;
    }
    let _ = host.play_local_sound(&SoundPlay::ui("minecraft:ui.button.click"), 0);
    Some(BUTTON_DISGUISE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natale() {
        // 25/12/2026 = 20812 giorni dal 1/1/1970.
        assert_eq!(month_day(20_812), (12, 25));
        assert_eq!(month_day(0), (1, 1));
    }

    #[test]
    fn modello_come_quello_vanilla() {
        // Dal modello vanilla: la faccia di sotto del fondo va da (14,19) a (28,33) della texture.
        let bottom = cube([1.0, 0.0, 1.0], [14.0, 10.0, 14.0], [0.0, 19.0]);
        assert_eq!(bottom[0].uv, [14.0, 19.0, 28.0, 33.0]);
        // La serratura, faccia sud: da (4,1) a (6,5).
        let lock = cube([7.0, -2.0, 14.0], [2.0, 4.0, 1.0], [0.0, 0.0]);
        assert_eq!(lock[5].uv, [4.0, 1.0, 6.0, 5.0]);
    }

    #[test]
    fn taglio_di_una_faccia() {
        let side = cube([1.0, 0.0, 1.0], [14.0, 10.0, 14.0], [0.0, 19.0])[5];
        let below = clip(side, Some((f32::NEG_INFINITY, 5.0))).unwrap();
        assert_eq!(below.corners[0][1], 0.0);
        assert_eq!(below.corners[1][1], 5.0);
        assert_eq!(below.uv[1], 33.0);
        assert_eq!(below.uv[3], 38.0);
        assert!(clip(side, Some((10.0, f32::INFINITY))).is_none());
        let top = cube([1.0, 0.0, 1.0], [14.0, 10.0, 14.0], [0.0, 19.0])[1];
        assert!(clip(top, Some((f32::NEG_INFINITY, 5.0))).is_none());
        assert!(clip(top, Some((5.0, f32::INFINITY))).is_some());
    }

    #[test]
    fn coperchio() {
        assert_eq!(lid_angle(0.0), 0.0);
        assert!((lid_angle(1.0) + std::f32::consts::FRAC_PI_2).abs() < 1e-6);
    }
}
