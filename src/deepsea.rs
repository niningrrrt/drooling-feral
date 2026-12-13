//! **Deepsea Chest**: la cassa di prismarina che apre solo chi l'ha piazzata.
//!
//! - Si crafta come una cassa normale ma con 8 frammenti di prismarina e una redstone al centro.
//! - Spazio di una cassa doppia (54 caselle) anche se e' singola; due Deepsea vicine non si uniscono.
//! - Solo il proprietario la apre e la rompe. Gli altri: "This chest has been locked by ..." sopra la
//!   hotbar quando provano ad aprirla, Mining Fatigue VII per 60 secondi appena provano a romperla,
//!   e comunque non avanzano di un millimetro (velocita' di rottura 0). Esplosioni, Wither, drago,
//!   pistoni e tramogge non la toccano.
//! - Un giocatore puo' avere UNA sola Deepsea Chest (il gioco se lo ricorda nei suoi dati).
//! - Nel menu, il tasto sopra le caselle la camuffa da cassa normale (e ritorno) con una
//!   trasformazione di 1 secondo; poi 2 secondi di attesa prima di poterlo ripremere.
//! - **Chiave** (in piu'): accovacciato, il proprietario clicca la sua cassa con una Deepsea Chest Key
//!   e la chiave diventa sua: chi la tiene in mano puo' aprire la cassa (non romperla). Rifarlo con
//!   una chiave gia' legata cambia la serratura: tutte le chiavi vecchie smettono di funzionare.
//!
//! Questo file e' la parte del SERVER (le regole). Disegno della cassa e del menu: `deepsea_client.rs`.

use std::sync::{Mutex, OnceLock};

use mod_api::*;

use crate::deepsea_client;

/// Il blocco (e il suo oggetto).
pub const BLOCK: &str = "dfh_drooling_feral:deepsea_chest";
/// La chiave.
pub const KEY_ITEM: &str = "dfh_drooling_feral:deepsea_chest_key";
/// Il tipo di menu (data/dfh_drooling_feral/horizon/menu/deepsea_chest.json: 54 caselle, 1 dato).
const MENU: &str = "dfh_drooling_feral:deepsea_chest";
/// Il numero del tasto "camuffa" nel menu (quello che il client manda con `screen_click`).
pub const BUTTON_DISGUISE: i32 = 0;
/// Attesa fra due trasformazioni: 2 secondi.
pub const COOLDOWN_TICKS: i64 = 40;
/// Durata della trasformazione: 1 secondo.
pub const TRANSFORM_TICKS: i64 = 20;
/// Mining Fatigue VII = livello 7 = amplificatore 6 (si conta da 0), per 60 secondi.
const FATIGUE_AMPLIFIER: i32 = 6;
const FATIGUE_TICKS: i32 = 60 * 20;
/// Nei dati del giocatore: dove sta la sua Deepsea Chest (`{Dim:"minecraft:overworld",Pos:[I;x,y,z]}`).
const RECORD_KEY: &str = "dfh_deepsea_chest";

/// Le chiavi del registro che servono spesso, prese una volta all'avvio.
struct Keys {
    block: BlockKey,
    chest_item: ItemKey,
    key_item: ItemKey,
    fatigue: EffectKey,
    block_particle: ParticleKey,
}
static KEYS: OnceLock<Keys> = OnceLock::new();

// ============================================================================ registrazione

pub fn register(r: &mut dyn Registrar) {
    let block = r.block_key(BLOCK);
    let keys = Keys {
        block,
        chest_item: r.item_key(BLOCK),
        key_item: r.item_key(KEY_ITEM),
        fatigue: r.effect_key("minecraft:mining_fatigue"),
        block_particle: r.particle_key("minecraft:block"),
    };
    let chest_item = keys.chest_item;
    let _ = KEYS.set(keys);
    // Il contenitore: 54 caselle, nessuna faccia aperta alle tramogge (`faces` vuote = niente
    // automazione: una tramoggia sotto non ruba niente), il NOSTRO menu.
    r.block_container(
        &block,
        ModContainer {
            slots: 54,
            menu: Some(MENU.into()),
            ..Default::default()
        },
    );
    let kind = r.block_entity_type("deepsea_chest").blocks(&["deepsea_chest"]).build();
    if let Err(error) = r.block_entity_part(&kind, ChestPart) {
        eprintln!("[dfh_drooling_feral] deepsea chest refused: {error:?}");
    }
    r.item_part(chest_item, PlacerPart);
}

