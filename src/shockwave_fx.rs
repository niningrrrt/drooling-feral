//! Shockwave Grenade (lato CLIENT): tutto quello che si VEDE.
//! - l'arco di mira tratteggiato viola-bianco, con il mirino rotondo dove cadra';
//! - il cubetto della granata (6x6x6 pixel) con la sua texture, che gira mentre vola;
//! - all'esplosione la cupola viola-rosa che si allarga e sparisce, i due anelli sul terreno e il
//!   tremolio della visuale per chi e' nel raggio.
//!
//! Il server ci avvisa con un messaggio (`on_message`) quando una granata atterra o esplode.

use std::sync::Mutex;
use std::time::Instant;

use mod_api::*;

use crate::shockwave::{self, DRAG, GRAVITY, GRENADE, POWER, RADIUS, SIZE};

/// Un'esplosione da disegnare: dove, su che superficie e quando e' cominciata.
struct Blast {
    center: [f64; 3],
    normal: [f64; 3],
    start: Instant,
}
static BLASTS: Mutex<Vec<Blast>> = Mutex::new(Vec::new());

/// Le granate gia' ferme sulla superficie (smettono di girare).
static LANDED: Mutex<Vec<(u32, Instant)>> = Mutex::new(Vec::new());

/// Il tremolio in corso: quando e' cominciato e quanto e' forte (0..1).
static SHAKE: Mutex<Option<(Instant, f32)>> = Mutex::new(None);

/// Quanto durano gli effetti, in secondi.
const DOME_GROW: f32 = 0.12;
const DOME_FADE: f32 = 0.40;
const RINGS_TIME: f32 = 1.0;
const SHAKE_TIME: f32 = 0.45;

// ============================================================================ messaggi dal server

/// Il server ci dice `[tipo, x, y, z, nx, ny, nz, id]`: 0 = atterrata, 1 = esplosa.
pub fn on_message(host: Option<&dyn ClientHost>, data: &[f64]) {
    let [kind, x, y, z, nx, ny, nz, id] = data else { return };
    let now = Instant::now();
    if *kind == 0.0 {
        if let Ok(mut landed) = LANDED.lock() {
            landed.retain(|(_, t)| t.elapsed().as_secs() < 10);
            landed.push((*id as u32, now));
        }
        return;
    }
    let center = [*x, *y, *z];
    if let Ok(mut blasts) = BLASTS.lock() {
        blasts.push(Blast { center, normal: [*nx, *ny, *nz], start: now });
    }
    // Tremolio solo per chi e' nel raggio (un po' di piu', per sentirlo arrivare).
    let me = host.and_then(|h| h.local_player().and_then(|p| p.entity().position(h)));
    if let Some(p) = me {
        let d = ((p[0] - x).powi(2) + (p[1] - y).powi(2) + (p[2] - z).powi(2)).sqrt();
        if d <= RADIUS + 2.0 {
            let strength = (1.0 - d / (RADIUS + 2.0)) as f32 * 0.6 + 0.4;
            if let Ok(mut shake) = SHAKE.lock() {
                *shake = Some((now, strength));
            }
        }
    }
}

// ============================================================================ il modello

/// Disegna la granata: un cubetto di 6 pixel con la texture del modello (faccia per faccia come
/// l'ha disegnata Blockbench, su un foglio 128x128 a partire da (0, 52)).
pub struct GrenadeRenderer;

const TEXTURE: &str = "dfh_drooling_feral:entity/shockwave_grenade";

/// Le coordinate della texture si danno "su 16": il foglio e' 128 pixel, quindi 1 = 8 pixel.
fn uv(x: f32, y: f32, w: f32, h: f32) -> [f32; 4] {
    let k = 16.0 / 128.0;
    [x * k, y * k, (x + w) * k, (y + h) * k]
}

