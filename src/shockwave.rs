//! Shockwave Grenade (lato SERVER e oggetto). Si ottiene solo con il comando `/shockwave`.
//!
//! Come funziona, passo per passo:
//! 1. **Mira**: tieni premuto il tasto destro con la granata. L'oggetto "si usa nel tempo" come un
//!    arco (`use_duration` = 72000 tick) con la posa del tridente; il client disegna l'arco
//!    (`shockwave_fx.rs`).
//! 2. **Lancio**: quando lasci il tasto (`release_using`) il server crea il proiettile, con la stessa
//!    fisica di una palla di neve (gravita' 0,03 a tick, attrito 0,99), e suona `shockwave_launch`.
//! 3. **Atterraggio**: al primo blocco o entita' toccata (`projectile_impact`) annulliamo l'impatto
//!    vanilla (niente rimbalzo, niente "si rompe"): la granata si ferma li', attaccata alla superficie,
//!    e suona `shockwave_land`.
//! 4. **Esplosione**: esattamente 10 tick (0,5 s) dopo, suona `shockwave_explode` (forte come una
//!    TNT), tutte le entita' nel raggio vengono spinte in fuori e in alto e non prendono danno da
//!    caduta fino a quando toccano terra o acqua. Nessun blocco si rompe e nessuno prende danno.
//!
//! I client vedono cupola, anelli e tremolio grazie a un messaggio di rete (`Blast`).

use std::sync::{Arc, Mutex, OnceLock};

use mod_api::*;

use crate::shockwave_fx;

/// L'oggetto che il giocatore tiene in mano.
pub const GRENADE: &str = "dfh_drooling_feral:shockwave_grenade";
/// L'oggetto "nascosto" che il proiettile si porta dietro (serve al tipo di entita').
const PROJECTILE_ITEM: &str = "dfh_drooling_feral:shockwave_projectile";
/// Il tipo di entita' del proiettile (`data/.../horizon/entity_type/shockwave_grenade.json`).
pub const ENTITY: &str = "dfh_drooling_feral:shockwave_grenade";

const SOUND_LAUNCH: &str = "dfh_drooling_feral:shockwave_launch";
const SOUND_LAND: &str = "dfh_drooling_feral:shockwave_land";
const SOUND_EXPLODE: &str = "dfh_drooling_feral:shockwave_explode";

/// Velocita' del lancio (blocchi per tick): quella della palla di neve e della perla.
pub const POWER: f64 = 1.5;
/// Gravita' e attrito dei proiettili lanciati (`ThrowableProjectile`): servono anche all'arco.
pub const GRAVITY: f64 = 0.03;
pub const DRAG: f64 = 0.99;
/// Da quando atterra a quando esplode: 10 tick = 0,5 secondi esatti.
const FUSE_TICKS: u32 = 10;
/// Raggio dell'onda d'urto, in blocchi.
pub const RADIUS: f64 = 6.0;
/// Lato del cubetto della granata: 6 pixel su 16.
pub const SIZE: f64 = 6.0 / 16.0;
/// Spinta: velocita' in orizzontale e in verticale (blocchi per tick).
const PUSH_OUT: f64 = 2.0;
const PUSH_UP: f64 = 1.25;
const PUSH_UP_EXTRA: f64 = 0.45;
/// Volume dell'esplosione: 4 come la TNT (si sente fino a 64 blocchi).
const EXPLODE_VOLUME: f32 = 4.0;
/// Fino a che distanza i giocatori ricevono il messaggio per gli effetti visivi.
const FX_RANGE: f64 = 96.0;

/// Le chiavi che il gioco ci da' alla registrazione.
struct Keys {
    grenade: ItemKey,
    projectile_item: ItemKey,
    portal: ParticleKey,
    dust: ParticleKey,
}
static KEYS: OnceLock<Keys> = OnceLock::new();

/// Il messaggio server -> client: `[tipo, x, y, z, nx, ny, nz, id]` (tipo 0 = atterrata, 1 = esplosa;
/// n = la normale della superficie; id = l'entita' della granata).
static BLAST: OnceLock<ToClient<Vec<f64>>> = OnceLock::new();

/// Una granata ferma sulla superficie che aspetta di esplodere.
struct Armed {
    projectile: u32,
    dimension: String,
    /// Il centro del cubetto e la normale della superficie toccata.
    center: [f64; 3],
    normal: [f64; 3],
    ticks: u32,
}
static ARMED: Mutex<Vec<Armed>> = Mutex::new(Vec::new());