fn keys() -> Option<&'static Keys> {
    KEYS.get()
}

/// Vero se `state` e' una Deepsea Chest.
pub fn is_chest(state: BlockState) -> bool {
    keys().is_some_and(|k| state.block() == k.block)
}

// ============================================================================ il "pezzo" del blocco

/// Il pezzo attaccato al block entity: cosa sanno i client, il menu, il tasto, il disegno.
///
/// CONCETTO RUST - una struct senza campi ("unit struct"): non contiene dati, serve solo per
/// attaccarci sopra i metodi del trait `BlockEntityPart`.
struct ChestPart;

/// Un block entity e' anche un blocco: il trait `BlockEntityPart` lo pretende (qui non cambiamo niente).
#[mod_api::horizon_part]
impl BlockPart for ChestPart {}

#[mod_api::horizon_part]
impl BlockEntityPart for ChestPart {
    /// Cosa mandiamo ai client: chi e' il proprietario (serve al client per non far vedere la
    /// crepa a chi non puo' romperla e per mostrare il tasto solo al proprietario).
    fn block_entity_update_tag(&self, event: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut tag = Compound::new();
        for key in ["Owner", "OwnerName"] {
            if let Some(value) = event.entity.nbt.get(&key.into()) {
                tag.insert(key.into(), value.clone());
            }
        }
        Some(tag)
    }

    fn screen(&self, _host: &dyn Host, _event: &mut ScreenEvent<'_>) -> Option<Screen> {
        Some(deepsea_client::screen_layout())
    }

    fn screen_draw(&self, host: &dyn ClientHost, event: &mut ScreenDrawEvent<'_>) {
        deepsea_client::screen_draw(host, event);
    }

    fn screen_click(&self, host: &dyn ClientHost, event: &mut ScreenClickEvent<'_>) -> Option<i32> {
        deepsea_client::screen_click(host, event)
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        deepsea_client::submit(host, event);
    }

    /// Il proprietario ha premuto il tasto del menu. Qui il block entity e' "fuori dal mondo":
    /// cambiamo solo il dato del menu e mettiamo il cambio di blocco in coda per fine tick.
    fn menu_button(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>) {
        let (id, clicker, pos) = (event.context.id, event.context.player, event.context.pos);
        if id != BUTTON_DISGUISE || owner_of(&event.entity.nbt) != Some(clicker) {
            return;
        }
        let Some(player) = host.player(clicker) else { return };
        let Some(level) = player.level(host) else { return };
        let now = level.game_time(host).unwrap_or(0);
        let Ok(mut pending) = PENDING.lock() else { return };
        let Ok(mut last) = LAST_TOGGLE.lock() else { return };
        // CONCETTO RUST - `iter().any(...)`: "c'e' almeno un elemento che...". Se la cassa e' stata
        // cambiata meno di 2 secondi fa, il tasto non fa niente.
        if last.iter().any(|t| t.level == level && t.pos == pos && now - t.tick < COOLDOWN_TICKS) {
            return;
        }
        last.retain(|t| now - t.tick < COOLDOWN_TICKS);
        last.push(Toggle { level, pos, tick: now });
        pending.push((level, pos));
        // Il dato 0 del menu = camuffata si'/no: il disegno del menu lo legge subito.
        let disguised = event.entity.data.first().copied().unwrap_or(0) != 0;
        event.entity.data = vec![i32::from(!disguised)];
    }
}