impl EntityRenderer for GrenadeRenderer {
    fn submit(&self, entity: &EntityRenderState, draw: &mut dyn BlockEntityDrawContext) -> Result<(), String> {
        let landed = LANDED.lock().map(|l| l.iter().any(|(id, _)| *id == entity.id)).unwrap_or(false);
        // Il centro del cubetto e' mezzo lato sopra la posizione dell'entita'.
        draw.translate([0.0, (SIZE / 2.0) as f32, 0.0]);
        if !landed {
            // In volo gira su se stessa.
            draw.rotate_about([0.0, 1.0, 0.0], entity.age * 18.0, [0.0; 3]);
            draw.rotate_about([1.0, 0.0, 0.0], entity.age * 11.0, [0.0; 3]);
        }
        // Box UV di Blockbench per un cubo 6x6x6 in (0, 52): sopra, sotto, poi i quattro lati.
        let (u, v, s) = (0.0, 52.0, 6.0);
        let face = |r: [f32; 4]| Some(CubeFace::new(TEXTURE).with_uv(r));
        let faces = [
            face(uv(u + 2.0 * s, v, s, s)),       // giu'
            face(uv(u + s, v, s, s)),             // su
            face(uv(u + s, v + s, s, s)),         // nord
            face(uv(u + 3.0 * s, v + s, s, s)),   // sud
            face(uv(u + 2.0 * s, v + s, s, s)),   // ovest
            face(uv(u, v + s, s, s)),             // est
        ];
        let h = 3.0;
        draw.cube([-h, -h, -h], [h, h, h], faces, 0xFF_FFFF);
        Ok(())
    }
}

// ============================================================================ disegno nel mondo

pub fn render_level_stage(host: &dyn ClientHost, event: &mut RenderLevelStageEvent<'_>) {
    if !matches!(event.stage, RenderLevelStage::AfterTranslucentBlocks) {
        return;
    }
    let mut lines = Vec::new();
    let mut quads = Vec::new();
    aim_preview(host, event.view.camera, &mut lines);
    blasts(&mut quads, &mut lines);
    if !quads.is_empty() {
        let _ = event.draw.quads(&quads);
    }
    if !lines.is_empty() {
        let _ = event.draw.lines(&lines);
    }
}

/// Colori (0xAARRGGBB).
const VIOLET: u32 = 0xFFB84DFF;
const WHITE: u32 = 0xFFFFFFFF;

/// L'arco di mira, se il giocatore di questo PC sta caricando una granata.
fn aim_preview(host: &dyn ClientHost, camera: [f64; 3], lines: &mut Vec<WorldLine>) {
    let Some(path) = predict(host, camera) else { return };
    let (points, hit) = path;
    // Tratteggio che "scorre" verso il punto d'arrivo: trattini di 0,4 blocchi, spazi di 0,25.
    let (dash, gap) = (0.4, 0.25);
    let period = dash + gap;
    let phase = (now_secs() * 1.6) % period;
    let mut walked = -phase;
    let mut index = 0u32;
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let len = dist(a, b);
        if len < 1e-6 {
            continue;
        }
        // Spezzoni del segmento a-b che cadono dentro un trattino.
        let mut t = 0.0;
        while t < len {
            let pos_in_period = (walked + t).rem_euclid(period);
            let (on, left) = if pos_in_period < dash { (true, dash - pos_in_period) } else { (false, period - pos_in_period) };
            let step = left.min(len - t).max(1e-4);
            if on {
                let p = lerp(a, b, t / len);
                let q = lerp(a, b, (t + step) / len);
                let n = ((walked + t + phase) / period).floor() as u32;
                let color = if n % 2 == 0 { VIOLET } else { WHITE };
                lines.push(WorldLine::new(p, q, color, 4.0, WorldDepth::Tested));
            }
            t += step;
        }
        walked += len;
        index += 1;
    }
    let _ = index;
    if let Some((at, normal)) = hit {
        target_marker(at, normal, lines);
    }
}

/// Il mirino rotondo sulla superficie dove cadra' la granata, che "respira" piano.
fn target_marker(at: [f64; 3], normal: [f64; 3], lines: &mut Vec<WorldLine>) {
    let (u, v) = shockwave::plane_axes(normal);
    let base = [at[0] + normal[0] * 0.02, at[1] + normal[1] * 0.02, at[2] + normal[2] * 0.02];
    let pulse = 1.0 + 0.08 * (now_secs() * 6.0).sin();
    for (radius, color, width) in [(0.45 * pulse, VIOLET, 3.5), (0.12, WHITE, 3.0)] {
        let segments = 32;
        for i in 0..segments {
            let a0 = i as f64 / segments as f64 * std::f64::consts::TAU;
            let a1 = (i + 1) as f64 / segments as f64 * std::f64::consts::TAU;
            let point = |a: f64| {
                let (s, c) = a.sin_cos();
                [
                    base[0] + (u[0] * c + v[0] * s) * radius,
                    base[1] + (u[1] * c + v[1] * s) * radius,
                    base[2] + (u[2] * c + v[2] * s) * radius,
                ]
            };
            lines.push(WorldLine::new(point(a0), point(a1), color, width, WorldDepth::Tested));
        }
    }
}

