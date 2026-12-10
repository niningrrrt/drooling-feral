//! Game test: prove automatiche nel mondo VERO, come i GameTest di NeoForge.
//!
//! Il gioco, avviato con `--game-tests`, registra queste prove; il comando `/test run dfh_drooling_feral:*`
//! le esegue: piazza la struttura `dfh_drooling_feral:test_area` (pavimento di pietra 7x7, aria sopra),
//! chiama la nostra funzione UNA volta (niente attese tra un tick e l'altro: tutto deve succedere
//! subito) e scrive in chat se e' passata o no.
//! Lancio automatico: `_tools\smoke-test.ps1 -Mod dfh_drooling_feral -Scenario gametest.txt -GameTests`.
//!
//! Nei mondi normali (senza `--game-tests`) non registriamo niente: i giocatori non le vedono.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use mod_api::*;

use crate::{MOD_ID, corpse, crawl};

/// La struttura in cui gira ogni prova (data/dfh_drooling_feral/structure/test_area.nbt).
const AREA: &str = "dfh_drooling_feral:test_area";

/// Il gioco e' partito in modalita' test? Lo dice `register` all'avvio.
static ENABLED: AtomicBool = AtomicBool::new(false);

pub fn set_enabled(enabled: bool) {
    ENABLED.store(enabled, Ordering::Relaxed);
}

/// Una prova: una funzione che risponde `Ok(())` se va tutto bene o `Err(messaggio)`.
///
/// CONCETTO RUST - `Result` e l'operatore `?`: dentro una funzione che restituisce `Result`,
/// `qualcosa?` vuol dire "se e' un errore, esci subito restituendo quell'errore". Cosi' ogni
/// controllo sta su una riga, senza una piramide di `if`.
type Check = fn(&mut dyn ServerHost, &GameTestContext) -> Result<(), String>;

struct Test(Check);

impl GameTestFunction for Test {
    fn run(&self, host: &mut dyn ServerHost, context: &GameTestContext) -> GameTestResult {
        match (self.0)(host, context) {
            Ok(()) => GameTestResult::Pass,
            Err(message) => GameTestResult::Fail(message),
        }
    }
}

/// Registra tutte le prove (solo in modalita' test).
pub fn register(event: &mut RegisterGameTestsEvent<'_>) {
    if !ENABLED.load(Ordering::Relaxed) {
        return;
    }
    let tests: [(&str, Check); 5] = [
        ("corpse_single", corpse_single),
        ("corpse_double", corpse_double),
        ("corpse_no_room", corpse_no_room),
        ("crawl_old_barrier_cleanup", crawl_old_barrier_cleanup),
        ("crawl_cleanup_leaves_other_blocks", crawl_cleanup_leaves_other_blocks),
    ];
    for (name, check) in tests {
        let function = format!("{MOD_ID}:fn_{name}");
        let _ = event.functions.register(&function, Arc::new(Test(check)));
        let _ = event.functions.register_test(&format!("{MOD_ID}:{name}"), GameTestDefinition::new(AREA.into(), function));
    }
}

// ============================================================================ attrezzi

/// "minecraft:cobblestone" x count.
fn stack(host: &dyn ServerHost, id: &str, count: u32) -> Result<ItemStack, String> {
    let id = Identifier::parse(id).map_err(|_| format!("id non valido: {id}"))?;
    let key = host.item_key(&id).ok_or(format!("oggetto sconosciuto: {id:?}"))?;
    ItemStack::new(key, count).ok_or("pila vuota".to_string())
}

/// `n` pile tutte diverse nel numero (1, 2, 3...): cosi' si vede se l'ordine e' giusto.
fn numbered_stacks(host: &dyn ServerHost, n: usize) -> Result<Vec<ItemStack>, String> {
    (0..n).map(|i| stack(host, "minecraft:cobblestone", (i % 64) as u32 + 1)).collect()
}

fn state(host: &dyn ServerHost, name: &str) -> Result<BlockState, String> {
    host.block_state_id(name).ok_or(format!("stato sconosciuto: {name}"))
}