/// Il pezzo attaccato all'OGGETTO cassa: quando viene piazzata, chi l'ha piazzata ne diventa il
/// proprietario.
struct PlacerPart;

#[mod_api::horizon_part]
impl ItemPart for PlacerPart {
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, event: &mut OnBlockPlacedByEvent<'_>) {
        let Some(player) = event.placer else { return };
        claim(host, player, event.pos);
    }
}

/// Scrive il proprietario nella cassa appena piazzata e la ricorda nei dati del giocatore.
fn claim(host: &mut dyn ServerHost, player: PlayerRef, pos: [i32; 3]) {
    let Some(level) = player.level(host) else { return };
    let uuid = player.uuid();
    let name = player.name(host).unwrap_or_default();
    let Some(chest) = host.block_entity(level, pos) else { return };
    let mut data = Compound::new();
    data.insert("Owner".into(), Tag::IntArray(uuid_to_ints(uuid)));
    data.insert("OwnerName".into(), Tag::String(name.as_str().into()));
    data.insert("Lock".into(), Tag::Long(new_lock(uuid, pos, level.game_time(host).unwrap_or(0))));
    let _ = chest.merge_data(host, data);
    let Some(dimension) = player.dimension(host) else { return };
    remember(host, player, Some((dimension.to_string(), pos)));
}

// ============================================================================ hook (chiamati da lib.rs)

/// Tasto destro su una Deepsea Chest (server): il proprietario la apre (o lega una chiave),
/// chi ha la chiave giusta la apre, tutti gli altri leggono il messaggio.
pub fn right_click(host: HostSide<'_>, event: &mut RightClickBlockEvent<'_>) -> Flow {
    let click = event.click;
    let host = match host {
        HostSide::Server(host) => host,
        // Il client si segna quale cassa sta aprendo (per il tasto del menu).
        HostSide::Client(host) => {
            deepsea_client::clicked(host, click.pos);
            return Flow::Continue;
        }
    };
    let Some(level) = host.level(&click.dimension.key().id().to_string()) else { return Flow::Continue };
    if !level.block_state(host, click.pos).is_some_and(is_chest) {
        return Flow::Continue;
    }
    let Some(chest) = host.block_entity(level, click.pos) else { return Flow::Continue };
    let data = chest.data(host).unwrap_or_default();
    let Some(owner) = owner_of(&data) else {
        // Senza proprietario (messa con /setblock): la apre chiunque.
        sync_menu_data(host, level, click.pos);
        return Flow::Continue;
    };
    let lock = lock_of(&data);
    let held = click.stack.filter(|s| keys().is_some_and(|k| s.item() == k.key_item));
    if click.player == owner {
        let crouching = host.player(owner).and_then(|p| p.entity().is_crouching(host)).unwrap_or(false);
        if let (true, Some(stack)) = (crouching, held) {
            bind_key(host, owner, click.hand, stack, level, click.pos, &data);
            *event.cancellation_result = InteractionResult::Success;
            return Flow::Cancel;
        }
        sync_menu_data(host, level, click.pos);
        return Flow::Continue;
    }
    if held.is_some_and(|stack| key_lock(stack) == Some(lock)) {
        sync_menu_data(host, level, click.pos);
        return Flow::Continue;
    }
    // Chiusa: messaggio sopra la hotbar e il "clic" della serratura, come una cassa bloccata vanilla.
    let name = owner_name(&data);
    if let Some(player) = host.player(click.player) {
        let line = Text::translate(
            "block.dfh_drooling_feral.deepsea_chest.locked",
            vec![Text::literal(name)],
        );
        let _ = player.action_bar(host, line);
    }
    let _ = level.play_sound(host, "minecraft:block.chest.locked", center(click.pos), SoundSource::Blocks, 1.0, 1.0);
    *event.use_block = TriState::False;
    *event.use_item = TriState::False;
    *event.cancellation_result = InteractionResult::Fail;
    Flow::Cancel
}