/// Il percorso che fara' la granata se la lanci adesso: i punti tick per tick e, se tocca un blocco,
/// il punto e la normale della faccia. Stessa fisica del server: gravita', poi attrito, poi movimento.
fn predict(host: &dyn ClientHost, camera: [f64; 3]) -> Option<(Vec<[f64; 3]>, Option<([f64; 3], [f64; 3])>)> {
    let player = host.local_player()?;
    let entity = player.entity();
    let living = host.living(entity)?;
    let hand = living.used_item_hand(host)?;
    if living.hand_item(host, hand)?.item().id(host) != GRENADE {
        return None;
    }
    let level = entity.level(host)?;
    let eye = entity.eye_position(host)?;
    // In prima persona partiamo dalla telecamera (gia' interpolata: l'arco non scatta mentre cammini).
    let origin = if dist(eye, camera) < 0.6 { camera } else { eye };
    let look = entity.view_vector(host)?;
    let moving = entity.velocity(host).unwrap_or([0.0; 3]);
    let airborne = entity.on_ground(host) != Some(true);
    let mut pos = [origin[0], origin[1] - 0.1, origin[2]];
    let mut vel = [
        look[0] * POWER + moving[0],
        look[1] * POWER + if airborne { moving[1] } else { 0.0 },
        look[2] * POWER + moving[2],
    ];
    let mut points = vec![pos];
    for _ in 0..200 {
        vel[1] -= GRAVITY;
        vel = [vel[0] * DRAG, vel[1] * DRAG, vel[2] * DRAG];
        let next = [pos[0] + vel[0], pos[1] + vel[1], pos[2] + vel[2]];
        if let Some(hit) = level.clip(host, pos, next, ClipBlock::Collider, ClipFluid::None) {
            if !hit.miss {
                points.push(hit.location);
                return Some((points, Some((hit.location, face_normal(hit.face)))));
            }
        }
        pos = next;
        points.push(pos);
        if pos[1] < -128.0 {
            break;
        }
    }
    Some((points, None))
}

fn face_normal(face: BlockFace) -> [f64; 3] {
    match face {
        BlockFace::Down => [0.0, -1.0, 0.0],
        BlockFace::Up => [0.0, 1.0, 0.0],
        BlockFace::North => [0.0, 0.0, -1.0],
        BlockFace::South => [0.0, 0.0, 1.0],
        BlockFace::West => [-1.0, 0.0, 0.0],
        _ => [1.0, 0.0, 0.0],
    }
}

/// Cupola e anelli delle esplosioni recenti.
fn blasts(quads: &mut Vec<WorldQuad>, lines: &mut Vec<WorldLine>) {
    let Ok(mut blasts) = BLASTS.lock() else { return };
    blasts.retain(|b| b.start.elapsed().as_secs_f32() < RINGS_TIME.max(DOME_GROW + DOME_FADE));
    for b in blasts.iter() {
        let t = b.start.elapsed().as_secs_f32();
        dome(b, t, quads);
        rings(b, t, quads);
    }
    let _ = lines;
}

/// La cupola: si allarga in fretta fino al raggio, poi sparisce in 0,4 secondi.
fn dome(b: &Blast, t: f32, quads: &mut Vec<WorldQuad>) {
    if t > DOME_GROW + DOME_FADE {
        return;
    }
    let grow = (t / DOME_GROW).min(1.0);
    let radius = RADIUS * f64::from(1.0 - (1.0 - grow).powi(3));
    let fade = if t < DOME_GROW { 1.0 } else { 1.0 - (t - DOME_GROW) / DOME_FADE };
    let (u, v) = shockwave::plane_axes(b.normal);
    let n = b.normal;
    let (rings, slices) = (9, 28);
    let point = |lat: f64, lon: f64| {
        // lat 0 = bordo sulla superficie, pi/2 = cima.
        let (sl, cl) = lat.sin_cos();
        let (so, co) = lon.sin_cos();
        let dir = [
            (u[0] * co + v[0] * so) * cl + n[0] * sl,
            (u[1] * co + v[1] * so) * cl + n[1] * sl,
            (u[2] * co + v[2] * so) * cl + n[2] * sl,
        ];
        [b.center[0] + dir[0] * radius, b.center[1] + dir[1] * radius, b.center[2] + dir[2] * radius]
    };
    for i in 0..rings {
        let lat0 = i as f64 / rings as f64 * std::f64::consts::FRAC_PI_2;
        let lat1 = (i + 1) as f64 / rings as f64 * std::f64::consts::FRAC_PI_2;
        // Dal rosa neon al bordo al viola in cima, piu' trasparente in alto.
        let k = i as f32 / rings as f32;
        let alpha = ((0.42 - 0.22 * k) * fade).clamp(0.0, 1.0);
        let color = argb(alpha, mix([1.0, 0.31, 0.85], [0.62, 0.22, 1.0], k));
        for j in 0..slices {
            let lon0 = j as f64 / slices as f64 * std::f64::consts::TAU;
            let lon1 = (j + 1) as f64 / slices as f64 * std::f64::consts::TAU;
            let corners = [point(lat0, lon0), point(lat0, lon1), point(lat1, lon1), point(lat1, lon0)];
            quads.push(WorldQuad::new(corners, color, WorldDepth::Tested));
            // Anche dall'interno (chi e' dentro la cupola la vede).
            let back = [corners[3], corners[2], corners[1], corners[0]];
            quads.push(WorldQuad::new(back, color, WorldDepth::Tested));
        }
    }
}