/// Le entita' lanciate in aria: niente danno da caduta fino al primo contatto con terra o acqua.
struct Launched {
    entity: u32,
    ticks: u32,
    /// Quando ha toccato terra la prima volta. In singleplayer client e server sentono la stessa caduta
    /// (stesso programma, stessa lista): la teniamo ancora un attimo cosi' la annullano entrambi.
    landed: Option<std::time::Instant>,
}
static LAUNCHED: Mutex<Vec<Launched>> = Mutex::new(Vec::new());

/// Chi ha scritto `/shockwave`: la granata gliela diamo al tick dopo (dentro l'hook dei comandi la
/// lista dei giocatori del server e' occupata).
static GIVE_TO: Mutex<Vec<u128>> = Mutex::new(Vec::new());

// ============================================================================ registrazione

pub fn register(r: &mut dyn Registrar) {
    let keys = Keys {
        grenade: r.item_key(GRENADE),
        projectile_item: r.item_key(PROJECTILE_ITEM),
        portal: r.particle_key("minecraft:portal"),
        dust: r.particle_key("minecraft:dust"),
    };
    let grenade = keys.grenade;
    let _ = KEYS.set(keys);
    r.attach_item_part(grenade, "dfh_drooling_feral:shockwave", Arc::new(GrenadePart));
    let token = r
        .payload_handlers()
        .registrar("1")
        .optional()
        .play_to_client_typed::<Vec<f64>>(PayloadId("dfh_drooling_feral:shockwave".into()), |data, cx| {
            // Gira sul CLIENT quando arriva il messaggio.
            let host: Option<&dyn ClientHost> = cx.client_host().ok().map(|h| &*h);
            shockwave_fx::on_message(host, &data);
            Ok(())
        });
    let _ = BLAST.set(token);
}

/// Il "pezzo" attaccato all'oggetto granata: lo rende un oggetto da caricare (come l'arco) e lo lancia
/// quando lasci il tasto.
///
/// CONCETTO RUST - trait: `ItemPart` e' un elenco di metodi che il gioco sa chiamare. Noi scriviamo
/// solo quelli che ci servono; gli altri hanno gia' una versione "non fare niente".
struct GrenadePart;

#[mod_api::horizon_part]
impl ItemPart for GrenadePart {
    fn use_duration(&self, _host: &dyn Host, event: &mut UseDurationEvent<'_>) {
        // 72000 tick (un'ora) come l'arco: in pratica "finche' tieni premuto".
        event.duration = 72_000;
    }

    fn use_animation(&self, _host: &dyn ClientHost, event: &mut UseAnimationEvent<'_>) {
        // Il braccio alzato del tridente: la posa di chi sta per lanciare.
        *event.animation = UseAnimation::Trident;
    }

    fn release_using(&self, host: HostSide, event: &mut ReleaseUsingEvent<'_>) {
        // CONCETTO RUST - `match` su un enum: il gioco ci dice da che lato gira l'hook. Il lancio vero
        // lo fa solo il server; il client mostra gia' l'animazione per conto suo.
        if let HostSide::Server(host) = host {
            // `entity` e' None quando a lasciare il tasto e' un GIOCATORE: allora e' quello "attivo"
            // (il gioco ha messo il suo stato al posto giusto per questa chiamata).
            let thrower = match event.entity {
                Some(id) => host.entity(id as u32),
                None => host.players().acting_player().map(|p| p.entity()),
            };
            if let Some(entity) = thrower {
                if throw(host, entity) {
                    event.used = true;
                }
            }
        }
    }
}

// ============================================================================ lancio

/// Lancia una granata da `entity` (un giocatore) e ne toglie una dalla mano.
fn throw(host: &mut dyn ServerHost, entity: EntityRef) -> bool {
    let Some(keys) = KEYS.get() else { return false };
    let Some(living) = host.living(entity) else { return false };
    let Ok(kind) = Identifier::parse(ENTITY) else { return false };
    let Some(stack) = ItemStack::new(keys.projectile_item, 1) else { return false };
    // Inaccuratezza 0: la granata va ESATTAMENTE dove mostra l'arco.
    if host.spawn_projectile_from_rotation(living, &kind, &stack, 0.0, POWER as f32, 0.0).is_none() {
        return false;
    }
    if let (Some(level), Some(eye)) = (entity.level(host), entity.eye_position(host)) {
        let _ = level.play_sound(host, SOUND_LAUNCH, eye, SoundSource::Players, 1.0, 1.0);
    }
    let hand = living.used_item_hand(host).unwrap_or(Hand::Main);
    let _ = living.swing(host, hand, true);
    let creative = entity.uuid(host).and_then(|u| host.player(u)).and_then(|p| p.is_creative(host)) == Some(true);
    if !creative {
        if let Some(held) = living.hand_item(host, hand) {
            if held.item().id(host) == GRENADE {
                let _ = living.set_hand_item(host, hand, held.shrink(1));
            }
        }
    }
    true
}