/// Un giocatore inizia a picchiare un blocco (server): se e' una Deepsea Chest non sua, Mining
/// Fatigue VII per 60 secondi, subito.
pub fn left_click(host: &mut dyn ServerHost, event: &mut LeftClickBlockEvent) {
    if !is_chest(event.state) {
        return;
    }
    let Some(player) = host.players().acting_player() else { return };
    let Some(level) = player.level(host) else { return };
    if may_break(host, player, level, event.pos) {
        return;
    }
    let Some(k) = keys() else { return };
    let fatigue = ActiveEffect::new(k.fatigue, FATIGUE_TICKS, FATIGUE_AMPLIFIER, false, true, true);
    if let Some(living) = host.living(player.entity()) {
        let _ = living.add_effect(host, &fatigue);
    }
}

/// La velocita' con cui un giocatore rompe un blocco (server E client): 0 su una Deepsea Chest
/// non sua. Sul client serve perche' altrimenti vedrebbe la crepa avanzare e il blocco sparire
/// per un attimo.
pub fn break_speed(host: HostSide<'_>, event: &mut PlayerBreakSpeedEvent) -> Flow {
    let blocked = match host {
        HostSide::Server(host) => (|| {
            let player = host.entity(event.player)?;
            let uuid = player.uuid(host)?;
            let player = host.player(uuid)?;
            let level = player.level(host)?;
            if !level.block_state(host, event.pos).is_some_and(is_chest) {
                return None;
            }
            Some(!may_break(host, player, level, event.pos))
        })()
        .unwrap_or(false),
        HostSide::Client(host) => deepsea_client::blocked_here(host, event.pos),
    };
    if blocked {
        event.new_speed = 0.0;
    }
    Flow::Continue
}

/// Un giocatore sta per rompere un blocco (server): niente da fare per chi non e' il proprietario
/// (ultima difesa, per esempio per chi gioca in creativa). Se e' il proprietario, si dimentica la
/// cassa dai suoi dati: potra' piazzarne un'altra.
pub fn break_block(host: &mut dyn ServerHost, event: &mut BreakBlockEvent<'_>) -> Flow {
    if !is_chest(event.state) {
        return Flow::Continue;
    }
    let Some(player) = host.players().acting_player() else { return Flow::Continue };
    let Some(level) = player.level(host) else { return Flow::Continue };
    if !may_break(host, player, level, event.pos) {
        return Flow::Cancel;
    }
    // Chi la rompe (il proprietario o un amministratore): il proprietario, se e' online, puo'
    // piazzarne un'altra.
    let owner = host.block_entity(level, event.pos).and_then(|c| c.data(host)).and_then(|d| owner_of(&d));
    if let Some(owner) = owner.and_then(|uuid| host.player(uuid)) {
        remember(host, owner, None);
    }
    Flow::Continue
}

/// I drop di un blocco rotto (server). La tabella del bottino della cassa non arriva qui per i
/// blocchi delle mod con un contenitore, quindi la cassa stessa la aggiungiamo noi, una volta sola.
pub fn block_drops(event: &mut BlockDropsEvent<'_>) -> Flow {
    if !is_chest(event.state) {
        return Flow::Continue;
    }
    let Some(keys) = keys() else { return Flow::Continue };
    // `iter().any(...)`: c'e' gia' almeno un drop che e' la cassa?
    if event.drops.iter().any(|drop| drop.stack.item() == keys.chest_item) {
        return Flow::Continue;
    }
    if let Some(stack) = ItemStack::new(keys.chest_item, 1) {
        let at = [event.pos.x as f64 + 0.5, event.pos.y as f64 + 0.5, event.pos.z as f64 + 0.5];
        event.drops.push(ItemDrop::new(stack, at, [0.0, 0.2, 0.0], 10));
    }
    Flow::Continue
}