fn expect_state(host: &dyn ServerHost, level: LevelRef, pos: [i32; 3], name: &str) -> Result<(), String> {
    let wanted = state(host, name)?;
    let found = level.block_state(host, pos);
    if found == Some(wanted) {
        Ok(())
    } else {
        let found = found.map(|s| s.block().id(host)).unwrap_or_else(|| "niente".into());
        Err(format!("in {pos:?} volevo {name}, c'e' {found}"))
    }
}

/// Un campo di un compound NBT (le chiavi sono stringhe "Java", UTF-16).
fn field<'a>(compound: &'a Compound, name: &str) -> Option<&'a Tag> {
    compound.iter().find(|(key, _)| key.to_string_lossy() == name).map(|(_, value)| value)
}

/// (id, quantita') di una pila salvata in NBT: `{id:"minecraft:dirt", count:5}`.
fn item_fields(item: &Compound) -> Option<(String, i32)> {
    let Some(Tag::String(id)) = field(item, "id") else { return None };
    let count = match field(item, "count") {
        Some(Tag::Int(count)) => *count,
        Some(Tag::Byte(count)) => i32::from(*count),
        _ => 1,
    };
    Some((id.to_string_lossy(), count))
}

/// Il contenuto di una cassa vanilla: (casella, id, quantita'), letto dai suoi dati come `/data get block`.
/// (`item_slot` vale solo per i blocchi delle mod: per una cassa normale risponde `Unavailable`.)
fn chest_items(host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Result<Vec<(i8, String, i32)>, String> {
    let chest = host.block_entity(level, pos).ok_or(format!("nessuna cassa in {pos:?}"))?;
    let data = chest.data(host).ok_or(format!("{pos:?}: dati della cassa illeggibili"))?;
    let mut found = Vec::new();
    if let Some(Tag::List(items)) = field(&data, "Items") {
        for item in items {
            let Tag::Compound(item) = item else { continue };
            let Some(Tag::Byte(slot)) = field(item, "Slot") else { continue };
            if let Some((id, count)) = item_fields(item) {
                found.push((*slot, id, count));
            }
        }
    }
    Ok(found)
}

/// Controlla che nella cassa in `pos` le pile `wanted` stiano, in ordine, dalla casella 0.
fn expect_chest(host: &dyn ServerHost, level: LevelRef, pos: [i32; 3], wanted: &[ItemStack]) -> Result<(), String> {
    let found = chest_items(host, level, pos)?;
    if found.len() != wanted.len() {
        return Err(format!("{pos:?}: {} pile nella cassa invece di {}", found.len(), wanted.len()));
    }
    for (slot, stack) in wanted.iter().enumerate() {
        let nbt = stack.to_nbt(host).ok_or("to_nbt fallito")?;
        let (id, count) = item_fields(&nbt).ok_or("pila senza id")?;
        let here = found.iter().find(|(s, _, _)| *s as usize == slot);
        match here {
            Some((_, found_id, found_count)) if *found_id == id && *found_count == count => {}
            Some((_, found_id, found_count)) => {
                return Err(format!("{pos:?} casella {slot}: {found_count} {found_id} invece di {count} {id}"));
            }
            None => return Err(format!("{pos:?} casella {slot}: vuota")),
        }
    }
    Ok(())
}

fn set(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], name: &str) -> Result<(), String> {
    let block = state(host, name)?;
    match level.set_block(host, pos, block, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE) {
        Ok(true) => Ok(()),
        // Ok(false) = niente da cambiare: va bene se il blocco era gia' quello giusto.
        Ok(false) if level.block_state(host, pos) == Some(block) => Ok(()),
        other => Err(format!("set_block {name} in {pos:?}: {other:?}")),
    }
}