// ============================================================================ impatto

/// Al gioco diciamo che ci interessano gli impatti dei proiettili.
pub fn hears_impacts(event: &mut HearsProjectileImpactsEvent) {
    event.hears = true;
}

/// Un proiettile ha toccato qualcosa: se e' una nostra granata la fermiamo li'.
pub fn impact(host: &mut dyn ServerHost, event: &mut ProjectileImpactEvent<'_>) -> Flow {
    if event.kind != ENTITY {
        return Flow::Continue;
    }
    let Ok(mut armed) = ARMED.lock() else { return Flow::Cancel };
    if armed.iter().any(|a| a.projectile == event.projectile) {
        // Gia' ferma: un'entita' che le passa sopra non la "rifa'" atterrare.
        return Flow::Cancel;
    }
    // La normale della superficie: la faccia del blocco, oppure "in su" se ha preso un'entita'.
    let normal = if event.entity.is_some() {
        [0.0, 1.0, 0.0]
    } else {
        [f64::from(event.face[0]), f64::from(event.face[1]), f64::from(event.face[2])]
    };
    let center = anchor_center(event.at, normal);
    if let Some(level) = host.level(event.dimension) {
        let _ = level.play_sound(host, SOUND_LAND, center, SoundSource::Neutral, 1.0, 1.0);
    }
    // ATTENZIONE: qui NON fermiamo il proiettile. Quando un impatto viene annullato il gioco rifa' il
    // movimento di quel tick; lo inchiodiamo dopo, in `server_tick` (`hold`).
    armed.push(Armed { projectile: event.projectile, dimension: event.dimension.to_string(), center, normal, ticks: 0 });
    drop(armed);
    broadcast(host, event.dimension, [0.0, center[0], center[1], center[2], normal[0], normal[1], normal[2], f64::from(event.projectile)]);
    Flow::Cancel
}

/// Il centro del cubetto appoggiato sulla superficie: mezzo lato fuori dal punto toccato.
pub fn anchor_center(at: [f64; 3], normal: [f64; 3]) -> [f64; 3] {
    let half = SIZE / 2.0 + 0.001;
    [at[0] + normal[0] * half, at[1] + normal[1] * half, at[2] + normal[2] * half]
}

// ============================================================================ ogni tick

/// Fine di ogni tick del server: le micce, chi e' ancora in volo e le granate da dare.
pub fn server_tick(host: &mut dyn ServerHost) {
    give_pending(host);
    let ready: Vec<Armed> = {
        let Ok(mut armed) = ARMED.lock() else { return };
        for a in armed.iter_mut() {
            a.ticks += 1;
            hold(host, a);
        }
        // CONCETTO RUST - `extract_if` non c'e' ancora su Vec stabile: separiamo a mano.
        let (ready, waiting): (Vec<Armed>, Vec<Armed>) = armed.drain(..).partition(|a| a.ticks >= FUSE_TICKS);
        *armed = waiting;
        ready
    };
    for a in ready {
        explode(host, &a);
    }
    tick_launched(host);
}

/// Tiene la granata atterrata inchiodata alla superficie: niente gravita', niente velocita', al suo posto.
fn hold(host: &mut dyn ServerHost, a: &Armed) {
    let Some(projectile) = host.entity(a.projectile) else {
        return;
    };
    // La posizione di un'entita' e' il punto in basso al centro: il cubetto ci sta sopra.
    let feet = [a.center[0], a.center[1] - SIZE / 2.0, a.center[2]];
    let _ = projectile.set_no_gravity(host, true);
    let _ = projectile.set_velocity(host, [0.0; 3]);
    let _ = projectile.teleport_to(host, feet, None);
}

fn give_pending(host: &mut dyn ServerHost) {
    let pending: Vec<u128> = match GIVE_TO.lock() {
        Ok(mut list) if !list.is_empty() => list.drain(..).collect(),
        _ => return,
    };
    let Some(keys) = KEYS.get() else { return };
    for uuid in pending {
        let Some(player) = host.player(uuid) else { continue };
        if let Some(stack) = ItemStack::new(keys.grenade, 1) {
            let _ = player.give_stack(host, stack);
        }
    }
}

// ============================================================================ esplosione