/// Un blocco sta per essere piazzato (server): una sola Deepsea Chest a testa.
pub fn entity_place(host: &mut dyn ServerHost, event: &mut EntityPlaceEvent) -> Flow {
    if !is_chest(event.state) {
        return Flow::Continue;
    }
    let Some(entity) = event.placer else { return Flow::Continue };
    let Some(uuid) = entity.uuid(host) else { return Flow::Continue };
    let Some(player) = host.player(uuid) else { return Flow::Continue };
    let Some((dimension, pos)) = recorded(host, player) else { return Flow::Continue };
    if !still_there(host, &dimension, pos, uuid) {
        return Flow::Continue;
    }
    let line = Text::translate(
        "block.dfh_drooling_feral.deepsea_chest.only_one",
        vec![Text::literal(format!("{} {} {}", pos[0], pos[1], pos[2]))],
    );
    let _ = player.action_bar(host, line);
    Flow::Cancel
}

/// Quanti giocatori hanno il menu aperto e' cambiato (server): coperchio su/giu' e suono della
/// cassa, come una cassa vera.
pub fn viewers(host: &mut dyn ServerHost, event: &mut ModContainerViewersEvent<'_>) {
    let open = event.viewers > 0;
    if open == (event.previous > 0) {
        return;
    }
    let Some(level) = host.level(event.dimension) else { return };
    let Some(state) = level.block_state(host, event.pos) else { return };
    if !is_chest(state) {
        return;
    }
    set_property(host, level, event.pos, state, "open", if open { "true" } else { "false" });
    let sound = if open { "minecraft:block.chest.open" } else { "minecraft:block.chest.close" };
    // Come vanilla: un po' di variazione nel tono (0.9 - 1.0).
    let pitch = 0.9 + ((event.pos[0] ^ event.pos[2] ^ level.game_time(host).unwrap_or(0) as i32) & 7) as f32 / 70.0;
    let _ = level.play_sound(host, sound, center(event.pos), SoundSource::Blocks, 0.5, pitch);
}

// ============================================================================ trasformazione (server)

/// Una trasformazione chiesta dal tasto, da fare a fine tick.
static PENDING: Mutex<Vec<(LevelRef, [i32; 3])>> = Mutex::new(Vec::new());

/// Quando una cassa e' stata trasformata l'ultima volta (per i 2 secondi di attesa).
struct Toggle {
    level: LevelRef,
    pos: [i32; 3],
    tick: i64,
}
static LAST_TOGGLE: Mutex<Vec<Toggle>> = Mutex::new(Vec::new());

/// Le trasformazioni in corso: per un secondo cadono briciole del "vestito" vecchio.
struct Change {
    level: LevelRef,
    pos: [i32; 3],
    /// Il blocco di cui sono fatte le briciole (assi di quercia o prismarina).
    crumbs: Option<BlockState>,
    ticks: i64,
}
static CHANGES: Mutex<Vec<Change>> = Mutex::new(Vec::new());

/// A fine di ogni tick (server). Se non c'e' niente in coda costa due controlli.
pub fn server_tick(host: &mut dyn ServerHost) {
    let pending: Vec<_> = PENDING.lock().map(|mut p| std::mem::take(&mut *p)).unwrap_or_default();
    for (level, pos) in pending {
        transform(host, level, pos);
    }
    crumble(host);
}

/// Cambia vestito alla cassa: camuffata <-> Deepsea.
fn transform(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) {
    let Some(state) = level.block_state(host, pos) else { return };
    if !is_chest(state) {
        return;
    }
    let disguised = property(host, state, "disguised").as_deref() == Some("true");
    let now = !disguised;
    set_property(host, level, pos, state, "disguised", if now { "true" } else { "false" });
    sync_menu_data(host, level, pos);
    let (sound, crumbs) = if now {
        ("minecraft:block.conduit.deactivate", "minecraft:prismarine")
    } else {
        ("minecraft:block.conduit.activate", "minecraft:oak_planks")
    };
    let _ = level.play_sound(host, sound, center(pos), SoundSource::Blocks, 0.6, 1.5);
    if let Ok(mut changes) = CHANGES.lock() {
        changes.retain(|c| !(c.level == level && c.pos == pos));
        changes.push(Change { level, pos, crumbs: host.block_state_id(crumbs), ticks: 0 });
    }
}