/// Descrive un blocco per i messaggi d'errore: "minecraft:air".
fn describe(host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> String {
    level.block_state(host, pos).map(|s| s.block().id(host)).unwrap_or_else(|| "niente".into())
}

// ============================================================================ cassa della morte

/// 5 pile: cassa singola nel punto esatto, oggetti nello stesso ordine.
fn corpse_single(host: &mut dyn ServerHost, cx: &GameTestContext) -> Result<(), String> {
    let at = cx.absolute_pos([3, 1, 3]);
    let stacks = numbered_stacks(host, 5)?;
    if !corpse::place_chest(host, cx.level, at, &stacks) {
        return Err("place_chest ha rifiutato un posto libero".into());
    }
    expect_state(host, cx.level, at, "minecraft:chest[facing=north,type=single,waterlogged=false]")?;
    expect_chest(host, cx.level, at, &stacks)
}

/// 40 pile: cassa doppia; la meta' "right" (a est) ha le prime 27, la "left" le altre 13.
fn corpse_double(host: &mut dyn ServerHost, cx: &GameTestContext) -> Result<(), String> {
    let at = cx.absolute_pos([2, 1, 3]);
    let east = [at[0] + 1, at[1], at[2]];
    let stacks = numbered_stacks(host, 40)?;
    if !corpse::place_chest(host, cx.level, at, &stacks) {
        return Err("place_chest ha rifiutato un posto libero".into());
    }
    expect_state(host, cx.level, at, "minecraft:chest[facing=north,type=left,waterlogged=false]")?;
    expect_state(host, cx.level, east, "minecraft:chest[facing=north,type=right,waterlogged=false]")?;
    let (first, rest) = stacks.split_at(corpse::CHEST_SLOTS);
    expect_chest(host, cx.level, east, first)?;
    expect_chest(host, cx.level, at, rest)
}

/// Tutto pieno di pietra attorno: niente cassa e nessun blocco toccato (gli oggetti cadranno).
fn corpse_no_room(host: &mut dyn ServerHost, cx: &GameTestContext) -> Result<(), String> {
    for x in 1..=5 {
        for y in 0..=3 {
            for z in 1..=5 {
                set(host, cx.level, cx.absolute_pos([x, y, z]), "minecraft:stone")?;
            }
        }
    }
    let at = cx.absolute_pos([3, 1, 3]);
    let stacks = numbered_stacks(host, 3)?;
    if corpse::place_chest(host, cx.level, at, &stacks) {
        return Err("ha messo una cassa dove non c'era posto".into());
    }
    expect_state(host, cx.level, at, "minecraft:stone")
}

/// (La morte vera, con la cassa al posto degli oggetti, la prova `smoke.txt`: dentro un game test la
/// funzione gira una volta sola e la morte di un `fake_player` succede solo al tick dopo.)

// ============================================================================ crawl

/// Pulizia delle barriere lasciate nei mondi dalla versione 0.1 (che strisciava con le barriere):
/// la barriera diventa aria e la torcia appoggiata sopra cade, come dopo un `/setblock`.
/// (Il crawl vero, con la posa, lo provano gli scenari smoke: serve un giocatore collegato.)
fn crawl_old_barrier_cleanup(host: &mut dyn ServerHost, cx: &GameTestContext) -> Result<(), String> {
    let cell = cx.absolute_pos([3, 2, 3]);
    let above = [cell[0], cell[1] + 1, cell[2]];
    set(host, cx.level, cell, "minecraft:barrier")?;
    set(host, cx.level, above, "minecraft:torch")?;
    if !crawl::is_barrier(host, cx.level, cell) {
        return Err(format!("la barriera non c'e' (c'e' {})", describe(host, cx.level, cell)));
    }
    crawl::remove_barrier(host, 0, cx.level, cell);
    expect_state(host, cx.level, cell, "minecraft:air")?;
    expect_state(host, cx.level, above, "minecraft:air")
}

/// Un blocco che NON e' una barriera (qui pietra) non viene mai toccato dalla pulizia.
fn crawl_cleanup_leaves_other_blocks(host: &mut dyn ServerHost, cx: &GameTestContext) -> Result<(), String> {
    let cell = cx.absolute_pos([3, 2, 3]);
    set(host, cx.level, cell, "minecraft:stone")?;
    crawl::remove_barrier(host, 0, cx.level, cell);
    expect_state(host, cx.level, cell, "minecraft:stone")
}