/// I due anelli luminosi sul terreno: si aprono in 0,2 secondi e si spengono entro 1 secondo.
fn rings(b: &Blast, t: f32, quads: &mut Vec<WorldQuad>) {
    if t > RINGS_TIME {
        return;
    }
    let open = 1.0 - (1.0 - (t / 0.2).min(1.0)).powi(2);
    let fade = (1.0 - t / RINGS_TIME).powf(1.4);
    let (u, v) = shockwave::plane_axes(b.normal);
    let n = b.normal;
    let base = [b.center[0] - n[0] * (SIZE / 2.0 - 0.03), b.center[1] - n[1] * (SIZE / 2.0 - 0.03), b.center[2] - n[2] * (SIZE / 2.0 - 0.03)];
    for (radius, width, rgb) in [(RADIUS * 0.45, 0.22, [0.72, 0.30, 1.0]), (RADIUS * 0.85, 0.28, [1.0, 0.35, 0.85])] {
        let r_out = radius * f64::from(open);
        let r_in = (r_out - width).max(0.0);
        let color = argb(0.85 * fade, rgb);
        let segments = 48;
        for i in 0..segments {
            let a0 = i as f64 / segments as f64 * std::f64::consts::TAU;
            let a1 = (i + 1) as f64 / segments as f64 * std::f64::consts::TAU;
            let at = |a: f64, r: f64| {
                let (s, c) = a.sin_cos();
                [base[0] + (u[0] * c + v[0] * s) * r, base[1] + (u[1] * c + v[1] * s) * r, base[2] + (u[2] * c + v[2] * s) * r]
            };
            let corners = [at(a0, r_in), at(a0, r_out), at(a1, r_out), at(a1, r_in)];
            quads.push(WorldQuad::new(corners, color, WorldDepth::Tested));
            quads.push(WorldQuad::new([corners[3], corners[2], corners[1], corners[0]], color, WorldDepth::Tested));
        }
    }
}

// ============================================================================ tremolio

/// Il tremolio della visuale: forte all'inizio, poi si calma in meno di mezzo secondo.
pub fn camera_shake(event: &mut CameraShakeEvent<'_>) {
    let Ok(mut shake) = SHAKE.lock() else { return };
    let Some((start, strength)) = *shake else { return };
    let t = start.elapsed().as_secs_f32();
    if t > SHAKE_TIME {
        *shake = None;
        return;
    }
    let amp = strength * (1.0 - t / SHAKE_TIME).powi(2);
    event.shake.pitch += amp * 2.2 * (t * 57.0).sin();
    event.shake.yaw += amp * 1.6 * (t * 43.0 + 1.3).sin();
    event.shake.roll += amp * 1.4 * (t * 37.0 + 2.1).sin();
    event.shake.offset[1] += amp * 0.06 * (t * 61.0).sin();
}

// ============================================================================ piccoli aiuti

fn now_secs() -> f64 {
    use std::sync::OnceLock;
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn lerp(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// Opacita' (0..1) e colore RGB (0..1) -> 0xAARRGGBB.
fn argb(alpha: f32, rgb: [f32; 3]) -> u32 {
    let c = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u32;
    (c(alpha) << 24) | (c(rgb[0]) << 16) | (c(rgb[1]) << 8) | c(rgb[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colori() {
        assert_eq!(argb(1.0, [1.0, 0.0, 0.0]), 0xFFFF0000);
        assert_eq!(argb(0.0, [1.0, 1.0, 1.0]), 0x00FFFFFF);
    }

    #[test]
    fn uv_del_foglio_128() {
        assert_eq!(uv(0.0, 52.0, 6.0, 6.0), [0.0, 6.5, 0.75, 7.25]);
    }
}