/// Le briciole del vestito vecchio, all'altezza della "linea" che sale (come nel disegno del client).
fn crumble(host: &mut dyn ServerHost) {
    let Ok(mut changes) = CHANGES.lock() else { return };
    if changes.is_empty() {
        return;
    }
    let Some(k) = keys() else { return };
    let options = ParticleOptions::simple(k.block_particle);
    for change in changes.iter_mut() {
        change.ticks += 1;
        if change.ticks % 2 != 0 {
            continue;
        }
        let height = change.ticks as f64 / TRANSFORM_TICKS as f64 * 0.875;
        let at = [change.pos[0] as f64 + 0.5, change.pos[1] as f64 + height, change.pos[2] as f64 + 0.5];
        let _ = change.level.send_particles(host, &options, change.crumbs, at, [0.3, 0.02, 0.3], 0.0, 4);
    }
    changes.retain(|c| c.ticks < TRANSFORM_TICKS);
}

// ============================================================================ chiave

/// Lega la chiave in mano alla cassa (o, se era gia' di questa cassa, cambia la serratura).
fn bind_key(
    host: &mut dyn ServerHost,
    owner: u128,
    hand: Hand,
    stack: &ItemStack,
    level: LevelRef,
    pos: [i32; 3],
    data: &Compound,
) {
    let Some(player) = host.player(owner) else { return };
    let mut lock = lock_of(data);
    if key_lock(stack) == Some(lock) {
        // Chiave gia' di questa cassa: serratura nuova, tutte le altre chiavi non vanno piu'.
        lock = new_lock(owner, pos, level.game_time(host).unwrap_or(0));
        if let Some(chest) = host.block_entity(level, pos) {
            let mut change = Compound::new();
            change.insert("Lock".into(), Tag::Long(lock));
            let _ = chest.merge_data(host, change);
        }
    }
    let mut key = stack.clone();
    let mut custom = Compound::new();
    custom.insert("DeepseaLock".into(), Tag::Long(lock));
    let mut patch = Compound::new();
    patch.insert("minecraft:custom_data".into(), Tag::Compound(custom));
    // La riga sotto il nome: di chi e' e dove sta la cassa (grigia, non in corsivo).
    let mut line = Compound::new();
    line.insert("text".into(), Tag::String(format!("{} · {} {} {}", owner_name(data), pos[0], pos[1], pos[2]).as_str().into()));
    line.insert("color".into(), Tag::String("gray".into()));
    line.insert("italic".into(), Tag::Byte(0));
    patch.insert("minecraft:lore".into(), Tag::List(vec![Tag::Compound(line)]));
    if key.apply_components(&patch).is_err() {
        return;
    }
    let slot = match hand {
        Hand::Main => player.selected_slot(host).map(|s| s as u32),
        _ => Some(40),
    };
    if let Some(slot) = slot {
        let _ = player.set_inventory_slot(host, slot, Some(key));
    }
    let _ = level.play_sound(host, "minecraft:item.lodestone_compass.lock", center(pos), SoundSource::Players, 1.0, 1.0);
}

/// La serratura scritta su una chiave, se e' legata.
fn key_lock(stack: &ItemStack) -> Option<i64> {
    let custom = stack.components()?.as_nbt().get(&"minecraft:custom_data".into())?;
    let Tag::Compound(custom) = custom else { return None };
    match custom.get(&"DeepseaLock".into())? {
        Tag::Long(lock) => Some(*lock),
        _ => None,
    }
}