fn explode(host: &mut dyn ServerHost, a: &Armed) {
    if let Some(projectile) = host.entity(a.projectile) {
        let _ = projectile.discard(host);
    }
    let Some(level) = host.level(&a.dimension) else { return };
    let c = a.center;
    let _ = level.play_sound(host, SOUND_EXPLODE, c, SoundSource::Blocks, EXPLODE_VOLUME, 1.0);
    particles(host, level, c, a.normal);

    // Tutte le entita' nel raggio: spinta in fuori e in alto.
    let min = [c[0] - RADIUS, c[1] - RADIUS, c[2] - RADIUS];
    let max = [c[0] + RADIUS, c[1] + RADIUS, c[2] + RADIUS];
    let entities = level.entities_in(host, min, max).unwrap_or_default();
    let mut launched = Vec::new();
    for entity in entities {
        if entity.spectator(host) == Some(true) {
            continue;
        }
        let kind = entity.kind(host).map(|k| k.id(host)).unwrap_or_default();
        if kind == ENTITY {
            continue;
        }
        let Some([lo, hi]) = entity.bounding_box(host) else { continue };
        let middle = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
        let Some(velocity) = push_velocity(c, middle) else { continue };
        // Un giocatore lo muove il SUO client: il server gli manda la nuova velocita' (come un'esplosione).
        // Tutto il resto (mob, oggetti a terra) lo muove direttamente il server.
        let player = if kind == "minecraft:player" { entity.uuid(host).and_then(|u| host.player(u)) } else { None };
        let _ = match player {
            Some(player) => player.set_velocity(host, velocity),
            None => entity.set_velocity(host, velocity),
        };
        let _ = entity.reset_fall_distance(host);
        launched.push(entity.id());
    }
    if let Ok(mut list) = LAUNCHED.lock() {
        list.retain(|l| !launched.contains(&l.entity));
        list.extend(launched.into_iter().map(|entity| Launched { entity, ticks: 0, landed: None }));
    }
    broadcast(host, &a.dimension, [1.0, c[0], c[1], c[2], a.normal[0], a.normal[1], a.normal[2], f64::from(a.projectile)]);
}

/// La spinta per un'entita' con il centro in `target`, dall'esplosione in `center`; `None` fuori raggio.
///
/// La direzione dipende dall'angolo tra l'esplosione e l'entita': chi sta di lato vola lontano, chi
/// sta proprio sopra va soprattutto in alto. La forza e' la stessa in tutto il raggio, come su Fortnite.
pub fn push_velocity(center: [f64; 3], target: [f64; 3]) -> Option<[f64; 3]> {
    let d = [target[0] - center[0], target[1] - center[1], target[2] - center[2]];
    let distance = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if distance > RADIUS {
        return None;
    }
    let flat = (d[0] * d[0] + d[2] * d[2]).sqrt();
    if distance < 1e-3 || flat < 1e-3 {
        return Some([0.0, PUSH_UP + PUSH_UP_EXTRA, 0.0]);
    }
    // Quanto e' "di lato" (1) o "sopra" (0) rispetto all'esplosione.
    let side = flat / distance;
    let up = (d[1] / distance).max(0.0);
    let out = PUSH_OUT * side;
    Some([d[0] / flat * out, PUSH_UP + PUSH_UP_EXTRA * up, d[2] / flat * out])
}

/// Particelle: portale viola e polvere viola/rosa su due anelli attorno al punto.
fn particles(host: &mut dyn ServerHost, level: LevelRef, c: [f64; 3], normal: [f64; 3]) {
    let Some(keys) = KEYS.get() else { return };
    let portal = ParticleOptions::simple(keys.portal);
    let _ = level.send_particles(host, &portal, None, c, [1.5, 1.0, 1.5], 1.2, 140);
    let (u, v) = plane_axes(normal);
    for (ring, (radius, color)) in [(RADIUS * 0.45, [0.72, 0.25, 1.0, 1.0]), (RADIUS * 0.85, [1.0, 0.35, 0.85, 1.0])].into_iter().enumerate() {
        let mut dust = ParticleOptions::simple(keys.dust);
        dust.color = color;
        dust.scale = 1.6;
        let points = 28 + ring * 12;
        for i in 0..points {
            let angle = i as f64 / points as f64 * std::f64::consts::TAU;
            let (s, k) = angle.sin_cos();
            let at = [
                c[0] + (u[0] * k + v[0] * s) * radius,
                c[1] + (u[1] * k + v[1] * s) * radius,
                c[2] + (u[2] * k + v[2] * s) * radius,
            ];
            let _ = level.send_particles(host, &dust, None, at, [0.05, 0.05, 0.05], 0.0, 2);
        }
    }
}