/// Un numero di serratura nuovo (non serve che sia segreto: basta che sia diverso ogni volta).
fn new_lock(owner: u128, pos: [i32; 3], tick: i64) -> i64 {
    // CONCETTO RUST - `wrapping_mul`: moltiplica senza "andare in errore" se il numero e' troppo
    // grande (riparte dal basso, come il contachilometri di una vecchia auto).
    let mut x = (owner as u64) ^ ((owner >> 64) as u64) ^ (tick as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    for c in pos {
        x = (x ^ c as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    }
    x ^= x >> 31;
    x as i64
}

// ============================================================================ aiuti

/// Il proprietario salvato nella cassa (`Owner`, 4 interi come gli UUID vanilla).
pub fn owner_of(data: &Compound) -> Option<u128> {
    match data.get(&"Owner".into())? {
        Tag::IntArray(ints) if ints.len() == 4 => Some(ints_to_uuid(ints)),
        _ => None,
    }
}

fn owner_name(data: &Compound) -> String {
    match data.get(&"OwnerName".into()) {
        Some(Tag::String(name)) => name.to_string_lossy(),
        _ => "?".into(),
    }
}

fn lock_of(data: &Compound) -> i64 {
    match data.get(&"Lock".into()) {
        Some(Tag::Long(lock)) => *lock,
        _ => 0,
    }
}

/// UUID -> 4 interi (dal piu' significativo), come li scrive Minecraft.
pub fn uuid_to_ints(uuid: u128) -> Vec<i32> {
    (0..4).map(|i| (uuid >> (96 - 32 * i)) as u32 as i32).collect()
}

pub fn ints_to_uuid(ints: &[i32]) -> u128 {
    ints.iter().fold(0u128, |acc, &i| (acc << 32) | u128::from(i as u32))
}

/// Puo' rompere la cassa? Il proprietario si'. Anche un amministratore (operatore) in creativa:
/// altrimenti una cassa piazzata per dispetto davanti alla porta di qualcuno resterebbe li' per
/// sempre. Le casse senza proprietario (da /setblock) le rompe chiunque.
fn may_break(host: &dyn Host, player: PlayerRef, level: LevelRef, pos: [i32; 3]) -> bool {
    let owner = host.block_entity(level, pos).and_then(|c| c.data(host)).and_then(|d| owner_of(&d));
    let Some(owner) = owner else { return true };
    if player.uuid() == owner {
        return true;
    }
    player.is_creative(host).unwrap_or(false) && player.permission_level(host).unwrap_or(0) >= 2
}

/// Rimette nel dato del menu se la cassa e' camuffata (il dato non si salva: va rimesso prima di
/// aprire il menu e dopo ogni trasformazione).
fn sync_menu_data(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) {
    let Some(state) = level.block_state(host, pos) else { return };
    let disguised = property(host, state, "disguised").as_deref() == Some("true");
    if let Some(chest) = host.block_entity(level, pos) {
        let _ = chest.set_data_slots(host, vec![i32::from(disguised)]);
    }
}

/// Il valore di una proprieta' dello stato (`disguised`, `facing`...).
pub fn property(host: &dyn Host, state: BlockState, name: &str) -> Option<String> {
    let text = host.block_state_string(state)?;
    property_in(&text, name).map(str::to_string)
}

/// Dentro `"ns:blocco[a=1,b=2]"` cerca `name`.
pub fn property_in<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let inside = text.split_once('[')?.1.strip_suffix(']')?;
    inside.split(',').find_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        (key == name).then_some(value)
    })
}