/// Due direzioni perpendicolari tra loro e alla normale: il "piano" della superficie.
pub fn plane_axes(n: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    // Un vettore qualsiasi non parallelo alla normale.
    let helper = if n[1].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let u = normalize(cross(helper, n));
    let v = cross(n, u);
    (u, v)
}

pub fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn normalize(a: [f64; 3]) -> [f64; 3] {
    let len = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    if len < 1e-9 { [0.0, 1.0, 0.0] } else { [a[0] / len, a[1] / len, a[2] / len] }
}

/// Manda il messaggio degli effetti a chi e' nella stessa dimensione e abbastanza vicino.
fn broadcast(host: &mut dyn ServerHost, dimension: &str, data: [f64; 8]) {
    let Some(token) = BLAST.get() else { return };
    let message = data.to_vec();
    for player in host.players().server_players() {
        let same = player.dimension(host).map(|d| d.to_string()).as_deref() == Some(dimension);
        let near = player
            .entity()
            .position(host)
            .is_some_and(|p| (p[0] - data[1]).powi(2) + (p[1] - data[2]).powi(2) + (p[2] - data[3]).powi(2) < FX_RANGE * FX_RANGE);
        if same && near {
            let _ = token.send(host, player, &message);
        }
    }
}

// ============================================================================ niente danno da caduta

/// Chi e' stato lanciato non si fa male cadendo: annulliamo la caduta (esce dalla lista poco dopo, in `tick_launched`).
pub fn living_fall(event: &mut LivingFallEvent<'_>) -> Flow {
    let Ok(mut list) = LAUNCHED.lock() else { return Flow::Continue };
    let Some(l) = list.iter_mut().find(|l| l.entity == event.entity) else { return Flow::Continue };
    l.landed.get_or_insert_with(std::time::Instant::now);
    Flow::Cancel
}

/// Chi tocca l'acqua (o e' tornato a terra senza "cadere") esce dalla lista.
fn tick_launched(host: &mut dyn ServerHost) {
    let Ok(mut list) = LAUNCHED.lock() else { return };
    if list.is_empty() {
        return;
    }
    list.retain_mut(|l| {
        l.ticks += 1;
        let Some(entity) = host.entity(l.entity) else { return false };
        if entity.is_in_water(host) == Some(true) {
            return false;
        }
        // Atterrato da piu' di un secondo: il primo contatto e' gia' avvenuto, si torna normali.
        let done = l.landed.is_some_and(|t| t.elapsed().as_secs_f32() > 1.0);
        !done && l.ticks < 20 * 60
    });
}

// ============================================================================ comando segreto

/// `/shockwave` (non compare nei suggerimenti della chat): una granata a chi lo scrive.
pub fn player_command(event: &mut PlayerCommandEvent<'_>) -> Flow {
    if event.command.trim() != "shockwave" {
        return Flow::Continue;
    }
    if let Ok(mut list) = GIVE_TO.lock() {
        list.push(event.player);
    }
    Flow::Cancel
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spinta_di_lato_e_sopra() {
        // Di lato: va lontano in orizzontale e comunque in alto.
        let v = push_velocity([0.0, 0.0, 0.0], [3.0, 0.0, 0.0]).unwrap();
        assert!(v[0] > 1.9 && v[1] >= PUSH_UP && v[2].abs() < 1e-9);
        // Proprio sopra: solo in alto, piu' forte.
        let v = push_velocity([0.0, 0.0, 0.0], [0.0, 2.0, 0.0]).unwrap();
        assert!(v[0].abs() < 1e-9 && (v[1] - PUSH_UP - PUSH_UP_EXTRA).abs() < 1e-9);
        // Fuori raggio: niente.
        assert!(push_velocity([0.0, 0.0, 0.0], [RADIUS + 1.0, 0.0, 0.0]).is_none());
    }

    #[test]
    fn cubetto_appoggiato_sulla_superficie() {
        let c = anchor_center([0.5, 64.0, 0.5], [0.0, 1.0, 0.0]);
        assert!((c[1] - 64.0 - SIZE / 2.0).abs() < 0.01);
        let c = anchor_center([2.0, 65.0, 0.5], [1.0, 0.0, 0.0]);
        assert!((c[0] - 2.0 - SIZE / 2.0).abs() < 0.01);
    }

    #[test]
    fn assi_del_piano() {
        for n in [[0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]] {
            let (u, v) = plane_axes(n);
            let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
            assert!(dot(u, n).abs() < 1e-9 && dot(v, n).abs() < 1e-9 && dot(u, v).abs() < 1e-9);
        }
    }
}