/// Cambia una proprieta' del blocco (il block entity resta: e' lo stesso blocco).
fn set_property(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], state: BlockState, name: &str, value: &str) {
    let Some(text) = host.block_state_string(state) else { return };
    let Some(changed) = with_property(&text, name, value) else { return };
    if let Some(new_state) = host.block_state_id(&changed) {
        let _ = level.set_block(host, pos, new_state, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
    }
}

/// `"ns:b[a=1,b=2]"` con `name` = `value`.
pub fn with_property(text: &str, name: &str, value: &str) -> Option<String> {
    let (block, rest) = text.split_once('[')?;
    let inside = rest.strip_suffix(']')?;
    let mut found = false;
    let pairs: Vec<String> = inside
        .split(',')
        .map(|pair| match pair.split_once('=') {
            Some((key, _)) if key == name => {
                found = true;
                format!("{key}={value}")
            }
            _ => pair.to_string(),
        })
        .collect();
    found.then(|| format!("{block}[{}]", pairs.join(",")))
}

/// Ricorda (o dimentica, con `None`) dove sta la Deepsea Chest del giocatore.
fn remember(host: &mut dyn ServerHost, player: PlayerRef, place: Option<(String, [i32; 3])>) {
    let Some(mut data) = player.persistent_data(host) else { return };
    match place {
        Some((dimension, pos)) => {
            let mut record = Compound::new();
            record.insert("Dim".into(), Tag::String(dimension.as_str().into()));
            record.insert("Pos".into(), Tag::IntArray(pos.to_vec()));
            data.insert(RECORD_KEY.into(), Tag::Compound(record));
        }
        None => {
            data.remove(&RECORD_KEY.into());
        }
    }
    let _ = player.set_persistent_data(host, data);
}

/// Dove il giocatore ha la sua Deepsea Chest, secondo i suoi dati.
fn recorded(host: &dyn Host, player: PlayerRef) -> Option<(String, [i32; 3])> {
    let data = player.persistent_data(host)?;
    let Tag::Compound(record) = data.get(&RECORD_KEY.into())? else { return None };
    let Some(Tag::String(dimension)) = record.get(&"Dim".into()) else { return None };
    let Some(Tag::IntArray(pos)) = record.get(&"Pos".into()) else { return None };
    (pos.len() == 3).then(|| (dimension.to_string_lossy(), [pos[0], pos[1], pos[2]]))
}

/// La cassa ricordata esiste ancora ed e' sua? Se il chunk non e' caricato non si puo' sapere:
/// per sicurezza diciamo di si'.
fn still_there(host: &dyn Host, dimension: &str, pos: [i32; 3], owner: u128) -> bool {
    let Some(level) = host.level(dimension) else { return false };
    if !level.is_loaded(host, pos) {
        return true;
    }
    if !level.block_state(host, pos).is_some_and(is_chest) {
        return false;
    }
    host.block_entity(level, pos).and_then(|c| c.data(host)).and_then(|d| owner_of(&d)) == Some(owner)
}

fn center(pos: [i32; 3]) -> [f64; 3] {
    [pos[0] as f64 + 0.5, pos[1] as f64 + 0.5, pos[2] as f64 + 0.5]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuid_andata_e_ritorno() {
        let uuid = 0x0123_4567_89ab_cdef_fedc_ba98_7654_3210u128;
        let ints = uuid_to_ints(uuid);
        assert_eq!(ints[0], 0x0123_4567);
        assert_eq!(ints_to_uuid(&ints), uuid);
    }

    #[test]
    fn proprieta_dello_stato() {
        let text = "dfh_drooling_feral:deepsea_chest[disguised=false,facing=north,lit=false,open=false]";
        assert_eq!(property_in(text, "facing"), Some("north"));
        assert_eq!(property_in(text, "open"), Some("false"));
        assert_eq!(property_in(text, "nope"), None);
        assert_eq!(
            with_property(text, "disguised", "true").as_deref(),
            Some("dfh_drooling_feral:deepsea_chest[disguised=true,facing=north,lit=false,open=false]")
        );
        assert_eq!(with_property(text, "nope", "x"), None);
    }

    #[test]
    fn serrature_diverse() {
        assert_ne!(new_lock(1, [0, 0, 0], 5), new_lock(1, [0, 0, 0], 6));
        assert_ne!(new_lock(1, [0, 0, 0], 5), new_lock(2, [0, 0, 0], 5));
    }
}
